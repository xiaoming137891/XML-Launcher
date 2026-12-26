//! One scheduler per batch. Lowering the cap only affects new files: in-flight
//! requests keep their sockets, partially written output and cancellation policy.
use super::{
    append_log, aria, aria2_sem, candidate_urls, file_matches, file_size, native, routing::Routes,
    should_use_aria2, DlTask, Progress,
};
use crate::{
    commands::{launch, transfers::Batch},
    error::{AppError, AppResult},
};
use futures_util::{stream::FuturesUnordered, StreamExt};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};

pub(super) struct Scheduler<'a> {
    pub batch: &'a Batch,
    pub client: reqwest::Client,
    pub aria2: Option<&'a Path>,
    pub mode: &'a str,
    pub automatic: bool,
    pub routes: Routes,
}

// Add slots cautiously when the link is healthy. Halve on repeated failures
// or two consecutive congested intervals. Manual settings remain fixed.
struct Parallelism {
    max: usize,
    cap: usize,
    adaptive: bool,
    since: Instant,
    bytes: u64,
    last_rate: f64,
    dips: u8,
    retries: u64,
}
impl Parallelism {
    fn new(max: usize, adaptive: bool) -> Self {
        Self {
            max,
            cap: if adaptive {
                max.min((max / 2).max(4))
            } else {
                max
            },
            adaptive,
            since: Instant::now(),
            bytes: 0,
            last_rate: 0.,
            dips: 0,
            retries: 0,
        }
    }

    fn observe(&mut self, now: Instant, bytes: u64, retries: u64) {
        let elapsed = now.duration_since(self.since);
        if !self.adaptive || elapsed < Duration::from_secs(1) {
            return;
        }
        let rate = bytes.saturating_sub(self.bytes) as f64 / elapsed.as_secs_f64();
        let errors = retries.saturating_sub(self.retries);
        self.since = now;
        self.bytes = bytes;
        self.retries = retries;
        if rate == 0. && errors == 0 {
            return;
        } // cached files only
        if rate < self.last_rate * 0.65 {
            self.dips += 1;
        } else {
            self.dips = 0;
        }
        if errors >= 2 || self.dips >= 2 {
            self.cap = (self.cap / 2).max(2).min(self.max);
            self.last_rate = 0.;
            self.dips = 0;
        } else if self.dips == 0 {
            if errors == 0 && rate >= self.last_rate * 0.9 {
                self.cap = (self.cap + (self.max / 8).max(1)).min(self.max);
            }
            self.last_rate = rate;
        }
    }
}

