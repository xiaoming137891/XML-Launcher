//! Controls only the game files in one transfer batch. Launcher updates are independent.
use crate::error::{ApiResp, AppError, AppResult};
use std::{
    collections::HashMap,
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
    bytes_per_second: u64,
}
tokio::task_local! {static METER: Arc<Meter>;}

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
            state,
            meter: Arc::new(Meter {
                bytes: AtomicU64::new(0),
                bytes_per_second: u64::from(limit_kib) * 1024,
            }),
        }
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
        let mut previous = 0;
        let mut stamp = Instant::now();
        let mut speed = 0;
        tokio::pin!(work);
        loop {
            let state = *rx.borrow_and_update();
            let _=app.emit("transfer-status",serde_json::json!({"id":self.id,"stage":stage,"total":total,"external":external,"speed":speed,
                "status":match state {State::Running=>"active",State::Paused=>"paused",State::Cancelled=>"cancelled"}}));
            tokio::select! {
                value=&mut work=>{
                    let _ = app.emit("transfer-status",serde_json::json!({"id":self.id,"status":"finished"}));
                    return value
                },
                _=rx.changed()=>{},
                _=interval.tick()=>{
                    let count=self.meter.bytes.load(Ordering::Relaxed);
                    let elapsed=stamp.elapsed().as_secs_f64();
                    if elapsed>=0.2{
                        speed=((count-previous) as f64/elapsed) as u64;
                        previous=count;stamp=Instant::now();
                    }
                }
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
