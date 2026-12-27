//! XML 游戏房间。与文件传输共用节点，但协议、授权和生命周期独立。
//! 邀请码只含节点公钥与本次房间的随机口令和可选辅助密钥，不接受 IP、域名或目标端口。
use std::{io, net::Ipv4Addr, sync::Arc, time::Duration};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use iroh::{
    endpoint::{Connection, RecvStream, SendStream},
    protocol::{AcceptError, ProtocolHandler},
    Endpoint, EndpointAddr, EndpointId,
};
use rand::{rngs::OsRng, RngCore};
use serde::Serialize;
use tokio::{
    io::{copy, AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    task::{AbortHandle, JoinSet},
    time::{sleep, timeout},
};

use super::{
    ensure_started,
    minecraft::{handshake, World},
    runtime,
};
use crate::error::{to_resp, ApiResp, AppError, AppResult};

mod assist;
mod latency;
mod loopback;
mod routes;
use assist::{Assist, Network};
pub(super) use latency::LowestLatency;

#[cfg(test)]
mod tests;

pub(super) const ALPN: &[u8] = b"xml/minecraft-room/1";
const PREFIX: &str = "XML1-";
const EXTENDED: &str = "XML2-";
const TIMEOUT: Duration = Duration::from_secs(5);
type Pass = [u8; 16];

#[derive(Serialize)]
pub struct RoomInfo {
    dedicated:bool,
    hosting: bool,
    code: Option<String>,
    legacy_code: Option<String>,
    assist: &'static str,
    relays: Vec<latency::RelayInfo>,
    port: u16,
    peers: Vec<Peer>,
}

#[derive(Serialize)]
struct Peer {
    id: String,
    relay: Option<bool>,
    assisted: bool,
    rtt_ms: Option<u64>,
}

struct Room {
    host: Option<(World, Pass, String)>,
    port: u16,
    peers: Vec<Connection>,
    assist: Assist,
    legacy_code: Option<String>,
    worker: AbortHandle,
}

impl Drop for Room {
    fn drop(&mut self) {
        self.worker.abort();
        for peer in &self.peers {
            peer.close(0u32.into(), b"left room");
        }
    }
}

impl Room {
    fn info(&self, endpoint: &Endpoint) -> RoomInfo {
        let status = self.assist.status();
        let mut code = self.host.as_ref().map(|(_, _, code)| code.clone());
        let mut legacy_code = self.legacy_code.clone();
        if status != "active" && legacy_code.is_some() {
            code = legacy_code.take();
        }
        RoomInfo {
            dedicated:self.host.as_ref().is_some_and(|h| h.0.started_at.starts_with("server-")),
            hosting: self.host.is_some(),
            code,
            legacy_code,
            assist: status,
            relays: latency::snapshot(endpoint),
            port: self.port,
            peers: self
                .peers
                .iter()
                .map(|connection| {
                    let path = connection
                        .paths()
                        .iter()
                        .find(|p| p.is_selected())
                        .map(|p| {
                            (
                                p.is_relay(),
                                p.rtt().as_millis() as u64,
                                self.assist.owns(p.remote_addr()),
                            )
                        });
                    Peer {
                        id: connection
                            .remote_id()
                            .to_string()
                            .chars()
                            .take(10)
                            .collect(),
                        relay: path.map(|v| v.0),
                        assisted: path.is_some_and(|v| v.2),
                        rtt_ms: path.map(|v| v.1),
                    }
                })
                .collect(),
        }
    }
}

#[derive(Default)]
struct State {
    stopped: bool,
    room: Option<Room>,
}

#[derive(Clone, Default)]
pub(super) struct Rooms(Arc<Mutex<State>>, Arc<tokio::sync::Notify>);

// 不把邀请码写入调试输出。
impl std::fmt::Debug for Rooms {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("XML Game Rooms")
    }
}

fn invite(id: EndpointId, pass: Pass, secret: Option<Pass>) -> String {
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(id.as_bytes());
    bytes.extend_from_slice(&pass);
    let prefix = if let Some(secret) = secret {
        bytes.extend_from_slice(&secret);
        EXTENDED
    } else {
        PREFIX
    };
    format!("{prefix}{}", URL_SAFE_NO_PAD.encode(bytes))
}