impl Scheduler<'_> {
    async fn fetch(&self, t: &DlTask) -> AppResult<u64> {
        let mut control = t.dest.as_os_str().to_owned();
        control.push(".aria2");
        let legacy = Path::new(&control);
        let mut urls = self
            .batch
            .run(false, async {
                // Old builds sometimes wrote segmented files directly to the final path.
                if !legacy.exists()
                    && (t.size == 0 || file_size(&t.dest) == t.size)
                    && file_matches(&t.dest, t.sha1.as_deref())
                {
                    return Ok(Vec::new());
                }
                let mut urls = candidate_urls(t, self.mode);
                if urls.is_empty() {
                    return Err(AppError::param("下载任务缺少地址"));
                }
                self.routes.rank(&self.client, &mut urls, t.size).await;
                Ok(urls)
            })
            .await?;
        if urls.is_empty() {
            return Ok(file_size(&t.dest));
        }

        if let Some(exe) = self
            .aria2
            .filter(|_| should_use_aria2(t) && !native::resumable(t))
        {
            // A job still waiting for an external slot owns no output and can
            // be cancelled immediately, unlike a running child process.
            let _permit = self
                .batch
                .run(false, async {
                    aria2_sem()
                        .acquire()
                        .await
                        .map_err(|_| AppError::inner("aria2 队列已关闭"))
                })
                .await?;
            match self
                .batch
                .run(true, aria::download(exe, &urls, t, self.automatic))
                .await
            {
                Ok(()) => {
                    append_log("INFO", &format!("aria2 加速下载完成: {}", t.name));
                    let _ = std::fs::remove_file(legacy);
                    return Ok(file_size(&t.dest));
                }
                Err(e) if e.code == 499 => return Err(e),
                Err(e) => {
                    append_log(
                        "WARN",
                        &format!("aria2 失败，回退内置下载器: {} ({})", t.name, e.msg),
                    );
                    if e.code == 502 && self.automatic && urls.len() > 1 {
                        self.routes.failed(&urls[0]);
                        urls.rotate_left(1);
                    }
                }
            }
        }
        // A failed child no longer owns the output. Restore native pause/cancel handling.
        let len = self
            .batch
            .run(
                false,
                native::download(&self.client, &urls, t, &self.routes, self.automatic),
            )
            .await?;
        if should_use_aria2(t) {
            aria::discard_partial(&t.dest);
        }
        if legacy.exists() {
            let _ = std::fs::remove_file(legacy);
        }
        Ok(len)
    }

    pub(super) async fn run(
        &self,
        app: Option<&AppHandle>,
        stage: &str,
        tasks: Vec<DlTask>,
        max: usize,
        adaptive: bool,
    ) -> AppResult<()> {
        let total = tasks.len();
        let mut limits = Parallelism::new(max.min(total), adaptive);
        self.batch
            .configure(tasks.iter().map(|t| t.size), limits.cap);
        let mut pending = tasks.into_iter().enumerate();
        let mut running = FuturesUnordered::new();
        let mut done: usize = 0;
        let mut first_error = None;
        let work = async {
            loop {
                while !self.batch.is_cancelled() && running.len() < limits.cap {
                    let Some((id, mut t)) = pending.next() else {
                        break;
                    };
                    t.sha1 = t.sha1.filter(|s| !s.trim().is_empty());
                    running.push(async move {
                        let result = self.batch.file(id, t.size, self.fetch(&t)).await;
                        (t.name, result)
                    });
                }
                let Some((name, result)) = running.next().await else {
                    break;
                };
                limits.observe(
                    Instant::now(),
                    self.batch.transferred(),
                    self.batch.retries(),
                );
                self.batch.set_concurrency(limits.cap);
                // A long run of cached files can otherwise starve status events.
                if (done + 1).is_multiple_of(32) {
                    tokio::task::yield_now().await;
                }
                if let Err(e) = result {
                    first_error.get_or_insert(e);
                    continue;
                }
                done += 1;
                if done == 1 || done == total || done.is_multiple_of((total / 240).max(1)) {
                    launch::track_files(done);
                    if let Some(h) = app {
                        let _ = h.emit(
                            "download-progress",
                            Progress {
                                stage: stage.to_owned(),
                                done,
                                total,
                                name,
                            },
                        );
                    }
                }
            }
            if self.batch.is_cancelled() {
                return Err(AppError::new(499, "已取消本批下载"));
            }
            first_error.map_or(Ok(()), Err)
        };
        self.batch
            .report(app, stage, total, self.aria2.is_some(), work)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::super::sha1_file;
    use super::*;

    #[test]
    fn official_never_adds_bmcl_client_alias_and_mirror_keeps_official_fallback() {
        let t = DlTask::new(
            "https://piston-data.mojang.com/example/client.jar",
            "client.jar".into(),
            None,
            "client.jar",
        )
        .with_alt(format!("{}/version/1.20.1/client", super::super::BMCLAPI));
        assert_eq!(candidate_urls(&t, "official"), vec![t.url.clone()]);
        let mirror = candidate_urls(&t, "mirror");
        assert!(mirror[0].starts_with(super::super::BMCLAPI));
        assert_eq!(mirror[1], t.url);
    }

    #[tokio::test]
    #[ignore = "live public library downloads; run explicitly with an isolated launcher home"]
    async fn live_libraries_mix_engines_and_reuse_verified_cache() {
        let scratch = std::env::temp_dir().join(format!("xml-batch-{}", uuid::Uuid::new_v4()));
        let tasks = [
            (
                "com/google/code/gson/gson/2.10/gson-2.10.jar",
                286235,
                "dd9b193aef96e973d5a11ab13cd17430c2e4306b",
            ),
            (
                "com/google/guava/guava/31.1-jre/guava-31.1-jre.jar",
                2959479,
                "60458f877d055d0c9114d9e1a2efb737b4bc282c",
            ),
        ]
        .into_iter()
        .map(|(path, size, hash)| {
            let name = path.rsplit('/').next().unwrap();
            DlTask::new(
                format!("https://libraries.minecraft.net/{path}"),
                scratch.join(name),
                Some(hash.to_owned()),
                name,
            )
            .with_size(size)
        })
        .collect::<Vec<_>>();
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("../aria2/aria2c.exe");
        for cached in [false, true] {
            let batch = Batch::start(0);
            let scheduler = Scheduler {
                batch: &batch,
                client: super::super::http(15).unwrap(),
                mode: "auto",
                automatic: true,
                aria2: exe.is_file().then_some(&exe),
                routes: Routes::new(true),
            };
            let now = Instant::now();
            let result = tokio::time::timeout(
                Duration::from_secs(100),
                scheduler.run(None, "library", tasks.clone(), 16, true),
            )
            .await;
            let verified = tasks.iter().all(|task| sha1_file(&task.dest) == task.sha1);
            eprintln!(
                "cached={cached}, transferred={}, retries={}, verified={verified}, elapsed={:?}",
                batch.transferred(),
                batch.retries(),
                now.elapsed()
            );
            if !verified || cached {
                let _ = std::fs::remove_dir_all(&scratch);
            }
            result.unwrap().unwrap();
            assert!(verified);
            if cached {
                assert_eq!(batch.transferred(), 0);
            } else {
                assert!(batch.transferred() >= 3_245_714);
            }
        }
    }
    #[test]
    fn healthy_windows_grow_and_congestion_backs_off_without_changing_fixed_limits() {
        let mut a = Parallelism::new(16, true);
        let mut fixed = Parallelism::new(11, false);
        let start = a.since;
        for (i, (bytes, retries, expected)) in [
            (1000, 0, 10),
            (2000, 0, 12),
            (2100, 0, 12),
            (2200, 0, 6),
            (2700, 2, 3),
            (2800, 4, 2),
        ]
        .into_iter()
        .enumerate()
        {
            let now = start + Duration::from_secs(i as u64 + 1);
            a.observe(now, bytes, retries);
            fixed.observe(now, bytes, retries);
            assert_eq!(a.cap, expected);
            assert_eq!(fixed.cap, 11);
        }
    }
}
