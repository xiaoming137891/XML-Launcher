use super::*;
use crate::commands::transfers::Batch;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("xml-native-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn task(&self, url: &str, data: &[u8], hashed: bool) -> DlTask {
        DlTask::new(
            url,
            self.0.join("test.bin"),
            hashed.then(|| sha1_bytes(data)),
            "test",
        )
        .with_size(data.len() as u64)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn endpoint() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/file", listener.local_addr().unwrap());
    (listener, url)
}

async fn request(listener: &TcpListener, offset: Option<u64>, if_range: Option<&str>) -> TcpStream {
    let (socket, _) = listener.accept().await.unwrap();
    let mut reader = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert_ne!(reader.read_line(&mut headers).await.unwrap(), 0);
    }
    let field = |name: &str| {
        headers
            .lines()
            .filter_map(|s| s.split_once(':'))
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
    };
    assert_eq!(
        field("range"),
        offset.map(|n| format!("bytes={n}-")).as_deref()
    );
    assert_eq!(field("if-range"), if_range);
    reader.into_inner()
}

// Hold the connection open until the reader has actually consumed the prefix.
async fn wait_for_prefix(t: &DlTask, size: usize) {
    while !fs::read(part_path(&t.dest)).is_ok_and(|bytes| bytes.len() == size) {
        sleep(Duration::from_millis(5)).await;
    }
    assert!(!t.dest.exists());
}

async fn check(
    t: &DlTask,
    urls: &[String],
    data: &[u8],
    serve: impl std::future::Future<Output = ()>,
) -> (u64, u64) {
    let client = Client::builder().no_proxy().build().unwrap();
    let batch = Batch::start(0);
    batch.configure(std::iter::once(t.size), 1);
    let routes = Routes::new(true);
    let transfer = batch.file(
        0,
        t.size,
        batch.run(false, download(&client, urls, t, &routes, true)),
    );
    let run = async { tokio::join!(serve, transfer) };
    let ((), result) = timeout(Duration::from_secs(12), run).await.unwrap();
    result.unwrap();
    assert_eq!(fs::read(&t.dest).unwrap(), data);
    assert!(!part_path(&t.dest).exists());
    assert!(!validator_path(&t.dest).exists());
    (batch.transferred(), batch.retries())
}

const FULL: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabcdef";
const HALF: &[u8] = b"HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 3-5/6\r\nConnection: close\r\n\r\ndef";

#[tokio::test]
async fn disconnect_resumes_by_hash_or_strong_same_url_tag_only() {
    for (hash, same_url, tag, resume) in [
        (true, false, "", true),
        (false, true, "\"v1\"", true),
        (false, false, "\"v1\"", false),
        (false, true, "W/\"v1\"", false),
        (false, false, "", false),
    ] {
        let (origin, a) = endpoint().await;
        let (mirror, b) = endpoint().await;
        let scratch = Scratch::new();
        let t = scratch.task(&a, b"abcdef", hash);
        let urls = if same_url { vec![a] } else { vec![a, b] };
        let serve = async {
            let mut first = request(&origin, None, None).await;
            let etag = if tag.is_empty() {
                String::new()
            } else {
                format!("ETag: {tag}\r\n")
            };
            let prefix = if resume { "abc" } else { "BAD" };
            let partial = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n{etag}Connection: close\r\n\r\n{prefix}"
            );
            first.write_all(partial.as_bytes()).await.unwrap();
            wait_for_prefix(&t, 3).await;
            drop(first);
            let next = if same_url { &origin } else { &mirror };
            let mut second =
                request(next, resume.then_some(3), (resume && !hash).then_some(tag)).await;
            second
                .write_all(if resume { HALF } else { FULL })
                .await
                .unwrap();
        };
        assert_eq!(
            check(&t, &urls, b"abcdef", serve).await,
            (if resume { 6 } else { 9 }, 1)
        );
    }
}

#[tokio::test]
async fn ignored_unsatisfiable_or_inconsistent_ranges_restart_cleanly() {
    for reply in [
        FULL,
        b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        b"HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 2-4/6\r\nConnection: close\r\n\r\ncde",
        b"HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 3-5/6\r\nETag: \"v2\"\r\nConnection: close\r\n\r\ndef",
    ] {
        let (origin, url) = endpoint().await;
        let scratch = Scratch::new();
        let t = scratch.task(&url, b"abcdef", false);
        fs::write(part_path(&t.dest), b"BAD").unwrap();
        fs::write(validator_path(&t.dest), format!("{}\n\"v1\"", sha1_bytes(url.as_bytes()))).unwrap();
        let serve = async {
            let mut first = request(&origin, Some(3), Some("\"v1\"")).await;
            first.write_all(reply).await.unwrap();
            drop(first);
            if reply != FULL {
                request(&origin, None, None).await.write_all(FULL).await.unwrap();
            }
        };
        assert_eq!(check(&t, &[url], b"abcdef", serve).await, (6, 0));
    }
}

#[tokio::test]
async fn corrupt_resumed_file_is_discarded_before_retry_and_cached_bytes_are_not_metered() {
    let (origin, a) = endpoint().await;
    let (mirror, b) = endpoint().await;
    let scratch = Scratch::new();
    let t = scratch.task(&a, b"abcdef", true);
    fs::write(part_path(&t.dest), b"BAD").unwrap();
    let serve = async {
        request(&origin, Some(3), None)
            .await
            .write_all(HALF)
            .await
            .unwrap();
        let mut retry = request(&mirror, None, None).await;
        assert!(!part_path(&t.dest).exists());
        assert!(!t.dest.exists());
        retry.write_all(FULL).await.unwrap();
    };
    assert_eq!(check(&t, &[a, b], b"abcdef", serve).await, (9, 1));
}

#[tokio::test]
async fn sustained_trickle_switches_to_backup_before_origin_disconnects() {
    let (origin, a) = endpoint().await;
    let (mirror, b) = endpoint().await;
    let scratch = Scratch::new();
    let data = vec![b'x'; 160 * 1024];
    let size = data.len() as u64;
    let t = scratch.task(&a, &data, true);
    let serve = async {
        let mut slow = request(&origin, None, None).await;
        slow.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\nx").as_bytes())
            .await
            .unwrap();
        wait_for_prefix(&t, 1).await;
        for _ in 0..3 {
            sleep(Duration::from_millis(2100)).await;
            slow.write_all(b"x").await.unwrap();
        }
        let mut fast = request(&mirror, Some(4), None).await;
        let reply = format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes 4-{}/{size}\r\n\r\n", size-4, size-1);
        fast.write_all(reply.as_bytes()).await.unwrap();
        fast.write_all(&data[4..]).await.unwrap();
        drop(slow);
    };
    assert_eq!(check(&t, &[a, b], &data, serve).await, (size, 1));
}
