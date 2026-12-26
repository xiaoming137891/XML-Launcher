//! One launch, including its own downloads. A delayed cancel must never stop a
//! different launch or terminate a game that already crossed the spawn boundary.
use crate::commands::transfers::control_download;
use crate::error::{AppError, AppResult};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Profile,
    Files,
    Java,
    Options,
    Starting,
    Finished,
}

#[derive(Clone, serde::Serialize)]
pub struct Progress {
    id: String,
    version: String,
    phase: Phase,
    cancelling: bool,
    stage: String,
    done: usize,
    total: usize,
    #[serde(skip)]
    batch: Option<String>,
}

// State and cancellation do not depend on a window or a live WebView.
trait Events: Send + Sync {
    fn progress(&self, state: &Progress);
    fn transfer(&self, stage: &str, message: &str);
}

impl Events for AppHandle {
    fn progress(&self, state: &Progress) {
        let _ = self.emit("launch-progress", state);
    }
    fn transfer(&self, stage: &str, message: &str) {
        let _ = self.emit(
            "download-state",
            serde_json::json!({"stage": stage, "msg": message}),
        );
    }
}

struct Attempt {
    app: Option<Box<dyn Events>>,
    progress: Mutex<Progress>,
    stop: Notify,
}

static ACTIVE: Mutex<Option<Arc<Attempt>>> = Mutex::new(None);
tokio::task_local! { static CURRENT: Arc<Attempt>; }

fn active() -> MutexGuard<'static, Option<Arc<Attempt>>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn is_active() -> bool {
    active().is_some()
}

/// Keep a new launch from reading a profile while its data directory changes.
pub(in crate::commands) fn with_version_status<T>(
    version: &str,
    work: impl FnOnce(bool) -> T,
) -> T {
    let slot = active();
    let preparing = slot.as_ref().is_some_and(|attempt| {
        let progress = attempt.state();
        progress.version.to_lowercase() == version.to_lowercase()
    });
    work(preparing)
}

pub(super) fn snapshot() -> Option<Progress> {
    let attempt = active().clone()?;
    let progress = attempt.state().clone();
    (progress.phase != Phase::Finished).then_some(progress)
}

fn cancelled() -> AppError {
    AppError::new(499, "已取消启动")
}

pub(super) fn cancel(id: &str) -> AppResult<()> {
    let attempt = active()
        .clone()
        .ok_or_else(|| AppError::new(409, "启动准备已结束"))?;
    attempt.cancel(id)
}

impl Attempt {
    fn new(app: Option<Box<dyn Events>>, version: &str) -> Arc<Self> {
        Arc::new(Self {
            app,
            stop: Notify::new(),
            progress: Mutex::new(Progress {
                id: uuid::Uuid::new_v4().to_string(),
                version: version.to_owned(),
                phase: Phase::Profile,
                cancelling: false,
                batch: None,
                stage: String::new(),
                done: 0,
                total: 0,
            }),
        })
    }

    fn state(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, state: &Progress) {
        if let Some(app) = &self.app {
            app.progress(state);
        }
    }

    // Cancelling and entering Starting use the same lock. Only one can win.
    fn advance(&self, phase: Phase) -> AppResult<()> {
        let mut p = self.state();
        if p.cancelling {
            return Err(cancelled());
        }
        p.phase = phase;
        self.emit(&p);
        Ok(())
    }

    fn cancel(&self, id: &str) -> AppResult<()> {
        let batch = {
            let mut p = self.state();
            if p.id != id || matches!(p.phase, Phase::Starting | Phase::Finished) {
                return Err(AppError::new(409, "启动准备已结束"));
            }
            p.cancelling = true;
            self.emit(&p);
            p.batch.clone()
        };
        if let Some(batch) = batch {
            let _ = control_download(batch, "cancel".into());
        }
        self.stop.notify_one();
        Ok(())
    }

    async fn run<T>(self: &Arc<Self>, work: impl Future<Output = AppResult<T>>) -> AppResult<T> {
        self.emit(&self.state());
        let result = CURRENT
            .scope(self.clone(), async {
                tokio::pin!(work);
                tokio::select! {
                    biased;
                    _ = self.stop.notified() => {
                        // Let the batch drain. aria2 may still own an output file.
                        // Plain manifest HTTP requests have no files to finalise.
                        let draining = self.state().batch.is_some();
                        if draining { let _ = work.await; }
                        Err(cancelled())
                    },
                    result = &mut work => result,
                }
            })
            .await;
        let mut p = self.state();
        let result = if p.cancelling {
            Err(cancelled())
        } else {
            result
        };
        if p.phase != Phase::Profile {
            if let Some(app) = &self.app {
                let (stage, msg) = match &result {
                    Ok(_) => ("done", "启动文件检查完成"),
                    Err(e) if e.code == 499 => ("done", "已取消启动"),
                    Err(e) => ("error", e.msg.as_str()),
                };
                app.transfer(stage, msg);
            }
        }
        p.phase = Phase::Finished;
        self.emit(&p);
        result
    }
}