fn decode(code: &str) -> AppResult<(EndpointId, Pass, Option<Pass>)> {
    let invalid = || AppError::param("邀请码格式不正确，请完整粘贴 XML1- 或 XML2- 邀请码。");
    let (encoded, len) = match code.trim() {
        s if s.starts_with(PREFIX) => (&s[PREFIX.len()..], 48),
        s if s.starts_with(EXTENDED) => (&s[EXTENDED.len()..], 64),
        _ => return Err(invalid()),
    };
    if encoded.len() != (len * 8usize).div_ceil(6) {
        return Err(invalid());
    }
    let bytes = URL_SAFE_NO_PAD.decode(encoded).map_err(|_| invalid())?;
    if bytes.len() != len {
        return Err(invalid());
    }
    let id = EndpointId::from_bytes(bytes[..32].try_into().map_err(|_| invalid())?)
        .map_err(|_| invalid())?;
    let pass = bytes[32..48].try_into().map_err(|_| invalid())?;
    let secret = if len == 64 {
        Some(bytes[48..].try_into().map_err(|_| invalid())?)
    } else {
        None
    };
    Ok((id, pass, secret))
}

impl State {
    fn available(&self) -> AppResult<()> {
        if self.stopped {
            return Err(AppError::param("P2P 节点已关闭。"));
        }
        if self.room.is_some() {
            return Err(AppError::param("请先退出当前房间。"));
        }
        Ok(())
    }
}

impl Rooms {
    pub(super) async fn stop(&self) {
        let mut state = self.0.lock().await;
        state.stopped = true;
        self.1.notify_waiters();
        state.room = None;
    }

    async fn host(
        &self,
        endpoint: &Endpoint,
        world: World,
        network: Option<Network>,
    ) -> AppResult<RoomInfo> {
        let cancelled = self.1.notified();
        self.0.lock().await.available()?;
        let id = endpoint.id();
        let mut secret = [0; 16];
        OsRng.fill_bytes(&mut secret);
        let port = endpoint
            .bound_sockets()
            .into_iter()
            .find(|s| s.is_ipv4())
            .map(|s| s.port());
        let assist = match (network, port) {
            (None, _) => Assist::Off("disabled"),
            (_, None) => Assist::Off("failed"),
            (Some(network), Some(port)) => tokio::select! {
                _ = cancelled => return Err(AppError::param("已取消创建房间。")),
                helper = Assist::start(secret, Some(port), network) => helper,
            },
        };
        let mut state = self.0.lock().await;
        state.available()?;
        if !world.is_open() {
            return Err(AppError::param("此世界已关闭，请重新对局域网开放。"));
        }
        let mut pass = [0u8; 16];
        OsRng.fill_bytes(&mut pass);
        let active = assist.status() == "active";
        let watch = world.clone();
        let rooms = self.clone();
        let worker = tokio::spawn(async move {
            loop {
                sleep(Duration::from_secs(1)).await;
                if !watch.is_open() {
                    let mut state = rooms.0.lock().await;
                    if state
                        .room
                        .as_ref()
                        .and_then(|r| r.host.as_ref())
                        .is_some_and(|h| h.1 == pass)
                    {
                        state.room = None;
                    }
                    break;
                }
            }
        });
        let room = Room {
            port: world.port,
            host: Some((world, pass, invite(id, pass, active.then_some(secret)))),
            legacy_code: active.then(|| invite(id, pass, None)),
            assist,
            peers: vec![],
            worker: worker.abort_handle(),
        };
        let info = room.info(endpoint);
        state.room = Some(room);
        Ok(info)
    }

    async fn join(
        &self,
        endpoint: &Endpoint,
        addr: EndpointAddr,
        pass: Pass,
        secret: Option<Pass>,
        network: Option<Network>,
    ) -> AppResult<RoomInfo> {
        tokio::select! {
            biased;
            _ = self.1.notified() => Err(AppError::param("已取消加入房间。")),
            result = self.connect_game(endpoint, addr, pass, secret, network) => result,
        }
    }

