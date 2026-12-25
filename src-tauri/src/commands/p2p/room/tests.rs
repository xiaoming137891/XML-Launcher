use super::*;
use iroh::{endpoint::presets, protocol::Router};

async fn local_endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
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
    let info = host.host(server.id(), test_world(&world)).await.unwrap();
    let (id, pass) = decode(&info.code.unwrap()).unwrap();
    assert_eq!(id, server.id());
    let addr = EndpointAddr::new(id).with_ip_addr(server.bound_sockets()[0]);
    let joined = guest.join(&client, addr.clone(), pass).await.unwrap();
    assert!(!joined.hosting && joined.code.is_none() && joined.peers.len() == 1);
    assert_eq!(
        host.0
            .lock()
            .await
            .room
            .as_ref()
            .unwrap()
            .info()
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
    let info = host.host(server.id(), test_world(&world)).await.unwrap();
    let (_, next) = decode(&info.code.unwrap()).unwrap();
    assert_ne!(pass, next);
    assert!(guest.join(&client, addr.clone(), pass).await.is_err());
    guest.join(&client, addr.clone(), next).await.unwrap();

    guest.0.lock().await.room = None;
    timeout(TIMEOUT, async {
        while !host.0.lock().await.room.as_ref().unwrap().peers.is_empty() {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    guest.join(&client, addr.clone(), next).await.unwrap();

    drop(world);
    wait_for_exit(&host).await;
    wait_for_exit(&guest).await;
    let world = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let info = host.host(server.id(), test_world(&world)).await.unwrap();
    let (_, pass) = decode(&info.code.unwrap()).unwrap();
    guest.join(&client, addr, pass).await.unwrap();
    host.stop().await;
    wait_for_exit(&guest).await;
    assert!(host.0.lock().await.available().is_err());
    client.close().await;
    router.shutdown().await.unwrap();
}
