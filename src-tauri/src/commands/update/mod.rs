//! Signed, portable Windows updates. Mirror and GitHub share one verification key.
mod delta;
mod github;
#[cfg(feature = "release-tools")]
pub use delta::release_patches;
mod install;
mod publisher;
mod transport;

#[cfg(feature = "release-tools")]
pub use publisher::sign_release;

use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::util;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{digest, signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PUBLIC: &str = include_str!("../../../update-public.key");
const MAX_SIZE: u64 = 256 * 1024 * 1024;
const MAX_MANIFEST: usize = 96 * 1024;
const FOOTER: &[u8] = b"\0XML:repository:1\0";
const MANIFEST_DOMAIN: &[u8] = b"XML:windows-x64:manifest:1\0";

const DEFAULT_REPOSITORY: &str = "xiaoming137891/xml-launcher";
const DEFAULT_MIRROR: &str = "https://xiaoming137891.github.io/XML-Launcher";

// Publication reads this marker from the selected EXE, never from a filename.
pub(crate) fn identify_build() {
    std::hint::black_box(concat!(
        "\0XML:portable:",
        env!("CARGO_PKG_VERSION"),
        ":",
        include_str!("../../../update-public.key"),
        "\0"
    ));
}

fn normalize(input: &str) -> AppResult<String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    let raw = raw
        .strip_prefix("https://github.com/")
        .unwrap_or(raw)
        .trim_end_matches('/');
    let raw = raw.strip_suffix(".git").unwrap_or(raw);
    let invalid = || AppError::param("请填写公开 GitHub 仓库，格式为 用户名/仓库名");
    let (owner, name) = raw.split_once('/').ok_or_else(invalid)?;
    if owner.is_empty()
        || owner.len() > 39
        || owner.starts_with('-')
        || owner.ends_with('-')
        || owner.contains("--")
        || !owner
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        || name.is_empty()
        || name.len() > 100
        || matches!(name, "." | "..")
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err(invalid());
    }
    if raw.eq_ignore_ascii_case("Meloong-Git/PCL") {
        return Err(AppError::param(
            "这是原版 PCL 仓库。请用下方入口查看原版，XML 需要独立的发布仓库。",
        ));
    }
    Ok(raw.to_ascii_lowercase())
}

fn version(s: &str) -> AppResult<Version> {
    Version::parse(s)
        .ok()
        .filter(|v| v.pre.is_empty() && v.build.is_empty())
        .ok_or_else(|| AppError::param("请使用三段式正式版本号"))
}

fn key() -> AppResult<Vec<u8>> {
    STANDARD
        .decode(PUBLIC.trim())
        .ok()
        .filter(|k| k.len() == 32)
        .ok_or_else(|| AppError::inner("更新公钥无效"))
}

fn verify(public: &[u8], data: &[u8], sig: &[u8]) -> AppResult<()> {
    signature::UnparsedPublicKey::new(&signature::ED25519, public)
        .verify(data, sig)
        .map_err(|_| AppError::api("更新签名无效，已拒绝此更新"))
}

// A GitHub download remains a single portable file. The optional, signed trailer
// carries the repository for first run, without patching the original build.
fn embedded_repository(file: &mut (impl Read + Seek), public: &[u8]) -> AppResult<Option<String>> {
    let len = file.seek(SeekFrom::End(0))?;
    let trailer = FOOTER.len() + 1;
    if len < trailer as u64 {
        return Ok(None);
    }
    file.seek(SeekFrom::End(-(trailer as i64)))?;
    let mut tail = vec![0; trailer];
    file.read_exact(&mut tail)?;
    if &tail[1..] != FOOTER {
        return Ok(None);
    }
    let n = tail[0] as usize;
    if !(3..=140).contains(&n) || len < (64 + n + trailer) as u64 {
        return Err(AppError::api("内置仓库信息不完整"));
    }
    file.seek(SeekFrom::End(-((64 + n + trailer) as i64)))?;
    let mut repo = vec![0; n];
    let mut sig = [0; 64];
    file.read_exact(&mut repo)?;
    file.read_exact(&mut sig)?;
    verify(public, &[FOOTER, &repo].concat(), &sig)?;
    let name = std::str::from_utf8(&repo).map_err(|_| AppError::api("内置仓库地址无效"))?;
    Ok(Some(normalize(name)?))
}

