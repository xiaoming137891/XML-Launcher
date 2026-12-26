//! Controls only the game files in one transfer batch. Launcher updates are independent.
use crate::error::{ApiResp, AppError, AppResult};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    future::Future,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};
use tokio::sync::watch;
use uuid::Uuid;

#[derive(Copy, Clone, PartialEq, Debug)]
enum State {
    Running,
    Paused,
    Cancelled,
}
type Registry = Mutex<HashMap<String, watch::Sender<State>>>;
fn registry() -> &'static Registry {
    static TASKS: OnceLock<Registry> = OnceLock::new();
    TASKS.get_or_init(|| Mutex::new(HashMap::new()))
}
pub(crate) fn concurrency(auto: usize, selected: u32) -> usize {
    (if selected == 0 {
        auto
    } else {
        selected as usize
    })
    .clamp(1, 64)
}

struct Meter {
    bytes: AtomicU64,
    retries: AtomicU64,
    bytes_per_second: u64,
    progress: Mutex<Progress>,
    state: watch::Receiver<State>,
}
tokio::task_local! {static METER: Arc<Meter>;}
tokio::task_local! {static FILE_ID: usize;}

// Network bytes only ever increase, even when a server ignores a Range request.
// File offsets can move backwards. Keeping them separate avoids counting a retry,
// a cached file or a resumed prefix as newly completed work.
#[derive(Default)]
struct ActiveFile {
    offset: u64,
    size: u64,
    sources: Vec<String>,
}

#[derive(Default)]
struct Progress {
    total: u64,
    unknown: usize,
    finished: u64,
    done: usize,
    active: HashMap<usize, ActiveFile>,
    concurrency: usize,
}

impl Progress {
    fn update(&mut self, id: usize, offset: u64, size: u64) {
        let Some(file) = self.active.get_mut(&id) else {
            return;
        };
        if size > 0 && file.size != size {
            if file.size == 0 {
                self.unknown = self.unknown.saturating_sub(1);
            }
            self.total = self.total.saturating_sub(file.size).saturating_add(size);
            file.size = size;
        }
        file.offset = if file.size > 0 {
            offset.min(file.size)
        } else {
            offset
        };
    }

    fn completed(&self) -> u64 {
        self.active
            .values()
            .fold(self.finished, |n, f| n.saturating_add(f.offset))
    }

    fn known_total(&self) -> u64 {
        if self.unknown == 0 {
            self.total
        } else {
            0
        }
    }

    fn hosts(&self) -> BTreeSet<&str> {
        self.active
            .values()
            .flat_map(|f| f.sources.iter().map(String::as_str))
            .collect()
    }
}

impl Meter {
    fn progress(&self) -> std::sync::MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub(crate) fn source(url: &str) {
    set_hosts(std::iter::once(url));
}

pub(crate) fn sources(urls: &[String]) {
    set_hosts(urls.iter().map(String::as_str));
}

fn set_hosts<'a>(urls: impl Iterator<Item = &'a str>) {
    let Ok(id) = FILE_ID.try_with(|id| *id) else {
        return;
    };
    let hosts = urls
        .filter_map(|url| {
            let url = reqwest::Url::parse(url).ok()?;
            Some(url.host_str()?.to_owned())
        })
        .collect();
    METER.with(|meter| {
        if let Some(file) = meter.progress().active.get_mut(&id) {
            file.sources = hosts;
        }
    });
}

pub(crate) fn file_progress(completed: u64, total: u64) {
    let _ = FILE_ID.try_with(|id| {
        METER.with(|meter| meter.progress().update(*id, completed, total));
    });
}

// aria2 is only started for unlimited transfers. Its console readout gives
// completed bytes, unlike file length which can include unwritten segments.
pub(crate) fn external_progress(completed: u64, total: u64, received_delta: u64) {
    let _ = METER.try_with(|m| m.bytes.fetch_add(received_delta, Ordering::Relaxed));
    file_progress(completed, total);
}

pub(crate) fn cancelled() -> bool {
    METER
        .try_with(|m| *m.state.borrow() == State::Cancelled)
        .unwrap_or(false)
}

pub(crate) fn retry() {
    let _ = METER.try_with(|m| m.retries.fetch_add(1, Ordering::Relaxed));
}

// An external job may have waited for a process slot while the user paused.
pub(crate) async fn wait_running() -> AppResult<()> {
    let Ok(mut rx) = METER.try_with(|m| m.state.clone()) else {
        return Ok(());
    };
    loop {
        let state = *rx.borrow_and_update();
        match state {
            State::Running => return Ok(()),
            State::Cancelled => return Err(AppError::new(499, "已取消本批下载")),
            State::Paused => rx
                .changed()
                .await
                .map_err(|_| AppError::new(499, "下载任务已结束"))?,
        }
    }
}