pub(super) struct Session(Arc<Attempt>);
impl Session {
    pub(super) fn begin(app: AppHandle, version: &str) -> AppResult<Self> {
        let mut slot = active();
        if slot.is_some() {
            return Err(AppError::param("正在启动游戏，请稍候"));
        }
        let attempt = Attempt::new(Some(Box::new(app)), version);
        *slot = Some(attempt.clone());
        Ok(Self(attempt))
    }
    pub(super) fn advance(&self, phase: Phase) -> AppResult<()> {
        self.0.advance(phase)
    }
    pub(super) async fn run<T>(&self, work: impl Future<Output = AppResult<T>>) -> AppResult<T> {
        self.0.run(work).await
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        active().take();
    }
}

pub(crate) fn is_cancelled() -> bool {
    CURRENT.try_with(|a| a.state().cancelling).unwrap_or(false)
}

// Other installs use the same download functions, but have no CURRENT task.
pub(crate) fn track_batch(id: &str, stage: &str, total: usize) -> Option<BatchLink> {
    let attempt = CURRENT.try_with(Arc::clone).ok()?;
    let cancelling = {
        let mut p = attempt.state();
        p.batch = Some(id.to_owned());
        p.stage = stage.to_owned();
        p.total = total;
        p.done = 0;
        attempt.emit(&p);
        p.cancelling
    };
    if cancelling {
        let _ = control_download(id.to_owned(), "cancel".into());
    }
    Some(BatchLink(attempt))
}

pub(crate) fn track_files(done: usize) {
    let _ = CURRENT.try_with(|attempt| {
        let mut p = attempt.state();
        if !p.cancelling {
            p.done = done;
            attempt.emit(&p);
        }
    });
}

pub(crate) struct BatchLink(Arc<Attempt>);
impl Drop for BatchLink {
    fn drop(&mut self) {
        let mut p = self.0.state();
        p.batch = None;
        p.stage.clear();
        p.done = 0;
        p.total = 0;
        self.0.emit(&p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::transfers::Batch;
    use std::time::Duration;

    #[test]
    fn stale_cancel_cannot_stop_another_launch_or_an_existing_process() {
        let a = Attempt::new(None, "testing");
        assert_eq!(a.cancel("stale").unwrap_err().code, 409);
        a.advance(Phase::Starting).unwrap();
        let id = a.state().id.clone();
        assert_eq!(a.cancel(&id).unwrap_err().code, 409);
        assert!(!a.state().cancelling);
    }

    #[tokio::test]
    async fn cancel_stops_only_the_launch_batch_and_blocks_process_creation() {
        assert!(track_batch("not-a-launch", "client", 1).is_none());
        let a = Attempt::new(None, "testing");
        let id = a.state().id.clone();
        let batch = Batch::start(0);
        let task = a.run(async {
            a.advance(Phase::Files)?;
            let download = batch.run(false, std::future::pending::<AppResult<()>>());
            let _link = batch.link_launch("asset-verify", 10);
            download.await?;
            a.advance(Phase::Starting)
        });
        let cancel = async {
            tokio::task::yield_now().await;
            assert_eq!(a.state().total, 10);
            a.cancel(&id).unwrap();
            assert_eq!(a.advance(Phase::Starting).unwrap_err().code, 499);
        };
        let (result, _) =
            tokio::time::timeout(Duration::from_secs(2), async { tokio::join!(task, cancel) })
                .await
                .unwrap();
        assert_eq!(result.unwrap_err().code, 499);
        assert_eq!(a.state().phase, Phase::Finished);
        assert_eq!(
            Batch::start(0).run(false, async { Ok(7) }).await.unwrap(),
            7
        );
    }

    #[tokio::test]
    async fn cancel_interrupts_a_pending_manifest_request() {
        let a = Attempt::new(None, "testing");
        let id = a.state().id.clone();
        let request = a.run(std::future::pending::<AppResult<()>>());
        let cancel = async {
            tokio::task::yield_now().await;
            a.cancel(&id).unwrap();
        };
        let (r, _) = tokio::time::timeout(Duration::from_secs(2), async {
            tokio::join!(request, cancel)
        })
        .await
        .unwrap();
        assert_eq!(r.unwrap_err().code, 499);
    }
}