    async fn connect_game(
        &self,
        endpoint: &Endpoint,
        addr: EndpointAddr,
        pass: Pass,
        secret: Option<Pass>,
        network: Option<Network>,
    ) -> AppResult<RoomInfo> {
        self.0.lock().await.available()?;
        if endpoint.id() == addr.id {
            return Err(AppError::param("这是本机创建的房间，请把邀请码发给朋友。"));
        }
        let assist = match (secret, network) {
            (_, None) => Assist::Off("disabled"),
            (None, _) => Assist::Off("standard"),
            (Some(key), Some(network)) => Assist::start(key, None, network).await,
        };
        let conn = routes::connect(
            endpoint,
            addr,
            assist.forward(),
            matches!(network, Some(Network::Public)),
        )
        .await?;
        let auth = async {
            let (mut tx, mut rx) = conn.open_bi().await.map_err(io::Error::other)?;
            tx.write_all(&pass).await.map_err(io::Error::other)?;
            tx.finish().map_err(io::Error::other)?;
            rx.read_u8().await
        };
        if !matches!(timeout(TIMEOUT, auth).await, Ok(Ok(1))) {
            conn.close(1u32.into(), b"not admitted");
            return Err(AppError::api(
                "房间已关闭、已满或邀请码已失效，请向房主确认。",
            ));
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| AppError::api("无法为游戏分配本机连接端口。"))?;
        let port = listener.local_addr()?.port();
        let mut state = self.0.lock().await;
        state.available()?;
        let rooms = self.clone();
        let peer = conn.clone();
        let worker = tokio::spawn(async move {
            accept_game(listener, &peer).await;
            let mut state = rooms.0.lock().await;
            if state
                .room
                .as_ref()
                .is_some_and(|r| r.host.is_none() && r.peers[0].stable_id() == peer.stable_id())
            {
                state.room = None;
            }
        });
        let room = Room {
            host: None,
            legacy_code: None,
            assist,
            port,
            peers: vec![conn],
            worker: worker.abort_handle(),
        };
        let info = room.info(endpoint);
        state.room = Some(room);
        Ok(info)
    }

    async fn admit(&self, conn: &Connection) -> Option<(World, SendStream)> {
        let (tx, mut rx) = conn.accept_bi().await.ok()?;
        let pass = rx.read_to_end(16).await.ok()?;
        let mut state = self.0.lock().await;
        let room = state.room.as_mut()?;
        let (world, expected, _) = room.host.as_ref()?;
        if pass != expected
            || room.peers.len() >= 8
            || room.peers.iter().any(|p| p.remote_id() == conn.remote_id())
        {
            return None;
        }
        room.peers.push(conn.clone());
        Some((world.clone(), tx))
    }
}

impl ProtocolHandler for Rooms {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let Ok(Some((world, mut tx))) = timeout(TIMEOUT, self.admit(&conn)).await else {
            conn.close(1u32.into(), b"not admitted");
            return Ok(());
        };
        if tx.write_all(&[1]).await.is_ok() && tx.finish().is_ok() {
            let mut streams = JoinSet::new();
            loop {
                tokio::select! {
                    stream = conn.accept_bi() => {
                        let Ok((tx, mut rx)) = stream else { break };
                        if streams.len() >= 4 { continue; }
                        let world = world.clone();
                        streams.spawn(async move {
                            let init = async {
                                let header = handshake(&mut rx).await?;
                                let mut socket = world.connect().await?;
                                socket.write_all(&header).await?;
                                Ok::<_, io::Error>(socket)
                            };
                            if let Ok(Ok(socket)) = timeout(TIMEOUT, init).await {
                                bridge(socket, tx, rx).await;
                            }
                        });
                    }
                    _ = streams.join_next(), if !streams.is_empty() => {}
                }
            }
        }
        let mut state = self.0.lock().await;
        if let Some(room) = state.room.as_mut().filter(|r| r.host.is_some()) {
            room.peers.retain(|p| p.stable_id() != conn.stable_id());
        }
        Ok(())
    }
}