#[derive(Default)]
struct SpeedWindow(VecDeque<(Instant, u64)>);

impl SpeedWindow {
    fn sample(&mut self, now: Instant, bytes: u64) -> u64 {
        const WINDOW: Duration = Duration::from_secs(3);
        self.0.push_back((now, bytes));
        // Retain the sample just before the window boundary to account for
        // scheduler jitter. Interpolate that interval instead of dropping it.
        while self.0.len() > 1 && now.duration_since(self.0[1].0) >= WINDOW {
            self.0.pop_front();
        }
        let (start, baseline) = self.0[0];
        let elapsed = now.duration_since(start);
        if elapsed < Duration::from_millis(200) {
            return 0;
        }
        let mut received = bytes.saturating_sub(baseline) as f64;
        if elapsed > WINDOW && self.0.len() > 1 {
            let (second, next) = self.0[1];
            received -= next.saturating_sub(baseline) as f64 * (elapsed - WINDOW).as_secs_f64()
                / second.duration_since(start).as_secs_f64();
        }
        (received / elapsed.min(WINDOW).as_secs_f64()).round() as u64
    }
}

// Share a timeline across all rate-limited game downloads. Never hold the lock
// across a sleep: a paused file must not prevent other batches from proceeding.
fn reserve(next: &mut Option<Instant>, now: Instant, bytes: u64, rate: u64) -> Instant {
    let start = next.unwrap_or(now).max(now);
    let end = start + Duration::from_secs_f64(bytes as f64 / rate as f64);
    *next = Some(end);
    end
}

pub(crate) async fn received(bytes: usize) {
    let Ok(meter) = METER.try_with(Arc::clone) else {
        return;
    };
    let rate = meter.bytes_per_second;
    if rate == 0 {
        meter.bytes.fetch_add(bytes as u64, Ordering::Relaxed);
        return;
    }
    static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
    let mut remaining = bytes as u64;
    while remaining > 0 {
        // Reserve at most 20 ms per file to keep cancellation and small files responsive.
        let count = remaining.min((rate / 50).max(1));
        let now = Instant::now();
        let deadline = reserve(
            &mut NEXT.lock().unwrap_or_else(|e| e.into_inner()),
            now,
            count,
            rate,
        );
        // Small writes can share one timer tick. Their cost remains on the timeline.
        if deadline.duration_since(now) >= Duration::from_millis(4) {
            tokio::time::sleep_until(deadline.into()).await;
        }
        meter.bytes.fetch_add(count, Ordering::Relaxed);
        remaining -= count;
    }
}

#[tauri::command]
pub fn control_download(id: String, action: String) -> ApiResp<()> {
    let state = match action.as_str() {
        "pause" => State::Paused,
        "resume" => State::Running,
        "cancel" => State::Cancelled,
        _ => return ApiResp::err(400, "请选择暂停、继续或取消"),
    };
    let Ok(map) = registry().lock() else {
        return ApiResp::err(500, "无法访问下载队列");
    };
    let Some(tx) = map.get(&id) else {
        return ApiResp::err(400, "这批文件已处理完毕");
    };
    if *tx.borrow() != State::Cancelled {
        tx.send_replace(state);
    }
    ApiResp::ok(())
}

pub(crate) struct Batch {
    id: String,
    state: watch::Receiver<State>,
    meter: Arc<Meter>,
}
impl Batch {
    pub(crate) fn start(limit_kib: u32) -> Self {
        let id = Uuid::new_v4().to_string();
        let (tx, state) = watch::channel(State::Running);
        if let Ok(mut map) = registry().lock() {
            map.insert(id.clone(), tx);
        }
        Self {
            id,
            state: state.clone(),
            meter: Arc::new(Meter {
                bytes: AtomicU64::new(0),
                retries: AtomicU64::new(0),
                bytes_per_second: u64::from(limit_kib) * 1024,
                progress: Mutex::default(),
                state,
            }),
        }
    }

    pub(crate) fn configure(&self, sizes: impl Iterator<Item = u64>, concurrency: usize) {
        let mut p = self.meter.progress();
        p.concurrency = concurrency;
        for size in sizes {
            p.total = p.total.saturating_add(size);
            p.unknown += usize::from(size == 0);
        }
    }

    pub(crate) fn set_concurrency(&self, value: usize) {
        self.meter.progress().concurrency = value;
    }

    pub(crate) fn transferred(&self) -> u64 {
        self.meter.bytes.load(Ordering::Relaxed)
    }

    pub(crate) fn retries(&self) -> u64 {
        self.meter.retries.load(Ordering::Relaxed)
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        *self.state.borrow() == State::Cancelled
    }

