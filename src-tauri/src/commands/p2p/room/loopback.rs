//! EasyTier 只转发到本机桥接端口。每个来源对应一个连接到本机 iroh 的独立 UDP 套接字。
use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};

use rand::{rngs::OsRng, RngCore};
use tokio::{
    net::UdpSocket,
    task::JoinHandle,
    time::{interval, timeout, Instant, MissedTickBehavior},
};

pub(super) const HOST_PORT: u16 = 37621;
const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
const LIMIT: usize = 16;
const IDLE: Duration = Duration::from_secs(90);
// 多收一个字节，超限报文整包丢弃，避免将截断的 QUIC 数据交给对端。
const MAX_PAYLOAD: usize = 1248;
const QUERY: &[u8; 4] = b"XM1?";
const REPLY: &[u8; 4] = b"XM1!";
const PROBE: usize = 16;

pub(super) async fn wait_ready(forward: SocketAddr) -> bool {
    if forward.ip() != LOCAL || forward.port() == 0 {
        return false;
    }
    // STUN 完成后需等待首次打洞调度，首个可用回包可能超过 5 秒。
    timeout(Duration::from_secs(12), async {
        let Ok(socket) = UdpSocket::bind((LOCAL, 0)).await else { return false };
        if socket.connect(forward).await.is_err() { return false }
        let mut query = [0; PROBE];
        query[..4].copy_from_slice(QUERY);
        if OsRng.try_fill_bytes(&mut query[4..]).is_err() { return false }
        let mut reply = [0; PROBE + 1];
        let mut retry = interval(Duration::from_millis(200));
        retry.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = retry.tick() => { let _ = socket.send(&query).await; }
                result = socket.recv(&mut reply) => {
                    // Windows 在转发端口尚未监听时可能返回 WSAECONNRESET，继续等下一次探测。
                    if matches!(result, Ok(PROBE)) && &reply[..4] == REPLY && reply[4..PROBE] == query[4..] {
                        return true;
                    }
                }
            }
        }
    }).await.unwrap_or(false)
}

struct Route {
    socket: Arc<UdpSocket>,
    local: SocketAddr,
    last: Arc<Mutex<Instant>>,
    replies: JoinHandle<()>,
}

impl Drop for Route {
    fn drop(&mut self) {
        self.replies.abort();
    }
}

impl Route {
    async fn open(listener: Arc<UdpSocket>, source: SocketAddr, port: u16) -> io::Result<Self> {
        let socket = Arc::new(UdpSocket::bind((LOCAL, 0)).await?);
        socket.connect((LOCAL, port)).await?;
        let local = socket.local_addr()?;
        let last = Arc::new(Mutex::new(Instant::now()));
        let upstream = socket.clone();
        let activity = last.clone();
        let replies = tokio::spawn(async move {
            let mut packet = [0; MAX_PAYLOAD + 1];
            loop {
                let Ok(n) = upstream.recv(&mut packet).await else {
                    continue;
                };
                if n > MAX_PAYLOAD {
                    continue;
                }
                *activity.lock().unwrap() = Instant::now();
                let _ = listener.send_to(&packet[..n], source).await;
            }
        });
        Ok(Self {
            socket,
            local,
            last,
            replies,
        })
    }
}

type Routes = Arc<Mutex<HashMap<SocketAddr, Route>>>;

pub(super) struct Bridge {
    routes: Routes,
    worker: JoinHandle<()>,
}

impl Bridge {
    pub(super) async fn start(iroh_port: u16) -> io::Result<Self> {
        if matches!(iroh_port, 0 | HOST_PORT) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "无效的 iroh 端口",
            ));
        }
        Ok(Self::attach(
            UdpSocket::bind((LOCAL, HOST_PORT)).await?,
            iroh_port,
        ))
    }

    fn attach(listener: UdpSocket, iroh_port: u16) -> Self {
        let routes = Routes::default();
        let worker = tokio::spawn(run(Arc::new(listener), routes.clone(), iroh_port));
        Self { routes, worker }
    }

    pub(super) fn owns(&self, remote: &SocketAddr) -> bool {
        self.routes
            .lock()
            .unwrap()
            .values()
            .any(|route| route.local == *remote)
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.worker.abort();
        self.routes.lock().unwrap().clear();
    }
}