async fn accept_game(listener: TcpListener, conn: &Connection) {
    let mut streams = JoinSet::new();
    // 可以先加入房间，再启动游戏。一旦游戏退出，就释放访客的本机端口。
    let game = || {
        crate::commands::launch::get_game_state()
            .data
            .filter(|s| s.running)
            .map(|s| (s.pid, s.started_at))
    };
    let mut session = game();
    let mut watch = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = conn.closed() => break,
            _ = watch.tick() => {
                let current = game();
                if session.is_some() && current != session { break; }
                session = current;
            }
            socket = listener.accept() => {
                let Ok((mut game, _)) = socket else { break };
                if streams.len() >= 4 { continue; }
                let peer = conn.clone();
                streams.spawn(async move {
                    let init = async {
                        game.set_nodelay(true)?;
                        let data = handshake(&mut game).await?;
                        let (mut tx, rx) = peer.open_bi().await.map_err(io::Error::other)?;
                        tx.write_all(&data).await.map_err(io::Error::other)?;
                        Ok::<_, io::Error>((tx, rx))
                    };
                    if let Ok(Ok((tx, rx))) = timeout(TIMEOUT, init).await {
                        bridge(game, tx, rx).await;
                    }
                });
            }
            _ = streams.join_next(), if !streams.is_empty() => {}
        }
    }
}

async fn bridge(mut tcp: TcpStream, mut tx: SendStream, mut rx: RecvStream) {
    let (mut rd, mut wr) = tcp.split();
    let outbound = async {
        copy(&mut rd, &mut tx).await?;
        tx.shutdown().await
    };
    let inbound = async {
        copy(&mut rx, &mut wr).await?;
        wr.shutdown().await
    };
    let _ = tokio::try_join!(outbound, inbound);
}

async fn node() -> AppResult<(Endpoint, Rooms)> {
    ensure_started().await?;
    let guard = runtime().lock().await;
    let rt = guard
        .as_ref()
        .ok_or_else(|| AppError::api("P2P 节点已关闭。"))?;
    Ok((rt.endpoint.clone(), rt.rooms.clone()))
}

#[tauri::command]
pub async fn create_game_room(port: u16, assist: Option<bool>, dedicated:Option<bool>) -> ApiResp<RoomInfo> {
    to_resp(
        async {
            let world = if dedicated==Some(true){World::dedicated(port).await?}else{World::select(port).await?};
            let (endpoint, rooms) = node().await?;
            // 只在生成邀请码前等待节点发布地址。停止和退出不受这个等待影响。
            let _ = timeout(TIMEOUT, endpoint.online()).await;
            rooms
                .host(
                    &endpoint,
                    world,
                    assist.unwrap_or(false).then_some(Network::Public),
                )
                .await
        }
        .await,
    )
}

#[tauri::command]
pub async fn join_game_room(code: String, assist: Option<bool>) -> ApiResp<RoomInfo> {
    to_resp(
        async {
            let (id, pass, secret) = decode(&code)?;
            let (endpoint, rooms) = node().await?;
            rooms
                .join(
                    &endpoint,
                    id.into(),
                    pass,
                    secret,
                    assist.unwrap_or(false).then_some(Network::Public),
                )
                .await
        }
        .await,
    )
}

#[tauri::command]
pub async fn leave_game_room(dedicated:Option<bool>) -> ApiResp<()> {
    if let Some(rt) = runtime().lock().await.as_ref() {
        let mut state=rt.rooms.0.lock().await;
        if dedicated==Some(true) && !state.room.as_ref().and_then(|r|r.host.as_ref()).is_some_and(|h|h.0.started_at.starts_with("server-")){return ApiResp::err(409,"此房间与当前服务器无关");}
        rt.rooms.1.notify_waiters();
        state.room = None;
    }
    ApiResp::ok(())
}

#[tauri::command]
pub async fn get_game_room() -> ApiResp<Option<RoomInfo>> {
    if let Some(rt) = runtime().lock().await.as_ref() {
        return ApiResp::ok(
            rt.rooms
                .0
                .lock()
                .await
                .room
                .as_ref()
                .map(|r| r.info(&rt.endpoint)),
        );
    }
    ApiResp::ok(None)
}