    pub(crate) async fn file(
        &self,
        id: usize,
        size: u64,
        work: impl Future<Output = AppResult<u64>>,
    ) -> AppResult<()> {
        self.meter.progress().active.insert(
            id,
            ActiveFile {
                size,
                ..Default::default()
            },
        );
        let result = FILE_ID.scope(id, work).await;
        let mut p = self.meter.progress();
        if let Ok(len) = result {
            p.update(id, len, len);
            p.finished = p.finished.saturating_add(len);
            p.done += 1;
        }
        p.active.remove(&id);
        result.map(|_| ())
    }
    pub(crate) async fn run<T>(
        &self,
        external: bool,
        request: impl Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        let mut rx = self.state.clone();
        let task = METER.scope(self.meter.clone(), request);
        tokio::pin!(task);
        let mut started = false;
        loop {
            let state = *rx.borrow_and_update();
            // aria2 owns its output until the child exits. Never clean up the stage under it.
            if state == State::Cancelled && (!external || !started) {
                return Err(AppError::new(499, "已取消本批下载"));
            }
            let ready = state == State::Running || (started && external);
            started |= ready;
            tokio::select! {
                biased;
                change=rx.changed()=>{if change.is_err(){return Err(AppError::new(499,"下载任务已结束"));}},
                result=&mut task, if ready=>{
                    if *rx.borrow()==State::Cancelled {return Err(AppError::new(499,"已取消本批下载"));}
                    return result;
                }
            }
        }
    }

    pub(crate) fn link_launch(
        &self,
        stage: &str,
        total: usize,
    ) -> Option<crate::commands::launch::preparation::BatchLink> {
        crate::commands::launch::track_batch(&self.id, stage, total)
    }