async fn run(listener: Arc<UdpSocket>, routes: Routes, port: u16) {
    let mut packet = [0; MAX_PAYLOAD + 1];
    let mut sweep = interval(Duration::from_secs(10));
    loop {
        let received = tokio::select! {
            _ = sweep.tick() => {
                routes.lock().unwrap().retain(|_, route| route.last.lock().unwrap().elapsed() < IDLE);
                continue;
            }
            result = listener.recv_from(&mut packet) => result,
        };
        let Ok((n, source)) = received else { continue };
        if source.ip() != LOCAL || source.port() == port || n > MAX_PAYLOAD {
            continue;
        }
        if n == PROBE && &packet[..4] == QUERY {
            packet[..4].copy_from_slice(REPLY);
            let _ = listener.send_to(&packet[..n], source).await;
            continue;
        }
        if n < 21 {
            continue;
        }
        let socket = {
            let map = routes.lock().unwrap();
            if let Some(route) = map.get(&source) {
                *route.last.lock().unwrap() = Instant::now();
                Some(route.socket.clone())
            } else if map.len() >= LIMIT {
                continue;
            } else {
                None
            }
        };
        let socket = match socket {
            Some(socket) => socket,
            None => {
                let Ok(route) = Route::open(listener.clone(), source, port).await else {
                    continue;
                };
                let socket = route.socket.clone();
                routes.lock().unwrap().insert(source, route);
                socket
            }
        };
        let _ = socket.send(&packet[..n]).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn probe_and_isolated_routes() -> io::Result<()> {
        let server = UdpSocket::bind((LOCAL, 0)).await?;
        // 使用临时端口，允许与完整的 EasyTier 房间测试并行运行。
        let listener = UdpSocket::bind((LOCAL, 0)).await?;
        let target = listener.local_addr()?;
        let bridge = Bridge::attach(listener, server.local_addr()?.port());
        assert!(wait_ready(target).await);
        assert!(!wait_ready(SocketAddr::from(([192, 0, 2, 1], HOST_PORT))).await);
        assert!(bridge.routes.lock().unwrap().is_empty());
        let mut packet = [0; 2048];
        let mut clients = Vec::new();
        for id in 1..=2 {
            let client = UdpSocket::bind((LOCAL, 0)).await?;
            client.connect(target).await?;
            client.send(&[0; PROBE]).await?;
            client.send(&[0; MAX_PAYLOAD + 1]).await?;
            client.send(&[id; MAX_PAYLOAD]).await?;
            let (n, remote) =
                timeout(Duration::from_secs(2), server.recv_from(&mut packet)).await??;
            assert_eq!(n, MAX_PAYLOAD);
            assert_eq!(&packet[..n], &[id; MAX_PAYLOAD]);
            assert!(bridge.owns(&remote));
            assert!(!bridge.owns(&client.local_addr()?));
            clients.push((client, remote, id));
        }
        assert_ne!(clients[0].1, clients[1].1);
        for (client, remote, id) in clients.iter().rev() {
            server.send_to(&[0; MAX_PAYLOAD + 1], remote).await?;
            server.send_to(&[*id; MAX_PAYLOAD], remote).await?;
            let n = timeout(Duration::from_secs(2), client.recv(&mut packet)).await??;
            assert_eq!(&packet[..n], &[*id; MAX_PAYLOAD]);
        }
        drop(bridge);
        tokio::task::yield_now().await;
        let _listener = UdpSocket::bind(target).await?;
        for (_, remote, _) in clients {
            let _released = UdpSocket::bind(remote).await?;
        }
        Ok(())
    }
}
