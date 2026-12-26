//! Batch-local source selection. Probes never write a file or count as downloaded bytes.
use futures_util::{stream::FuturesUnordered, StreamExt};
use reqwest::{header, Client, StatusCode, Url};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{OnceCell, Semaphore};

const SAMPLE: u64 = 64 * 1024;
const RACE_LIMIT: Duration = Duration::from_millis(1500);
const COOLDOWN: Duration = Duration::from_secs(30);

fn origin(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some(url.origin().ascii_serialization())
}

#[derive(Default)]
struct History {
    cooldown: Option<Instant>,
    // Small requests are latency-bound. Compare larger ones by time per 64 KiB.
    costs_us: [Option<u64>; 2],
}

type Race = Arc<OnceCell<Option<String>>>;

pub(super) struct Routes {
    automatic: bool,
    races: Mutex<HashMap<Vec<String>, Race>>,
    history: Mutex<HashMap<String, History>>,
    slots: Semaphore,
}

impl Routes {
    pub(super) fn new(automatic: bool) -> Self {
        Self {
            automatic,
            races: Mutex::default(),
            history: Mutex::default(),
            slots: Semaphore::new(2),
        }
    }

    // All files in the same group share a single race, including concurrent
    // tasks with the same candidates in a different order. Store no file URLs.
    fn race(&self, mut keys: Vec<String>) -> Option<Race> {
        keys.sort();
        let mut races = self.races.lock().unwrap_or_else(|e| e.into_inner());
        if races.len() >= 16 && !races.contains_key(&keys) {
            return None;
        }
        Some(races.entry(keys).or_default().clone())
    }

    pub(super) async fn rank(&self, client: &Client, urls: &mut [String], size: u64) {
        if !self.automatic || urls.len() < 2 {
            return;
        }
        let mut candidates = Vec::new();
        for url in urls.iter() {
            if let Some(key) = origin(url) {
                if !candidates.iter().any(|(k, _)| *k == key) {
                    candidates.push((key, url.as_str()));
                }
            }
            if candidates.len() == 3 {
                break;
            }
        }
        if candidates.len() < 2 {
            return;
        }
        let keys = candidates.iter().map(|(key, _)| key.clone()).collect();
        let winner = if let Some(race) = self.race(keys) {
            race.get_or_init(|| async {
                // Busy batches can skip probing other groups instead of queueing
                // the actual download behind several slow test requests.
                let _slot = self.slots.try_acquire().ok()?;
                let mut probes = FuturesUnordered::new();
                for (key, url) in candidates {
                    probes.push(async move { sample(client, url, size).await.map(|()| key) });
                }
                let first = async {
                    while let Some(result) = probes.next().await {
                        if result.is_some() {
                            return result;
                        }
                    }
                    None
                };
                tokio::time::timeout(RACE_LIMIT, first).await.ok().flatten()
            })
            .await
            .clone()
        } else {
            None
        };
        let history = self.history.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        urls.sort_by_cached_key(|url| {
            let Some(key) = origin(url) else {
                return (true, u64::MAX, true);
            };
            let preferred = winner.as_ref() == Some(&key);
            let stats = history.get(&key);
            let cooling = stats.and_then(|h| h.cooldown).is_some_and(|t| t > now);
            let cost = stats.and_then(|h| h.costs_us[usize::from(size >= SAMPLE)]);
            // Trust the race unless real transfers show a material advantage.
            let score = match (cost, preferred) {
                (Some(us), true) => us - us / 5,
                (Some(us), false) => us,
                (None, true) => 0,
                (None, false) => u64::MAX,
            };
            (cooling, score, !preferred)
        });
    }

    pub(super) fn failed(&self, url: &str) {
        if !self.automatic {
            return;
        }
        if let Some(key) = origin(url) {
            let mut history = self.history.lock().unwrap_or_else(|e| e.into_inner());
            history.entry(key).or_default().cooldown = Some(Instant::now() + COOLDOWN);
        }
    }

    pub(super) fn succeeded(&self, url: &str, bytes: u64, elapsed: Duration) {
        if !self.automatic || bytes == 0 || elapsed.is_zero() {
            return;
        }
        let Some(key) = origin(url) else { return };
        let large = bytes >= SAMPLE;
        let mut cost = elapsed.as_micros();
        if large {
            cost = cost * SAMPLE as u128 / bytes as u128;
        }
        let mut history = self.history.lock().unwrap_or_else(|e| e.into_inner());
        let stats = history.entry(key).or_default();
        let avg = &mut stats.costs_us[usize::from(large)];
        *avg = Some(avg.map_or(cost, |prev| (3 * prev as u128 + cost) / 4) as u64);
        // An older, concurrent request finishing must not clear a recent failure.
    }
}

