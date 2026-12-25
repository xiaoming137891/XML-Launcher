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
tokio::task_local! {static TRANSFER_BYTES:Arc<AtomicU64>;}

pub(crate) fn received(bytes: usize) {
    let _ = TRANSFER_BYTES.try_with(|n| n.fetch_add(bytes as u64, Ordering::Relaxed));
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
    bytes: Arc<AtomicU64>,
}
impl Batch {
    pub(crate) fn start() -> Self {
        let id = Uuid::new_v4().to_string();
        let (tx, state) = watch::channel(State::Running);
        if let Ok(mut map) = registry().lock() {
            map.insert(id.clone(), tx);
        }
        Self {
            id,
            state,
            bytes: Arc::default(),
        }
    }
    pub(crate) async fn run<T>(
        &self,
        external: bool,
        request: impl Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        let mut rx = self.state.clone();
        let task = TRANSFER_BYTES.scope(self.bytes.clone(), request);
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

    pub(crate) async fn report<T>(
        &self,
        app: Option<&AppHandle>,
        stage: &str,
        total: usize,
        external: bool,
        work: impl Future<Output = T>,
    ) -> T {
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
                    let count=self.bytes.load(Ordering::Relaxed);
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
    #[tokio::test]
    async fn pause_resume_and_cancel_are_local_and_do_not_restart_work() {
        let batch = Batch::start();
        let next = Batch::start();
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