    pub(crate) async fn report<T>(
        &self,
        app: Option<&AppHandle>,
        stage: &str,
        total: usize,
        external: bool,
        work: impl Future<Output = T>,
    ) -> T {
        let _launch_batch = self.link_launch(stage, total);
        let Some(app) = app else {
            return work.await;
        };
        let mut interval = tokio::time::interval(Duration::from_millis(500));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut rx = self.state.clone();
        let mut speeds = SpeedWindow::default();
        let mut previous = State::Running;
        // The first event is sent below immediately.
        interval.reset();
        tokio::pin!(work);
        loop {
            let state = *rx.borrow_and_update();
            if state != previous {
                speeds = SpeedWindow::default();
                previous = state;
            }
            let speed = if state == State::Running {
                speeds.sample(Instant::now(), self.transferred())
            } else {
                0
            };
            let event = {
                let p = self.meter.progress();
                serde_json::json!({
                    "id":self.id, "stage":stage, "total":total, "done":p.done,
                    "external":external, "speed":speed, "sources":p.hosts(),
                    "completedBytes":p.completed(), "totalBytes":p.known_total(),
                    "concurrency":p.concurrency,
                    "status":match state {State::Running=>"active",State::Paused=>"paused",State::Cancelled=>"cancelled"}
                })
            };
            let _ = app.emit("transfer-status", event);
            tokio::select! {
                value=&mut work=>{
                    let _ = app.emit("transfer-status",serde_json::json!({"id":self.id,"status":"finished"}));
                    return value
                },
                _=rx.changed()=>{},
                _=interval.tick()=>{}
            }
        }
    }
}
impl Drop for Batch {
    fn drop(&mut self) {
        if let Ok(mut map) = registry().lock() {
            map.remove(&self.id);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_second_average_smooths_bursts_and_returns_to_zero() {
        let mut window = SpeedWindow::default();
        let start = Instant::now();
        let mut sample = |ms, bytes| window.sample(start + Duration::from_millis(ms), bytes);
        assert_eq!(sample(0, 0), 0);
        assert_eq!(sample(500, 1500), 3000);
        assert_eq!(sample(1000, 1500), 1500);
        assert_eq!(sample(3100, 1500), 400);
        assert_eq!(sample(3500, 1500), 0);
        assert_eq!(sample(6500, 4500), 1000);
        assert_eq!(sample(10_000, 4500), 0);
    }

    #[tokio::test]
    async fn native_and_external_count_actual_traffic_and_distinct_file_offsets() {
        let batch = Batch::start(0);
        batch.configure([100, 0, 900].into_iter(), 3);
        assert_eq!(batch.meter.progress().known_total(), 0);
        // Cache hits count towards progress without contributing to network speed.
        batch.file(0, 100, async { Ok(100) }).await.unwrap();
        batch
            .file(
                1,
                0,
                batch.run(false, async {
                    source("https://host.test/file?private=1");
                    received(70).await;
                    file_progress(70, 1000);
                    batch
                        .file(
                            2,
                            900,
                            batch.run(true, async {
                                sources(&[
                                    "https://mirror.test/a".to_owned(),
                                    "https://host.test/b".to_owned(),
                                ]);
                                external_progress(450, 900, 50); // resumed prefix of 400
                                let p = batch.meter.progress();
                                assert_eq!(p.completed(), 620);
                                assert_eq!(p.known_total(), 2000);
                                assert_eq!(
                                    p.hosts().into_iter().collect::<Vec<_>>(),
                                    ["host.test", "mirror.test"]
                                );
                                drop(p);
                                external_progress(900, 900, 450);
                                Ok(900)
                            }),
                        )
                        .await?;
                    file_progress(0, 1000); // server ignored Range
                    assert_eq!(batch.meter.progress().completed(), 1000);
                    received(1000).await;
                    Ok(1000)
                }),
            )
            .await
            .unwrap();
        assert_eq!(batch.transferred(), 1570);
        let p = batch.meter.progress();
        assert!(p.hosts().is_empty());
        assert_eq!(p.done, 3);
        assert_eq!(p.completed(), p.known_total());
    }

    #[test]
    fn legacy_settings_preserve_defaults_and_custom_limits_round_trip() {
        use crate::models::Settings;
        let mut settings: Settings = serde_json::from_str(r#"{"memory_mb":3072}"#).unwrap();
        assert_eq!(settings.download_limit_kib, 0);
        assert_eq!(concurrency(16, settings.download_concurrency), 16);
        assert_eq!(concurrency(32, settings.download_concurrency), 32);
        assert!(!settings.first_launch_chinese);
        assert_eq!(concurrency(32, 1), 1);
        assert_eq!(concurrency(16, 64), 64);
        assert_eq!(concurrency(16, u32::MAX), 64);
        settings.download_concurrency = 6;
        settings.download_limit_kib = 512;
        settings.first_launch_chinese = true;
        let json = serde_json::to_string(&settings).unwrap();
        let saved: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(saved.download_concurrency, 6);
        assert_eq!(saved.download_limit_kib, 512);
        assert!(saved.first_launch_chinese);
        assert_eq!(saved.memory_mb, 3072);
    }

    #[test]
    fn overlapping_requests_pay_for_all_bytes_and_idle_time_does_not_accumulate() {
        let now = Instant::now();
        let mut next = None;
        assert_eq!(
            reserve(&mut next, now, 256, 1024),
            now + Duration::from_millis(250)
        );
        assert_eq!(
            reserve(&mut next, now, 768, 1024),
            now + Duration::from_secs(1)
        );
        let later = now + Duration::from_secs(30);
        assert_eq!(
            reserve(&mut next, later, 512, 1024),
            later + Duration::from_millis(500)
        );
    }

    #[tokio::test]
    async fn parallel_files_share_one_throughput_limit() {
        let batch = Batch::start(2);
        let started = Instant::now();
        let file = || {
            batch.run(false, async {
                received(128).await;
                Ok(())
            })
        };
        let (a, b) = tokio::join!(file(), file());
        a.unwrap();
        b.unwrap();
        // 256 bytes at 2 KiB/s cost 125 ms together, versus 62.5 ms per file.
        assert!(started.elapsed() >= Duration::from_millis(115));
        assert_eq!(batch.meter.bytes.load(Ordering::Relaxed), 256);
    }

    #[tokio::test]
    async fn a_throttled_batch_is_cancellable_and_other_requests_are_unaffected() {
        let slow = Batch::start(1);
        let task = slow.run(false, async {
            received(4096).await;
            Ok(())
        });
        tokio::pin!(task);
        assert!(tokio::time::timeout(Duration::from_millis(30), &mut task)
            .await
            .is_err());
        let normal = Batch::start(0);
        normal
            .run(false, async {
                received(1024).await;
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(normal.meter.bytes.load(Ordering::Relaxed), 1024);
        assert_eq!(control_download(slow.id.clone(), "cancel".into()).code, 200);
        assert_eq!(task.await.unwrap_err().code, 499);
        assert!(slow.meter.bytes.load(Ordering::Relaxed) < 4096);
    }

    #[tokio::test]
    async fn pause_resume_and_cancel_are_local_and_do_not_restart_work() {
        let batch = Batch::start(0);
        let next = Batch::start(0);
        let action = |op: &str| control_download(batch.id.clone(), op.to_owned()).code;
        assert_eq!(action("pause"), 200);
        let task = batch.run(false, async { Ok(11) });
        tokio::pin!(task);
        assert!(tokio::time::timeout(Duration::from_millis(16), &mut task)
            .await
            .is_err());
        assert_eq!(next.run(false, async { Ok(42) }).await.unwrap(), 42);
        assert_eq!(action("resume"), 200);
        assert_eq!(task.await.unwrap(), 11);
        assert_eq!(action("cancel"), 200);
        assert_eq!(action("resume"), 200);
        assert_eq!(
            batch.run(false, async { Ok(11) }).await.unwrap_err().code,
            499
        );
    }
}