#[derive(Serialize, Deserialize)]
struct Preferences {
    repository: String,
    auto_check: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    mirror: String,
}

#[derive(Serialize)]
pub struct UpdateConfig {
    repository: String,
    auto_check: bool,
    mirror: String,
    can_publish: bool,
}

impl Preferences {
    // Resolve only for network requests. Saving a blank field must keep it automatic.
    fn mirror_url(&self) -> &str {
        if self.mirror.is_empty() && self.repository == DEFAULT_REPOSITORY {
            DEFAULT_MIRROR
        } else {
            &self.mirror
        }
    }

    fn validated(mut self) -> AppResult<Self> {
        self.repository = normalize(&self.repository)?;
        self.mirror = transport::normalize_mirror(&self.mirror)?;
        Ok(self)
    }

    fn view(self) -> UpdateConfig {
        UpdateConfig {
            repository: self.repository,
            auto_check: self.auto_check,
            mirror: self.mirror,
            can_publish: publisher::has_local_key(),
        }
    }
}

fn config_path() -> PathBuf {
    util::launcher_dir().join("updater.json")
}

fn config() -> AppResult<Preferences> {
    let path = config_path();
    // Read the previous publisher's settings only when no shared config exists.
    let legacy = path.with_file_name("publisher.json");
    if path.exists() || legacy.exists() {
        let file = if path.exists() { path } else { legacy };
        return serde_json::from_slice::<Preferences>(&fs::read(file)?)?.validated();
    }
    let repo = embedded_repository(&mut File::open(std::env::current_exe()?)?, &key()?)?;
    Ok(Preferences {
        repository: repo.unwrap_or_else(|| DEFAULT_REPOSITORY.to_owned()),
        auto_check: true,
        mirror: String::new(),
    })
}

fn source() -> AppResult<Preferences> {
    let cfg = config()?;
    if cfg.repository.is_empty() {
        return Err(AppError::param("请先在设置中填写 XML 更新仓库"));
    }
    Ok(cfg)
}

fn repository() -> AppResult<String> {
    Ok(source()?.repository)
}

#[tauri::command]
pub fn update_config() -> ApiResp<UpdateConfig> {
    to_resp(config().map(Preferences::view))
}

#[tauri::command]
pub fn save_update_config(
    repository: String,
    auto_check: bool,
    mirror: String,
) -> ApiResp<UpdateConfig> {
    to_resp((|| {
        let cfg = Preferences {
            repository,
            auto_check,
            mirror,
        }
        .validated()?;
        util::write_json(&config_path(), &cfg)?;
        Ok(cfg.view())
    })())
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    repository: String,
    version: String,
    sha256: String,
    size: u64,
    notes: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signed {
    manifest: Manifest,
    signature: String,
}

impl Manifest {
    fn message(&self) -> AppResult<Vec<u8>> {
        let mut data = MANIFEST_DOMAIN.to_vec();
        serde_json::to_writer(&mut data, self)?;
        Ok(data)
    }
    fn available(&self) -> AppResult<bool> {
        Ok(version(&self.version)? > version(CURRENT)?)
    }
    fn validate(&self, repo: &str) -> AppResult<()> {
        version(&self.version)?;
        if self.repository != repo
            || repo.is_empty()
            || !(1..=MAX_SIZE).contains(&self.size)
            || self.notes.len() > 16384
            || self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(AppError::api("更新清单格式错误或与发布仓库不匹配"));
        }
        Ok(())
    }
}

