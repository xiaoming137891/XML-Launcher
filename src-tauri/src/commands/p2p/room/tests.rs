use super::*;
use iroh::{endpoint::presets, protocol::Router};

async fn local_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .path_selector(Arc::new(LowestLatency))
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .bind()
        .await
        .unwrap()
}

fn test_world(socket: &TcpListener) -> World {
    World {
        port: socket.local_addr().unwrap().port(),
        pid: std::process::id(),
        started_at: "local-test".to_string(),
    }
}

const HANDSHAKE: &[u8] = b"\x10\x00\xff\x05\x09localhost\x63\xdd\x01";
const STATUS: &[u8] = br#"{"version":{"protocol":767},"description":"Test"}"#;

async fn reply(socket: &TcpListener, response: &[u8]) {
    let (mut client, _) = socket.accept().await.unwrap();
    let header = handshake(&mut client).await.unwrap();
    assert_eq!(&header[..14], &HANDSHAKE[..14]);
    assert_eq!(client.read_u16().await.unwrap(), 256);
    client
        .write_all(&[(response.len() + 2) as u8, 0, response.len() as u8])
        .await
        .unwrap();
    client.write_all(response).await.unwrap();
}

#[tokio::test]
async fn minecraft_status_and_process_are_required() {
    let world = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = test_world(&world);
    assert!(target.is_open());
    assert!(World::select(target.port).await.is_err());
    let (valid, _) = tokio::join!(target.check_status(), reply(&world, STATUS));
    valid.unwrap();
    let (invalid, _) = tokio::join!(target.check_status(), reply(&world, b"{}"));
    assert!(invalid.is_err());
    assert!(handshake(&mut &b"not minecraft"[..]).await.is_err());
    assert!(decode("127.0.0.1:25565").is_err());
    assert!(decode("XML1-incomplete").is_err());
    drop(world);
    assert!(!target.is_open());
}