// Compare the time to receive the same prefix, including connection setup.
// Drop losers (and servers ignoring Range) without buffering entire responses.
async fn sample(client: &Client, url: &str, size: u64) -> Option<()> {
    let goal = if size == 0 { SAMPLE } else { size.min(SAMPLE) };
    let mut response = client
        .get(url)
        .header(header::RANGE, format!("bytes=0-{}", goal - 1))
        .header(header::ACCEPT_ENCODING, "identity")
        .send()
        .await
        .ok()?;
    if response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|s| s.to_str().ok())
        .is_some_and(|s| s.starts_with("text/html"))
    {
        return None;
    }
    let length = match response.status() {
        StatusCode::OK => response.content_length(),
        StatusCode::PARTIAL_CONTENT => {
            let range = response
                .headers()
                .get(header::CONTENT_RANGE)?
                .to_str()
                .ok()?;
            let (end, total) = range.strip_prefix("bytes 0-")?.split_once('/')?;
            let total = total.parse::<u64>().ok()?;
            if end.parse::<u64>().ok()?.checked_add(1)? != goal.min(total) {
                return None;
            }
            Some(total)
        }
        _ => return None,
    };
    if length.is_some_and(|len| len == 0 || (size > 0 && len != size)) {
        return None;
    }
    let mut received = 0;
    while received < goal.min(length.unwrap_or(goal)) {
        let Some(chunk) = response.chunk().await.ok()? else {
            return (received > 0 && size == 0 && length.is_none()).then_some(());
        };
        received += chunk.len() as u64;
    }
    Some(())
}

/// Only useful when an automatic, unthrottled request has another source.
/// Require three consecutive slow windows; one stall or pause cannot trigger it.
pub(super) struct SlowWatch {
    since: Instant,
    bytes: u64,
    slow: u8,
}

impl SlowWatch {
    pub(super) fn new() -> Self {
        Self {
            since: Instant::now(),
            bytes: 0,
            slow: 0,
        }
    }

    pub(super) fn observe(&mut self, bytes: usize) -> bool {
        self.observe_at(bytes, Instant::now())
    }

    fn observe_at(&mut self, bytes: usize, now: Instant) -> bool {
        self.bytes += bytes as u64;
        let elapsed = now.duration_since(self.since);
        if elapsed < Duration::from_secs(2) {
            return false;
        }
        if self.bytes as f64 / elapsed.as_secs_f64() < 65536.0 {
            self.slow = self.slow.saturating_add(1);
        } else {
            self.slow = 0;
        }
        self.since = now;
        self.bytes = 0;
        self.slow >= 3
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        net::{TcpListener, TcpStream},
    };

    async fn range_request(listener: &TcpListener) -> TcpStream {
        let (socket, _) = listener.accept().await.unwrap();
        let mut request = BufReader::new(socket);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(request.read_line(&mut headers).await.unwrap(), 0);
        }
        assert!(headers.to_lowercase().contains("range: bytes=0-65535"));
        request.into_inner()
    }

    #[tokio::test]
    async fn simultaneous_files_share_one_race_and_choose_first_complete_sample() {
        let slow = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let fast = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let a = format!("http://{}/a", slow.local_addr().unwrap());
        let b = format!("http://{}/a", fast.local_addr().unwrap());
        let mut urls = [a.clone(), b.clone()];
        let mut more = [format!("{b}2"), format!("{a}2")];
        let client = Client::builder().no_proxy().build().unwrap();
        let routes = Routes::new(true);
        let serve = async {
            let (mut left, mut right) = tokio::join!(range_request(&slow), range_request(&fast));
            let headers = b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-65535/131072\r\nContent-Length: 65536\r\nConnection: close\r\n\r\n";
            left.write_all(headers).await.unwrap();
            left.write_all(b"x").await.unwrap();
            tokio::time::sleep(Duration::from_millis(10)).await;
            right.write_all(headers).await.unwrap();
            right.write_all(&vec![0; SAMPLE as usize]).await.unwrap();
            left
        };
        let run = async {
            tokio::join!(
                serve,
                routes.rank(&client, &mut urls, 2 * SAMPLE),
                routes.rank(&client, &mut more, 2 * SAMPLE)
            )
        };
        tokio::time::timeout(Duration::from_secs(4), run)
            .await
            .unwrap();
        assert_eq!(urls[0], b);
        assert_eq!(more[0], format!("{b}2"));

        routes.succeeded(&a, SAMPLE, Duration::from_millis(40));
        routes.succeeded(&b, SAMPLE, Duration::from_millis(200));
        routes.rank(&client, &mut urls, SAMPLE).await;
        assert_eq!(urls[0], a);
        routes.failed(&a);
        routes.succeeded(&a, SAMPLE, Duration::from_millis(1));
        routes.rank(&client, &mut urls, SAMPLE).await;
        assert_eq!(urls[0], b);
        for listener in [&slow, &fast] {
            assert!(
                tokio::time::timeout(Duration::from_millis(20), listener.accept())
                    .await
                    .is_err()
            );
        }
    }

    #[tokio::test]
    async fn one_origin_and_manual_mode_preserve_order_without_probes() {
        let client = Client::builder().no_proxy().build().unwrap();
        for (automatic, second) in [(true, "127.0.0.1"), (false, "127.0.0.1:2")] {
            let routes = Routes::new(automatic);
            let mut urls = ["http://127.0.0.1/a".into(), format!("http://{second}/b")];
            routes.failed(&urls[0]);
            routes.rank(&client, &mut urls, SAMPLE).await;
            assert_eq!(urls[0], "http://127.0.0.1/a");
            assert!(routes.races.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn a_pause_or_brief_dip_does_not_trigger_a_switch() {
        let mut watch = SlowWatch::new();
        let t = watch.since;
        assert!(!watch.observe_at(1, t + Duration::from_secs(10)));
        assert!(!watch.observe_at(1, t + Duration::from_secs(12)));
        assert!(!watch.observe_at(256 * 1024, t + Duration::from_secs(14)));
        assert!(!watch.observe_at(4096, t + Duration::from_secs(16)));
        assert!(!watch.observe_at(4096, t + Duration::from_secs(18)));
        assert!(watch.observe_at(4096, t + Duration::from_secs(20)));
    }
}