fn authenticated_manifest(bytes: &[u8], repo: &str, public: &[u8]) -> AppResult<Manifest> {
    if bytes.len() > MAX_MANIFEST {
        return Err(AppError::api("更新清单过大"));
    }
    let signed: Signed = serde_json::from_slice(bytes)
        .map_err(|_| AppError::api("无法读取 XML 更新清单，请检查仓库与网络连接"))?;
    let sig = STANDARD
        .decode(&signed.signature)
        .map_err(|_| AppError::api("签名格式错误"))?;
    verify(public, &signed.manifest.message()?, &sig)?;
    signed.manifest.validate(repo)?;
    Ok(signed.manifest)
}

fn network_error(err: reqwest::Error) -> AppError {
    if err.is_timeout() {
        AppError::api("连接更新服务器超时，请稍后重试")
    } else {
        AppError::api("下载更新失败，请检查网络后重试")
    }
}

#[derive(Serialize)]
pub struct UpdateInfo {
    available: bool,
    delta_size: Option<u64>,
    #[serde(flatten)]
    manifest: Manifest,
}

#[tauri::command]
pub async fn check_update() -> ApiResp<UpdateInfo> {
    let result: AppResult<Option<UpdateInfo>> = async {
        let cfg = source()?;
        let Some(manifest) = transport::fetch(&cfg.repository, cfg.mirror_url())
            .await
            .map_err(|e| AppError::new(e.code, e.msg.replace("下载更新失败", "检查更新失败")))?
        else {
            return Ok(None);
        };
        Ok(Some(UpdateInfo {
            available: manifest.available()?,
            delta_size: if manifest.available()? {
                delta::find(&manifest, cfg.mirror_url())
                    .await
                    .map(|p| p.size)
            } else {
                None
            },
            manifest,
        }))
    }
    .await;
    match result {
        Ok(Some(info)) => ApiResp::ok(info),
        Ok(None) => ApiResp {
            code: 200,
            msg: "暂无正式版本".to_string(),
            data: None,
        },
        Err(err) => ApiResp::err(err.code, err.msg),
    }
}

fn hex(digest: digest::Digest) -> String {
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Serialize, Clone)]
struct Progress {
    stage: &'static str,
    received: u64,
    total: u64,
    speed: u64,
}

struct Staged {
    path: PathBuf,
    manifest: Manifest,
}
impl Drop for Staged {
    fn drop(&mut self) {
        if !self.path.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.path);
        }
    }
}
static STAGED: Mutex<Option<Staged>> = Mutex::const_new(None);

fn verify_download(manifest: &Manifest, received: u64, hash: digest::Digest) -> AppResult<()> {
    if received != manifest.size || hex(hash) != manifest.sha256 {
        return Err(AppError::api("更新包长度或 SHA-256 校验失败，已取消安装"));
    }
    Ok(())
}

async fn download(
    manifest: &Manifest,
    transfer: transport::Transfer,
    progress: impl Fn(Progress),
) -> AppResult<Staged> {
    let transport::Transfer {
        mut response,
        prefix,
    } = transfer;
    let path = util::exe_dir().join(format!(".xml-update-{}.part", uuid::Uuid::new_v4()));
    let file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)?;
    let staged = Staged {
        path,
        manifest: manifest.clone(),
    };
    let mut file = file;
    let total = staged.manifest.size;
    let mut hasher = digest::Context::new(&digest::SHA256);
    let mut received = prefix.len() as u64;
    hasher.update(&prefix);
    file.write_all(&prefix)?;
    drop(prefix);
    let mut at = Instant::now();
    let mut previous = received;
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        received += chunk.len() as u64;
        if received > total {
            return Err(AppError::api("更新包超过已签名的大小"));
        }
        hasher.update(&chunk);
        file.write_all(&chunk)?;
        let elapsed = at.elapsed().as_secs_f64();
        if elapsed >= 0.2 || received == total {
            let speed = ((received - previous) as f64 / elapsed.max(0.001)) as u64;
            progress(Progress {
                stage: "download",
                received,
                total,
                speed,
            });
            previous = received;
            at = Instant::now();
        }
    }
    verify_download(&staged.manifest, received, hasher.finish())?;
    file.sync_all()?;
    Ok(staged)
}

