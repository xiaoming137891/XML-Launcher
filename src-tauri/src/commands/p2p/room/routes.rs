//! XML1 邀请码只携带节点身份。优先使用 iroh 的缓存及地址发现，失败时
//! 再通过生产中继寻找房主。只建立一个 QUIC 连接，房间认证仍由 join 完成。
use std::{future::Future, time::Duration};

use iroh::{
    endpoint::{ConnectWithOptsError, Connection},
    Endpoint, EndpointAddr, RelayMode,
};
use tokio::time::timeout;

use super::ALPN;
use crate::error::{AppError, AppResult};

const DISCOVERY_BUDGET: Duration = Duration::from_secs(2);
const CONNECT_BUDGET: Duration = Duration::from_secs(14);

fn production_relays(addr: EndpointAddr) -> EndpointAddr {
    RelayMode::Default
        .relay_map()
        .urls::<Vec<_>>()
        .into_iter()
        .fold(addr, EndpointAddr::with_relay_url)
}

pub(super) async fn connect(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    forward: Option<std::net::SocketAddr>,
    public: bool,
) -> AppResult<Connection> {
    let unavailable = || AppError::api("无法连接房主，请确认房间仍开放且双方网络可用。");
    timeout(CONNECT_BUDGET, async {
        let start = |target| endpoint.connect_with_opts(target, ALPN, Default::default());
        // 只有已通过回包探测的本机转发能走此分支。与中继一起竞速，地址发现仍由 iroh 执行。
        let connecting = if let Some(local) = forward.filter(|s| s.ip().is_loopback()) {
            let target = EndpointAddr::new(addr.id).with_ip_addr(local);
            start(if public {
                production_relays(target)
            } else {
                target
            })
            .await
        } else {
            resolve(addr, start).await
        }
        .map_err(|_| unavailable())?;
        connecting.await.map_err(|_| unavailable())
    })
    .await
    .map_err(|_| AppError::api("连接房主超时，请检查网络并确认房主在线。"))?
}

// connect_with_opts 在地址可用时返回 Connecting。两秒只限制地址发现，
// 不会打断较慢的握手，也不会在连接成功后再次尝试其他中继。
async fn resolve<T, F>(
    mut addr: EndpointAddr,
    start: impl Fn(EndpointAddr) -> F,
) -> Result<T, ConnectWithOptsError>
where
    F: Future<Output = Result<T, ConnectWithOptsError>>,
{
    // 不接受随调用传入的任意中继地址。显式指定 IP 的本地连接不添加公网路由。
    addr.addrs.retain(|a| a.is_ip());
    if !addr.is_empty() {
        return start(addr).await;
    }

    let id = addr.id;
    match timeout(DISCOVERY_BUDGET, start(addr)).await {
        Err(_) | Ok(Err(ConnectWithOptsError::NoAddress { .. })) => {
            // 复用 iroh 内置生产列表。由同一连接尝试已知路径，仍校验房主的节点身份。
            start(production_relays(EndpointAddr::new(id))).await
        }
        Ok(result) => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::{endpoint::presets, SecretKey};

    fn host() -> EndpointAddr {
        EndpointAddr::new(SecretKey::generate().public())
    }

    #[tokio::test]
    async fn direct_and_resolved_routes_do_not_add_relays() {
        let direct = host().with_ip_addr("127.0.0.1:25565".parse().unwrap());
        for expected in [direct, host()] {
            let input = expected
                .clone()
                .with_relay_url("https://untrusted.invalid/".parse().unwrap());
            let actual = resolve(input, |target| std::future::ready(Ok(target)))
                .await
                .unwrap();
            assert_eq!(actual, expected);
        }
    }

    #[tokio::test]
    async fn missing_address_uses_only_production_relays() {
        // Minimal 不配置地址发现或公网中继。只让它处理第一次解析，回退仅检查参数。
        let local = Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .bind_addr("127.0.0.1:0")
            .unwrap()
            .bind()
            .await
            .unwrap();
        let addr = host();
        let id = addr.id;
        let actual = resolve(addr, |target| {
            let endpoint = &local;
            async move {
                if target.is_empty() {
                    endpoint
                        .connect_with_opts(target.clone(), ALPN, Default::default())
                        .await?;
                }
                Ok(target)
            }
        })
        .await
        .unwrap();
        local.close().await;
        assert_eq!(actual.id, id);
        assert_eq!(actual.addrs.len(), 4);
        let prod = RelayMode::Default.relay_map();
        assert_eq!(actual.relay_urls().count(), prod.len());
        assert!(actual.relay_urls().all(|url| prod.contains(url)));
    }

    #[tokio::test]
    async fn stalled_lookup_falls_back_without_waiting_for_the_full_connection_timeout() {
        let addr = host();
        let id = addr.id;
        let actual = resolve(addr, |target| async move {
            if target.is_empty() {
                std::future::pending::<()>().await;
            }
            Ok(target)
        })
        .await
        .unwrap();
        assert_eq!(actual.id, id);
        assert_eq!(actual.relay_urls().count(), 4);
    }
}