async fn wait_for_exit(rooms: &Rooms) {
    timeout(TIMEOUT, async {
        while rooms.0.lock().await.room.is_some() {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn two_local_nodes_connect_revoke_and_disconnect() {
    let server = local_endpoint().await;
    let client = local_endpoint().await;
    let host = Rooms::default();
    let guest = Rooms::default();
    let router = Router::builder(server.clone())
        .accept(ALPN, host.clone())
        .spawn();
    let world = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let info = host.host(&server, test_world(&world), None).await.unwrap();
    let (id, pass, _) = decode(&info.code.unwrap()).unwrap();
    assert_eq!(id, server.id());
    let addr = EndpointAddr::new(id).with_ip_addr(server.bound_sockets()[0]);
    let joined = guest
        .join(&client, addr.clone(), pass, None, None)
        .await
        .unwrap();
    assert!(!joined.hosting && joined.code.is_none() && joined.peers.len() == 1);
    assert_eq!(
        host.0
            .lock()
            .await
            .room
            .as_ref()
            .unwrap()
            .info(&server)
            .peers
            .len(),
        1
    );

    let mut game = TcpStream::connect((Ipv4Addr::LOCALHOST, joined.port))
        .await
        .unwrap();
    assert!(game.peer_addr().unwrap().ip().is_loopback());
    game.write_all(HANDSHAKE).await.unwrap();
    game.write_all(&[1, 0]).await.unwrap();
    timeout(TIMEOUT, reply(&world, STATUS)).await.unwrap();
    let mut reply = vec![0u8; 3 + STATUS.len()];
    timeout(TIMEOUT, game.read_exact(&mut reply))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&reply[3..], STATUS);
    drop(game);

    host.0.lock().await.room = None;
    wait_for_exit(&guest).await;
    assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, joined.port))
        .await
        .is_err());
    let info = host.host(&server, test_world(&world), None).await.unwrap();
    let (_, next, _) = decode(&info.code.unwrap()).unwrap();
    assert_ne!(pass, next);
    assert!(guest
        .join(&client, addr.clone(), pass, None, None)
        .await
        .is_err());
    guest
        .join(&client, addr.clone(), next, None, None)
        .await
        .unwrap();

    guest.0.lock().await.room = None;
    timeout(TIMEOUT, async {
        while !host.0.lock().await.room.as_ref().unwrap().peers.is_empty() {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    guest
        .join(&client, addr.clone(), next, None, None)
        .await
        .unwrap();

    drop(world);
    wait_for_exit(&host).await;
    wait_for_exit(&guest).await;
    let world = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let info = host.host(&server, test_world(&world), None).await.unwrap();
    let (_, pass, _) = decode(&info.code.unwrap()).unwrap();
    guest.join(&client, addr, pass, None, None).await.unwrap();
    host.stop().await;
    wait_for_exit(&guest).await;
    assert!(host.0.lock().await.available().is_err());
    client.close().await;
    router.shutdown().await.unwrap();
}

#[test]
fn both_invitation_formats_are_strict_and_compatible() {
    let id = iroh::SecretKey::generate().public();
    let pass = [11; 16];
    let secret = [17; 16];
    let old = invite(id, pass, None);
    let new = invite(id, pass, Some(secret));
    assert_eq!(decode(&old).unwrap(), (id, pass, None));
    assert_eq!(decode(&new).unwrap(), (id, pass, Some(secret)));
    assert!(!old.contains(&URL_SAFE_NO_PAD.encode(secret)));
    assert!(decode(&new.replace(EXTENDED, PREFIX)).is_err());
    assert!(decode(&old.replace(PREFIX, EXTENDED)).is_err());
    assert!(decode(&(new.clone() + "127.0.0.1:80")).is_err());
    assert!(decode(&new[..new.len() - 1]).is_err());
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires verified EasyTier Windows package and free UDP 37621; no public network"]
async fn assisted_game_uses_real_core_and_cleans_up() {
    let peer = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    check_assisted_room(Network::Local(peer)).await;
}

// 仅显式指定本测试时连接公共协调入口，两个游戏节点均绑定回环，不公布游戏地址。
#[cfg(windows)]
#[tokio::test]
#[ignore = "live public discovery; run separately from other assisted tests"]
async fn live_assisted_room() {
    check_assisted_room(Network::Public).await;
}

#[cfg(windows)]
async fn check_assisted_room(network: Network) {
    let server = local_endpoint().await;
    let client = local_endpoint().await;
    let host = Rooms::default();
    let guest = Rooms::default();
    let router = Router::builder(server.clone())
        .accept(ALPN, host.clone())
        .spawn();
    let world = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let local = Some(network);
    let info = host.host(&server, test_world(&world), local).await.unwrap();
    assert_eq!(info.assist, "active");
    let (id, pass, key) = decode(info.code.as_deref().unwrap()).unwrap();
    assert!(key.is_some());
    assert_eq!(
        decode(info.legacy_code.as_deref().unwrap()).unwrap(),
        (id, pass, None)
    );
    let before = std::time::Instant::now();
    let joined = guest
        .join(&client, id.into(), pass, key, local)
        .await
        .unwrap();
    eprintln!(
        "Room connected in {:?} via {}",
        before.elapsed(),
        joined.assist
    );
    assert_eq!(joined.assist, "active");
    assert!(joined.peers[0].assisted);
    assert!(
        host.0
            .lock()
            .await
            .room
            .as_ref()
            .unwrap()
            .info(&server)
            .peers[0]
            .assisted
    );
    let mut game = TcpStream::connect((Ipv4Addr::LOCALHOST, joined.port))
        .await
        .unwrap();
    game.write_all(HANDSHAKE).await.unwrap();
    game.write_all(&[1, 0]).await.unwrap();
    timeout(TIMEOUT, reply(&world, STATUS)).await.unwrap();
    let mut result = vec![0u8; 3 + STATUS.len()];
    timeout(TIMEOUT, game.read_exact(&mut result))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&result[3..], STATUS);
    drop(game);
    // 双向传输大于路径 MTU 的数据，检查字节顺序及完整性。
    timeout(Duration::from_secs(12), async {
        let mut game = TcpStream::connect((Ipv4Addr::LOCALHOST, joined.port))
            .await
            .unwrap();
        game.write_all(HANDSHAKE).await.unwrap();
        let (mut remote, _) = world.accept().await.unwrap();
        handshake(&mut remote).await.unwrap();
        let mut data = vec![0u8; 256 * 1024];
        OsRng.fill_bytes(&mut data);
        let mut received = vec![0; data.len()];
        let (written, read) = tokio::join!(game.write_all(&data), remote.read_exact(&mut received));
        written.unwrap();
        read.unwrap();
        assert!(data == received);
        let (written, read) = tokio::join!(remote.write_all(&data), game.read_exact(&mut received));
        written.unwrap();
        read.unwrap();
        assert!(data == received);
    })
    .await
    .unwrap();
    let port = guest
        .0
        .lock()
        .await
        .room
        .as_ref()
        .unwrap()
        .assist
        .forward()
        .unwrap();
    guest.stop().await;
    host.stop().await;
    timeout(TIMEOUT, async {
        while std::net::UdpSocket::bind(port).is_err()
            || std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, loopback::HOST_PORT)).is_err()
        {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    client.close().await;
    router.shutdown().await.unwrap();
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "requires verified EasyTier Windows package, uses only local sockets"]
async fn offline_assist_falls_back_and_shutdown_cancels_probe() {
    let server = local_endpoint().await;
    let client = local_endpoint().await;
    let host = Rooms::default();
    let guest = Rooms::default();
    let router = Router::builder(server.clone())
        .accept(ALPN, host.clone())
        .spawn();
    let world = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let info = host.host(&server, test_world(&world), None).await.unwrap();
    let (id, pass, _) = decode(info.code.as_deref().unwrap()).unwrap();
    let addr = EndpointAddr::new(id).with_ip_addr(server.bound_sockets()[0]);
    let absent = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let network = Some(Network::Local(absent));
    let joined = guest
        .join(&client, addr.clone(), pass, Some([42; 16]), network)
        .await
        .unwrap();
    assert_eq!(joined.assist, "unavailable");
    assert!(!joined.peers[0].assisted);
    assert_eq!(joined.relays.len(), 4);
    guest.stop().await;
    let other = Rooms::default();
    let pending = other.join(&client, addr.clone(), pass, Some([45; 16]), network);
    let stop = async {
        sleep(Duration::from_millis(800)).await;
        other.stop().await;
    };
    let (aborted, _) = timeout(Duration::from_secs(4), async {
        tokio::join!(pending, stop)
    })
    .await
    .unwrap();
    assert!(aborted.is_err());
    assert!(other.0.lock().await.room.is_none());
    host.stop().await;
    client.close().await;
    router.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "live iroh public relay connectivity; requires internet"]
async fn live_room_with_no_discovery_and_no_direct_paths() {
    // 每次都使用临时密钥，不读写用户目录。禁用直连和地址发布，只走内置生产中继。
    async fn relay_only() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .clear_ip_transports()
            .relay_mode(iroh::RelayMode::Default)
            .path_selector(Arc::new(LowestLatency))
            .bind()
            .await
            .unwrap()
    }
    let host = Rooms::default();
    let guest = Rooms::default();
    let (server, client) = tokio::join!(relay_only(), relay_only());
    let router = Router::builder(server.clone())
        .accept(ALPN, host.clone())
        .spawn();
    let world = TcpListener::bind("127.0.0.1:0").await.unwrap();
    timeout(Duration::from_secs(24), async {
        tokio::join!(server.online(), client.online());
    })
    .await
    .unwrap();
    let info = host.host(&server, test_world(&world), None).await.unwrap();
    eprintln!(
        "Relay report: {}",
        serde_json::to_string(&info.relays).unwrap()
    );
    let (id, pass, _) = decode(info.code.as_deref().unwrap()).unwrap();
    let joined = guest
        .join(&client, id.into(), pass, None, Some(Network::Public))
        .await
        .unwrap();
    assert_eq!(joined.assist, "standard");
    assert_eq!(joined.peers[0].relay, Some(true));
    assert!(!joined.peers[0].assisted);
    let mut game = TcpStream::connect((Ipv4Addr::LOCALHOST, joined.port))
        .await
        .unwrap();
    game.write_all(HANDSHAKE).await.unwrap();
    game.write_all(&[1, 0]).await.unwrap();
    timeout(TIMEOUT, reply(&world, STATUS)).await.unwrap();
    let mut reply = vec![0u8; 3 + STATUS.len()];
    timeout(TIMEOUT, game.read_exact(&mut reply))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(&reply[3..], STATUS);
    guest.stop().await;
    host.stop().await;
    client.close().await;
    router.shutdown().await.unwrap();
}