#[tauri::command]
pub async fn download_update(
    app: AppHandle,
    version: String,
    sha256: String,
    full: Option<bool>,
) -> ApiResp<()> {
    to_resp(
        async {
            let mut state = STAGED
                .try_lock()
                .map_err(|_| AppError::param("已有更新任务正在进行"))?;
            let cfg = source()?;
            let mirror = cfg.mirror_url();
            let manifest = transport::fetch(&cfg.repository, mirror)
                .await?
                .ok_or_else(|| AppError::api("正式版本已下架，请重新检查更新"))?;
            if !manifest.available()? || manifest.version != version || manifest.sha256 != sha256 {
                return Err(AppError::api("更新信息已变化，请重新检查版本"));
            }
            let report = |event| {
                let _ = app.emit("launcher-update-progress", event);
            };
            if !full.unwrap_or(false) {
                if let Some(patch) = delta::find(&manifest, mirror).await {
                    if let Ok(next) = delta::apply(&manifest, mirror, patch, &report).await {
                        *state = Some(next);
                        return Ok(());
                    }
                    report(Progress {
                        stage: "fallback",
                        received: 0,
                        total: manifest.size,
                        speed: 0,
                    });
                }
            }
            let (transfer, fallback) = transport::choose(&manifest, mirror, transport::EXE).await?;
            let next = match (download(&manifest, transfer, report).await, fallback) {
                (Ok(staged), _) => staged,
                (Err(e), Some(other)) if e.code == 502 => {
                    let retry = transport::start(&manifest, transport::EXE, other, false).await?;
                    download(&manifest, retry, report).await?
                }
                (Err(e), _) => return Err(e),
            };
            *state = Some(next);
            Ok(())
        }
        .await,
    )
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> ApiResp<()> {
    let result: AppResult<()> = async {
        if super::server::busy() {
            return Err(AppError::new(409, "请等待服务器操作结束并停服，再安装更新"));
        }
        if super::launch::is_launching() || !super::launch::running_version().is_empty() {
            return Err(AppError::new(
                409,
                "请先退出游戏，然后再次点击安装并重启。更新包已保留。",
            ));
        }
        let mut state = STAGED
            .try_lock()
            .map_err(|_| AppError::param("更新任务正在进行"))?;
        let staged = state
            .as_ref()
            .ok_or_else(|| AppError::param("请先下载并校验更新"))?;
        if repository()? != staged.manifest.repository || !staged.manifest.available()? {
            return Err(AppError::param("更新源已改变，请重新检查版本"));
        }
        install::start(&staged.path, &staged.manifest.sha256)?;
        // The child owns the file after its READY/GO handshake.
        if let Some(mut staged) = state.take() {
            staged.path = PathBuf::new();
        }
        app.exit(0);
        Ok(())
    }
    .await;
    to_resp(result)
}

#[tauri::command]
pub async fn update_build_version(path: String) -> ApiResp<String> {
    if !publisher::has_local_key() {
        return ApiResp::err(403, "本机未配置发布签名");
    }
    let read = tauri::async_runtime::spawn_blocking(move || {
        publisher::read_version(std::path::Path::new(&path))
    })
    .await;
    match read {
        Ok(result) => to_resp(result),
        Err(_) => ApiResp::err(500, "读取启动器版本失败"),
    }
}

#[tauri::command]
pub async fn publish_update(
    repository: String,
    token: String,
    path: String,
    version: String,
    notes: String,
) -> ApiResp<String> {
    if !publisher::has_local_key() {
        return ApiResp::err(403, "本机未配置发布签名");
    }
    to_resp(
        publisher::publish(
            repository,
            token,
            std::path::Path::new(&path),
            version,
            notes,
        )
        .await,
    )
}

#[cfg(test)]
mod tests;
