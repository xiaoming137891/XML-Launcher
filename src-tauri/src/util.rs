//! 通用工具：路径、HTTP、SHA1、并发下载、ZIP、日志、设置读写
use crate::error::{AppError, AppResult};
use crate::models::{Account, Progress, Settings};
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::sync::Semaphore;

pub const LAUNCHER_DIR: &str = "PCLLauncherData";
const USER_AGENT: &str = concat!("XML-Launcher/", env!("CARGO_PKG_VERSION"), " (Tauri; Windows)");
pub const BMCLAPI: &str = "https://bmclapi2.bangbang93.com";
pub const MCIM: &str = "https://mod.mcimirror.top/modrinth";

// ---------------- 路径 ----------------

/// 启动器根目录。
///
/// 开发模式下可执行文件位于 `<项目>/src-tauri/target/debug`，此时向上找到项目根，
/// 保证 `.minecraft` 与 `PCLLauncherData` 始终和启动器放在一起；
/// 发布后则为 exe 所在目录。也支持 PCC_LAUNCHER_HOME 覆盖。
pub fn launcher_base_dir() -> PathBuf {
    if let Ok(v) = std::env::var("PCC_LAUNCHER_HOME") {
        let p = PathBuf::from(v.trim());
        if !v.trim().is_empty() {
            return p;
        }
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let dir = exe
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    if cfg!(debug_assertions) {
        // target/debug -> target -> 项目根
        if dir
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("debug") || s.eq_ignore_ascii_case("release"))
            .unwrap_or(false)
        {
            if let Some(target) = dir.parent() {
                if target
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.eq_ignore_ascii_case("target"))
                    .unwrap_or(false)
                {
                    if let Some(root) = target.parent() {
                        // Tauri 开发目录通常是 <项目>/src-tauri/target/debug，
                        // 因此要再向上一层找 package.json。
                        if root.join("package.json").exists() {
                            return root.to_path_buf();
                        }
                        if let Some(project) = root.parent() {
                            if project.join("package.json").exists() {
                                return project.to_path_buf();
                            }
                        }
                    }
                }
            }
        }
    }
    dir
}

/// 可执行文件所在目录（保留给旧逻辑使用）
pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|x| x.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 启动器独立数据目录 PCLLauncherData/
pub fn launcher_dir() -> PathBuf {
    let p = launcher_base_dir().join(LAUNCHER_DIR);
    let _ = fs::create_dir_all(&p);
    p
}

pub fn ensure_dir(p: &Path) -> AppResult<()> {
    fs::create_dir_all(p)?;
    Ok(())
}

/// 用 path 接口拼接，避免手写斜杠，兼容中文与空格
pub fn path_of(base: &Path, parts: &[&str]) -> PathBuf {
    let mut p = base.to_path_buf();
    for part in parts {
        p.push(part);
    }
    p
}

pub fn settings_path() -> PathBuf {
    launcher_dir().join("settings.json")
}

pub fn accounts_path() -> PathBuf {
    launcher_dir().join("accounts.json")
}

pub fn log_dir() -> PathBuf {
    launcher_dir().join("logs")
}

pub fn load_settings() -> Settings {
    let p = settings_path();
    if let Ok(text) = fs::read_to_string(&p) {
        if let Ok(s) = serde_json::from_str::<Settings>(&text) {
            return s;
        }
    }
    Settings::default()
}

pub fn save_settings(s: &Settings) -> AppResult<()> {
    write_json(&settings_path(), s)
}

// Each pack prepares its parent and loader outside the user's live versions tree.
// The override belongs only to this async task, never to reads from the UI.
tokio::task_local! {
    pub(crate) static STAGED_GAME: PathBuf;
}

/// 游戏根目录 .minecraft
pub fn game_dir() -> PathBuf {
    if let Ok(dir) = STAGED_GAME.try_with(Clone::clone) {
        return dir;
    }
    configured_game_dir()
}

pub(crate) fn configured_game_dir() -> PathBuf {
    let s = load_settings();
    let dir = if s.game_dir.trim().is_empty() {
        launcher_base_dir().join(".minecraft")
    } else {
        PathBuf::from(s.game_dir.trim())
    };
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn version_dir(version: &str) -> PathBuf {
    game_dir().join("versions").join(version)
}

/// 资源模式：auto | official | mirror
pub fn source_mode() -> String {
    let m = load_settings().download_source;
    if m.is_empty() {
        "auto".to_string()
    } else {
        m
    }
}

/// 查找 aria2c.exe：优先使用设置里的路径，其次启动器目录下的 aria2c.exe / aria2\aria2c.exe。
/// 该函数不受“启用 aria2”开关影响，便于设置页展示检测结果。
pub fn aria2_detect_path() -> Option<PathBuf> {
    let configured = load_settings().aria2_path;
    let configured = configured.trim();
    if !configured.is_empty() {
        let p = PathBuf::from(configured);
        let p = if p.is_dir() { p.join("aria2c.exe") } else { p };
        if p.is_file() {
            return Some(p);
        }
    }
    let base = launcher_base_dir();
    for p in [
        base.join("aria2c.exe"),
        base.join("aria2").join("aria2c.exe"),
    ] {
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// 实际下载时使用的 aria2 路径；总开关关闭时返回 None。
pub fn aria2_path() -> Option<PathBuf> {
    if !load_settings().aria2_enabled {
        return None;
    }
    aria2_detect_path()
}

/// 大文件才交给 aria2，避免为几千个小资源反复启动进程。
fn should_use_aria2(t: &DlTask) -> bool {
    t.prefer_aria2 || t.size >= 512 * 1024
}

static ARIA2_SEM: OnceLock<Semaphore> = OnceLock::new();

fn aria2_sem() -> &'static Semaphore {
    ARIA2_SEM.get_or_init(|| Semaphore::new(4))
}

// ---------------- JSON / 文件 ----------------

pub fn read_json(p: &Path) -> Option<Value> {
    let text = fs::read_to_string(p).ok()?;
    serde_json::from_str::<Value>(&text).ok()
}

pub fn write_json<T: Serialize>(p: &Path, v: &T) -> AppResult<()> {
    if let Some(parent) = p.parent() {
        ensure_dir(parent)?;
    }
    let text = serde_json::to_string_pretty(v)?;
    fs::write(p, text)?;
    Ok(())
}

pub fn file_size(p: &Path) -> u64 {
    fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

pub fn sanitize(name: &str) -> String {
    name.chars()
        .filter(|c| !"\\/:*?\"<>|".contains(*c))
        .collect::<String>()
        .trim()
        .to_string()
}

/// 将压缩包内的相对路径安全地拼到目标目录，拒绝 `..`、绝对路径等越界路径。
pub fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    let clean = rel.replace('\\', "/");
    let mut out = base.to_path_buf();
    for part in clean.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            return None;
        }
        out.push(part);
    }
    if out == base {
        None
    } else {
        Some(out)
    }
}

pub fn copy_dir_all(src: &Path, dst: &Path) -> AppResult<()> {
    ensure_dir(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), &to)?;
        }
    }
    Ok(())
}

// ---------------- 时间 ----------------

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn now_pair() -> (String, String) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (y, m, d) = civil_from_days(days);
    let date = format!("{:04}-{:02}-{:02}", y, m, d);
    let time = format!("{:02}:{:02}:{:02}", rem / 3600, (rem % 3600) / 60, rem % 60);
    (date, time)
}

pub fn now_string() -> String {
    let (d, t) = now_pair();
    format!("{} {}", d, t)
}

// ---------------- 日志 ----------------

pub fn append_log_raw(file_name: &str, level: &str, msg: &str) {
    let dir = log_dir();
    let _ = fs::create_dir_all(&dir);
    let p = dir.join(file_name);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "[{}] [{}] {}", now_string(), level, msg);
    }
}

pub fn append_log(level: &str, msg: &str) {
    let (date, _) = now_pair();
    append_log_raw(&format!("launcher-{}.log", date), level, msg);
}

/// 网络请求日志：URL、状态码、耗时全部落盘，便于排查镜像切换问题。
pub fn append_network(method: &str, url: &str, status: Option<u16>, elapsed: Duration, msg: &str) {
    let (date, _) = now_pair();
    let status = status
        .map(|s| s.to_string())
        .unwrap_or_else(|| "--".to_string());
    append_log_raw(
        &format!("network-{}.log", date),
        "NET",
        &format!(
            "{} {} -> {} ({} ms) {}",
            method,
            url,
            status,
            elapsed.as_millis(),
            msg
        ),
    );
}

pub fn tail_lines(p: &Path, max: usize) -> Vec<String> {
    let text = match fs::read_to_string(p) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max);
    lines[start..].iter().map(|s| s.to_string()).collect()
}

// ---------------- SHA1 ----------------

pub fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

pub fn sha1_bytes(data: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(data);
    hex(&h.finalize())
}

pub fn sha1_file(p: &Path) -> Option<String> {
    let mut f = File::open(p).ok()?;
    let mut h = Sha1::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(hex(&h.finalize()))
}

// ---------------- HTTP ----------------

pub fn http(timeout_secs: u64) -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(timeout_secs))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| AppError::inner(format!("初始化网络客户端失败: {}", e)))
}

/// 官方地址转 BMCLAPI / MCIM 镜像。
///
/// 注意：BMCLAPI 的版本 JSON 使用 `/version/<id>/json`，而不是
/// piston-meta 的 packages 路径；这里单独识别，否则镜像会 404。
pub fn mirror_url(url: &str) -> String {
    if url.contains("resources.download.minecraft.net") {
        return url.replace(
            "https://resources.download.minecraft.net",
            &format!("{}/assets", BMCLAPI),
        );
    }
    if url.contains("launchermeta.mojang.com") {
        return url.replace("https://launchermeta.mojang.com", BMCLAPI);
    }
    if url.contains("piston-meta.mojang.com") {
        if url.contains("/mc/game/version_manifest") {
            return url.replace("https://piston-meta.mojang.com", BMCLAPI);
        }
        if url.ends_with(".json") {
            if let Some(name) = url.rsplit('/').next() {
                let id = name.trim_end_matches(".json");
                if !id.is_empty() {
                    return format!("{}/version/{}/json", BMCLAPI, id);
                }
            }
        }
        return url.replace("https://piston-meta.mojang.com", BMCLAPI);
    }
    if url.contains("piston-data.mojang.com") {
        return url.replace("https://piston-data.mojang.com", BMCLAPI);
    }
    if url.contains("libraries.minecraft.net") {
        return url.replace("https://libraries.minecraft.net", &format!("{}/maven", BMCLAPI));
    }
    if url.contains("maven.minecraftforge.net") {
        return url.replace(
            "https://maven.minecraftforge.net",
            &format!("{}/maven", BMCLAPI),
        );
    }
    if url.contains("maven.neoforged.net") {
        return url.replace(
            "https://maven.neoforged.net/releases",
            &format!("{}/maven", BMCLAPI),
        )
        .replace("https://maven.neoforged.net", &format!("{}/maven", BMCLAPI));
    }
    if url.contains("maven.fabricmc.net") {
        return url.replace("https://maven.fabricmc.net", &format!("{}/maven", BMCLAPI));
    }
    if url.contains("meta.fabricmc.net") {
        return url.replace("https://meta.fabricmc.net", &format!("{}/fabric-meta", BMCLAPI));
    }
    if url.contains("meta.quiltmc.org") {
        return url.replace("https://meta.quiltmc.org", &format!("{}/quilt-meta", BMCLAPI));
    }
    if url.contains("api.modrinth.com") {
        return url.replace("https://api.modrinth.com", MCIM);
    }
    if url.contains("cdn.modrinth.com") {
        return url.replace("https://cdn.modrinth.com", "https://mod.mcimirror.top");
    }
    if url.contains("edge.forgecdn.net") {
        return url.replace("https://edge.forgecdn.net", "https://mod.mcimirror.top");
    }
    url.to_string()
}

pub async fn get_json(client: &reqwest::Client, url: &str) -> AppResult<Value> {
    get_json_retry(client, url, 0).await
}

/// 只对只读请求的瞬时失败重试。尊重上游限流，过长的等待交给用户决定。
pub async fn get_json_retry(client: &reqwest::Client, url: &str, retries: u8) -> AppResult<Value> {
    let mut remaining = retries.min(2);
    let mut delay = Duration::from_millis(600);
    loop {
        let started = Instant::now();
        let log = |status, msg: &str| append_network("GET", url, status, started.elapsed(), msg);
        let mut wait = delay;
        let failure = match client.get(url).send().await {
            Err(e) => {
                log(None, &format!("请求失败: {e}"));
                if !e.is_timeout() && !e.is_connect() && !e.is_request() { return Err(e.into()); }
                AppError::from(e)
            }
            Ok(resp) => {
                let status = resp.status();
                let code = status.as_u16();
                if !status.is_success() {
                    log(Some(code), "HTTP 错误");
                    let err = AppError::api(format!("HTTP {code} @ {url}"));
                    if !matches!(code, 408 | 429 | 500..=599) { return Err(err); }
                    if let Some(retry) = resp.headers().get(reqwest::header::RETRY_AFTER) {
                        match retry.to_str().ok().and_then(|s| s.parse::<u64>().ok()) {
                            Some(seconds @ 0..=10) => wait = wait.max(Duration::from_secs(seconds)),
                            _ => return Err(err),
                        }
                    }
                    err
                } else {
                    match resp.bytes().await {
                        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                            Ok(v) => { log(Some(code), "OK"); return Ok(v); }
                            Err(e) => {
                                let msg = format!("JSON 解析失败（{} 字节）: {e}", bytes.len());
                                log(Some(code), &msg);
                                if !e.is_eof() { return Err(AppError::api(msg)); }
                                AppError::api(msg)
                            }
                        },
                        Err(e) => {
                            let reason = if e.is_timeout() { "响应读取超时" } else { "响应读取失败" };
                            let msg = format!("{reason}: {e}");
                            log(Some(code), &msg);
                            AppError::api(msg)
                        }
                    }
                }
            }
        };
        if remaining == 0 { return Err(failure); }
        remaining -= 1;
        tokio::time::sleep(wait).await;
        delay *= 3;
    }
}

pub async fn get_text(client: &reqwest::Client, url: &str) -> AppResult<String> {
    let started = Instant::now();
    let resp = match client.get(url).send().await {
        Ok(r) => r,
        Err(e) => {
            append_network("GET", url, None, started.elapsed(), &format!("失败: {}", e));
            return Err(e.into());
        }
    };
    let status = resp.status();
    if !status.is_success() {
        append_network("GET", url, Some(status.as_u16()), started.elapsed(), "HTTP 错误");
        return Err(AppError::api(format!("HTTP {} @ {}", status.as_u16(), url)));
    }
    let text = resp.text().await?;
    append_network("GET", url, Some(status.as_u16()), started.elapsed(), "OK");
    Ok(text)
}

/// 官方 4s 超时，失败自动切镜像
pub async fn get_json_auto(url: &str) -> AppResult<Value> {
    let mode = source_mode();
    if mode == "mirror" {
        let c = http(20)?;
        return get_json(&c, &mirror_url(url)).await;
    }
    if mode == "official" {
        let c = http(20)?;
        return get_json(&c, url).await;
    }
    let fast = http(4)?;
    match get_json(&fast, url).await {
        Ok(v) => Ok(v),
        Err(e) => {
            let m = mirror_url(url);
            if m == url {
                return Err(e);
            }
            let slow = http(20)?;
            get_json(&slow, &m)
                .await
                .map_err(|e2| AppError::api(format!("{} | 镜像同样失败: {}", e.msg, e2.msg)))
        }
    }
}

pub async fn get_text_auto(url: &str) -> AppResult<String> {
    let mode = source_mode();
    if mode == "mirror" {
        let c = http(20)?;
        match get_text(&c, &mirror_url(url)).await {
            Ok(v) => return Ok(v),
            Err(e) => {
                return get_text(&c, url)
                    .await
                    .map_err(|e2| AppError::api(format!("{} | 官方同样失败: {}", e.msg, e2.msg)));
            }
        }
    }
    if mode == "official" {
        let c = http(20)?;
        return get_text(&c, url).await;
    }
    let fast = http(4)?;
    match get_text(&fast, url).await {
        Ok(v) => Ok(v),
        Err(e) => {
            let m = mirror_url(url);
            if m == url {
                return Err(e);
            }
            let slow = http(20)?;
            get_text(&slow, &m)
                .await
                .map_err(|e2| AppError::api(format!("{} | 镜像同样失败: {}", e.msg, e2.msg)))
        }
    }
}

// ---------------- 下载 ----------------

#[derive(Debug, Clone)]
pub struct DlTask {
    pub url: String,
    pub dest: PathBuf,
    pub sha1: Option<String>,
    pub name: String,
    /// 文件大小（0 表示未知），用于判断是否值得交给 aria2 多线程下载
    pub size: u64,
    /// 即使大小未知也优先尝试 aria2（安装器、整合包等大文件）
    pub prefer_aria2: bool,
    /// 额外备用地址（例如 BMCL 的 /version/<id>/client）
    pub alt: Vec<String>,
}

impl DlTask {
    pub fn new(url: impl Into<String>, dest: PathBuf, sha1: Option<String>, name: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            dest,
            sha1,
            name: name.into(),
            size: 0,
            prefer_aria2: false,
            alt: Vec::new(),
        }
    }

    pub fn with_alt(mut self, url: impl Into<String>) -> Self {
        let u = url.into();
        if !u.is_empty() {
            self.alt.push(u);
        }
        self
    }

    pub fn with_size(mut self, size: u64) -> Self {
        self.size = size;
        self
    }

    pub fn with_aria2(mut self) -> Self {
        self.prefer_aria2 = true;
        self
    }
}

/// 文件存在且 SHA1 匹配（sha1 为空时只要求非空文件）。
pub fn file_matches(path: &Path, expected: Option<&str>) -> bool {
    if !path.exists() {
        return false;
    }
    match expected {
        Some(h) if !h.is_empty() => sha1_file(path)
            .map(|v| v.eq_ignore_ascii_case(h))
            .unwrap_or(false),
        _ => file_size(path) > 0,
    }
}

fn part_path(dest: &Path) -> PathBuf {
    let name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    dest.with_file_name(format!("{}.part", name))
}

async fn download_once(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected: Option<&str>,
) -> AppResult<bool> {
    if let Some(parent) = dest.parent() {
        ensure_dir(parent)?;
    }
    let part = part_path(dest);
    let start = file_size(&part);

    let mut req = client.get(url);
    if start > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={}-", start));
    }
    let started = Instant::now();
    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            append_network("GET", url, None, started.elapsed(), &format!("文件下载失败: {}", e));
            return Err(e.into());
        }
    };
    let status = resp.status();
    let partial = status == reqwest::StatusCode::PARTIAL_CONTENT;
    if !status.is_success() && !partial {
        append_network("GET", url, Some(status.as_u16()), started.elapsed(), "文件 HTTP 错误");
        return Err(AppError::api(format!("HTTP {} @ {}", status.as_u16(), url)));
    }

    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(partial)
        .truncate(!partial)
        .open(&part)?;

    let mut stream = resp.bytes_stream();
    let mut written: u64 = if partial { start } else { 0 };
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| AppError::api(format!("下载中断: {}", e)))?;
        written += bytes.len() as u64;
        crate::commands::transfers::received(bytes.len()).await;
        file.write_all(&bytes)?;
    }
    file.flush()?;
    drop(file);

    if let Some(h) = expected {
        let actual = sha1_file(&part).unwrap_or_default();
        if !actual.eq_ignore_ascii_case(h) {
            let _ = fs::remove_file(&part);
            append_network(
                "GET",
                url,
                Some(status.as_u16()),
                started.elapsed(),
                "SHA1 校验失败",
            );
            return Err(AppError::new(502, format!("SHA1 校验失败 {} != {}", actual, h)));
        }
    }

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part, dest)?;
    append_network(
        "GET",
        url,
        Some(status.as_u16()),
        started.elapsed(),
        &format!("OK {} bytes", written),
    );
    Ok(true)
}

async fn download_to_tries(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected: Option<&str>,
    tries: u32,
) -> AppResult<bool> {
    if dest.exists() {
        match expected {
            Some(h) => {
                if sha1_file(dest).map(|v| v.eq_ignore_ascii_case(h)).unwrap_or(false) {
                    return Ok(false);
                }
            }
            None => {
                if file_size(dest) > 0 {
                    return Ok(false);
                }
            }
        }
    }
    let mut last = String::from("未知错误");
    for attempt in 0..tries.max(1) {
        match download_once(client, url, dest, expected).await {
            Ok(v) => return Ok(v),
            Err(e) => {
                last = e.msg;
                if attempt + 1 < tries {
                    tokio::time::sleep(Duration::from_millis(400 * (attempt as u64 + 1))).await;
                }
            }
        }
    }
    Err(AppError::new(502, format!("下载失败 [{}]: {}", url, last)))
}

/// 单文件下载：hash 一致跳过、断点续传、失败重试 3 次
pub async fn download_to(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    expected: Option<&str>,
) -> AppResult<bool> {
    download_to_tries(client, url, dest, expected, 3).await
}

/// 这些资源在国内直连官方源经常需要等待超时，auto 模式优先走镜像。
fn prefer_mirror(url: &str) -> bool {
    [
        "resources.download.minecraft.net",
        "piston-data.mojang.com",
        "piston-meta.mojang.com",
        "launchermeta.mojang.com",
        "libraries.minecraft.net",
        "maven.minecraftforge.net",
        "maven.neoforged.net",
        "maven.fabricmc.net",
        "meta.fabricmc.net",
        "meta.quiltmc.org",
    ]
    .iter()
    .any(|host| url.contains(host))
}

/// 根据下载源设置生成候选地址列表（官方 / BMCLAPI / 备用地址）。
fn candidate_urls(t: &DlTask) -> Vec<String> {
    let mode = source_mode();
    let mirror = mirror_url(&t.url);
    let mut urls: Vec<String> = Vec::new();
    let push = |list: &mut Vec<String>, u: &str| {
        if !u.trim().is_empty() && !list.iter().any(|x| x == u) {
            list.push(u.to_string());
        }
    };
    if mode == "mirror" {
        push(&mut urls, &mirror);
        push(&mut urls, &t.url);
    } else if mode == "official" {
        push(&mut urls, &t.url);
    } else if prefer_mirror(&t.url) && mirror != t.url {
        // auto：MC 资源/依赖优先 BMCLAPI，避免每个文件都先等官方源超时
        push(&mut urls, &mirror);
        push(&mut urls, &t.url);
    } else {
        push(&mut urls, &t.url);
        push(&mut urls, &mirror);
    }
    for a in &t.alt {
        push(&mut urls, a);
        if mode != "official" {
            push(&mut urls, &mirror_url(a));
        }
    }
    urls
}

/// 调用 aria2c 多线程下载一个大文件。
/// 失败时由调用方清理残留文件并回退到内置下载器。
async fn aria2_download(exe: &Path, urls: &[String], t: &DlTask) -> AppResult<()> {
    if urls.is_empty() {
        return Err(AppError::api(format!("下载任务缺少地址: {}", t.name)));
    }
    let exe = exe.to_path_buf();
    let dest = t.dest.clone();
    let sha1 = t.sha1.clone();
    let name = t.name.clone();
    let urls = urls.to_vec();
    let _permit = aria2_sem()
        .acquire()
        .await
        .map_err(|e| AppError::inner(format!("aria2 并发控制失败: {}", e)))?;

    tokio::task::spawn_blocking(move || {
        let parent = dest
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let _ = fs::create_dir_all(&parent);
        let out_name = dest
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("download.bin")
            .to_string();

        let mut cmd = std::process::Command::new(&exe);
        cmd.arg(format!("--dir={}", parent.display()));
        cmd.arg(format!("--out={}", out_name));
        cmd.args([
            "--split=16",
            "--max-connection-per-server=16",
            "--min-split-size=1M",
            "--continue=true",
            "--allow-overwrite=true",
            "--auto-file-renaming=false",
            "--file-allocation=none",
            "--max-tries=3",
            "--retry-wait=2",
            "--timeout=20",
            "--connect-timeout=6",
            "--console-log-level=warn",
            "--summary-interval=0",
            "--show-console-readout=false",
            "--download-result=hide",
        ]);
        cmd.arg(format!("--user-agent={USER_AGENT}"));
        let checksum = sha1.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if let Some(h) = checksum {
            // 启用证书校验和内容校验，握手失败时回退内置下载器。
            cmd.arg("--check-integrity=true");
            cmd.arg(format!("--checksum=sha-1={}", h));
        }
        for u in &urls {
            cmd.arg(u);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // CREATE_NO_WINDOW：避免每次下载弹出黑色控制台窗口
            cmd.creation_flags(0x08000000);
        }

        let output = cmd
            .output()
            .map_err(|e| AppError::inner(format!("启动 aria2 失败: {}", e)))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let detail: String = format!("{} {}", stderr, stdout).chars().take(300).collect();
            return Err(AppError::inner(format!(
                "aria2 下载失败: {}",
                detail.trim()
            )));
        }
        if let Some(h) = checksum {
            if !file_matches(&dest, Some(h)) {
                let _ = fs::remove_file(&dest);
                return Err(AppError::inner(format!("aria2 校验失败: {}", name)));
            }
        }
        Ok::<(), AppError>(())
    })
    .await
    .map_err(|e| AppError::inner(format!("aria2 线程异常: {}", e)))??;
    append_log("INFO", &format!("aria2 加速下载完成: {}", t.name));
    Ok(())
}

async fn download_task(client: &reqwest::Client, t: &DlTask, aria2: Option<&Path>) -> AppResult<()> {
    // 已存在且校验通过的大文件直接跳过，避免重复启动 aria2
    if file_matches(&t.dest, t.sha1.as_deref()) {
        return Ok(());
    }
    let urls = candidate_urls(t);
    if urls.is_empty() {
        return Err(AppError::api(format!("下载任务缺少地址: {}", t.name)));
    }

    // 大文件优先用 aria2 多线程；未找到 aria2 或失败时自动回退内置下载器
    if let Some(exe) = aria2 {
        match aria2_download(exe, &urls, t).await {
            Ok(_) => return Ok(()),
            Err(e) => {
                append_log(
                    "WARN",
                    &format!("aria2 下载失败，回退内置下载器: {} ({})", t.name, e.msg),
                );
                let _ = fs::remove_file(&t.dest);
                let _ = fs::remove_file(PathBuf::from(format!("{}.aria2", t.dest.display())));
            }
        }
    }

    let mut last: Option<AppError> = None;
    let url_count = urls.len();
    for (i, u) in urls.iter().enumerate() {
        // 备用源只试一次以快速切镜像；最后一个可用源完整重试 3 次
        let tries = if i + 1 == url_count { 3 } else { 1 };
        match download_to_tries(client, u, &t.dest, t.sha1.as_deref(), tries).await {
            Ok(_) => return Ok(()),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| AppError::api(format!("没有可用下载地址: {}", t.url))))
}

/// 批量下载，默认 16 并发，推送 download-progress 事件
pub async fn download_many(app: Option<AppHandle>, stage: &str, tasks: Vec<DlTask>) -> AppResult<()> {
    download_many_with(app, stage, tasks, 16).await
}

/// 可指定并发数的批量下载。
/// 游戏资源（assets）文件多且体积小，使用更高并发可以显著缩短等待时间。
pub async fn download_many_with(
    app: Option<AppHandle>,
    stage: &str,
    tasks: Vec<DlTask>,
    concurrency: usize,
) -> AppResult<()> {
    download_many_inner(app, stage, tasks, concurrency, true).await
}

/// 与 download_many 相同，但失败时不向 UI 发送 download-state error。
/// 用于整合包“校验失败后自动重试”的内部下载，避免第一次失败就弹错。
pub async fn download_many_quiet(
    app: Option<AppHandle>,
    stage: &str,
    tasks: Vec<DlTask>,
    concurrency: usize,
) -> AppResult<()> {
    download_many_inner(app, stage, tasks, concurrency, false).await
}

async fn download_many_inner(
    app: Option<AppHandle>,
    stage: &str,
    tasks: Vec<DlTask>,
    concurrency: usize,
    emit_error: bool,
) -> AppResult<()> {
    let total = tasks.len();
    if total == 0 {
        return Ok(());
    }
    let settings = load_settings();
    let concurrency = crate::commands::transfers::concurrency(concurrency, settings.download_concurrency);
    let limit_kib = settings.download_limit_kib;
    // A shared speed budget cannot be enforced across independent aria2 processes.
    // Capture the engine once so the cancellation policy always matches the actual download.
    let aria2 = if limit_kib == 0 && tasks.iter().any(should_use_aria2) {
        aria2_path()
    } else {
        None
    };
    // A user-selected slow transfer may exceed 15 minutes. Keep connection and
    // read timeouts for stalled networks without counting our own throttling.
    let mut builder = reqwest::Client::builder();
    if limit_kib == 0 {
        builder = builder.timeout(Duration::from_secs(900));
    }
    let client = Arc::new(
        builder
            .connect_timeout(Duration::from_secs(4))
            .read_timeout(Duration::from_secs(4))
            .pool_max_idle_per_host(64)
            .tcp_nodelay(true)
            .user_agent(USER_AGENT)
            .build()
            .map_err(|e| AppError::inner(format!("初始化下载客户端失败: {}", e)))?,
    );
    let done = Arc::new(AtomicUsize::new(0));
    let stage_name = stage.to_string();

    let batch = crate::commands::transfers::Batch::start(limit_kib);
    let has_external = aria2.is_some();
    let handle = &batch;
    let work = futures_util::stream::iter(tasks.into_iter().map(|t| {
        let client = client.clone();
        let done = done.clone();
        let app = app.clone();
        let stage_name = stage_name.clone();
        let engine = aria2.as_deref().filter(|_| should_use_aria2(&t));
        async move {
            let r = handle.run(engine.is_some(), download_task(&client, &t, engine)).await;
            if r.is_err() { return r; }
            let d = done.fetch_add(1, Ordering::SeqCst) + 1;
            // Limit UI work when thousands of small cached files finish together.
            if d != 1 && d != total && !d.is_multiple_of((total / 240).max(1)) { return r; }
            crate::commands::launch::track_files(d);
            if let Some(h) = app {
                let _ = h.emit(
                    "download-progress",
                    Progress {
                        stage: stage_name,
                        done: d,
                        total,
                        name: t.name.clone(),
                    },
                );
            }
            r
        }
    }))
    .buffer_unordered(concurrency)
    .collect::<Vec<AppResult<()>>>();
    let results = batch.report(app.as_ref(),stage,total,has_external,work).await;

    let mut first_error: Option<AppError> = None;
    for r in results {
        if let Err(e) = r {
            if first_error.is_none() {
                first_error = Some(e);
            }
        }
    }
    if let Some(e) = first_error {
        if emit_error && !crate::commands::launch::is_cancelled() {
            if let Some(h) = app {
                let _ = h.emit(
                    "download-state",
                    serde_json::json!({ "stage": "error", "msg": e.msg.clone() }),
                );
            }
        }
        return Err(e);
    }
    Ok(())
}

/// 完整读取 zip 所有条目，检测下载是否截断或 deflate 数据损坏。
pub fn zip_ok(path: &Path) -> bool {
    if file_size(path) == 0 {
        return false;
    }
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return false;
    };
    for i in 0..archive.len() {
        let Ok(mut entry) = archive.by_index(i) else {
            return false;
        };
        let mut sink = std::io::sink();
        if std::io::copy(&mut entry, &mut sink).is_err() {
            return false;
        }
    }
    true
}

/// 下载整合包 zip：先校验已有缓存，损坏时自动删除并重试一次。
/// 第一次失败不向 UI 发送错误，只有最终失败才返回错误。
pub async fn download_verified_zip(
    app: Option<AppHandle>,
    stage: &str,
    url: &str,
    dest: &Path,
    sha1: Option<&str>,
    name: &str,
    size: u64,
) -> AppResult<()> {
    let mut sidecar = dest.as_os_str().to_os_string();
    sidecar.push(".aria2");
    let sidecar = PathBuf::from(sidecar);

    if dest.exists() {
        let hash_ok = sha1
            .map(|h| file_matches(dest, Some(h)))
            .unwrap_or(true);
        if hash_ok && zip_ok(dest) {
            return Ok(());
        }
        let _ = fs::remove_file(dest);
        let _ = fs::remove_file(&sidecar);
        append_log(
            "WARN",
            &format!("删除损坏或过期的整合包缓存: {}", dest.to_string_lossy()),
        );
    }
    // 没有目标文件时，残留的 aria2 控制文件没有续传意义，反而可能污染下一次下载。
    let _ = fs::remove_file(&sidecar);

    let mut last = String::from("未知错误");
    for attempt in 0..2 {
        let task = DlTask::new(
            url,
            dest.to_path_buf(),
            sha1.map(|s| s.to_string()),
            name,
        )
        .with_size(size)
        .with_aria2();
        match download_many_quiet(app.clone(), stage, vec![task], 16).await {
            Ok(_) => {
                if zip_ok(dest) {
                    return Ok(());
                }
                last = "下载完成但压缩包 deflate 数据不完整".to_string();
            }
            Err(e) if e.code == 499 => return Err(e),
            Err(e) => last = e.msg,
        }
        let _ = fs::remove_file(dest);
        let _ = fs::remove_file(&sidecar);
        if attempt == 0 {
            append_log(
                "WARN",
                &format!("整合包下载校验失败，正在重试: {} ({})", name, last),
            );
        }
    }
    Err(AppError::new(
        502,
        format!(
            "整合包下载失败或文件损坏：{}。请检查网络、切换下载源后重试",
            last
        ),
    ))
}

// ---------------- ZIP ----------------

/// 解压 zip，skip 为需要跳过的路径前缀
pub fn extract_zip(zip_path: &Path, dest: &Path, skip: &[&str]) -> AppResult<()> {
    let file = File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let name = entry.name().to_string();
        if skip.iter().any(|s| name.starts_with(s)) {
            continue;
        }
        let rel = match entry.enclosed_name() {
            Some(p) => p.to_path_buf(),
            None => continue,
        };
        let out = dest.join(rel);
        if entry.is_dir() {
            ensure_dir(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            ensure_dir(parent)?;
        }
        let mut f = File::create(&out)?;
        std::io::copy(&mut entry, &mut f)?;
    }
    Ok(())
}

// ---------------- 账号 ----------------

/// 读取账号文件原始结构 { accounts: [...], selected: "id" }
pub fn load_accounts() -> (Vec<Account>, String) {
    let p = accounts_path();
    if let Ok(text) = fs::read_to_string(&p) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            let selected = v
                .get("selected")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            let list = v
                .get("accounts")
                .and_then(|a| a.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| serde_json::from_value::<Account>(x.clone()).ok())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            return (list, selected);
        }
    }
    (Vec::new(), String::new())
}

pub fn current_account() -> Option<Account> {
    let (list, selected) = load_accounts();
    if let Some(a) = list.iter().find(|a| a.id == selected) {
        return Some(a.clone());
    }
    list.first().cloned()
}

/// 离线 UUID：MD5("OfflinePlayer:<name>") 并置版本位，与 Java 版一致
pub fn offline_uuid(name: &str) -> String {
    let mut ctx = md5::Context::new();
    ctx.consume(format!("OfflinePlayer:{}", name).as_bytes());
    let digest = ctx.compute();
    let mut x = digest.0;
    x[6] = (x[6] & 0x0f) | 0x30;
    x[8] = (x[8] & 0x3f) | 0x80;
    format!(
        "{}-{}-{}-{}-{}",
        hex(&x[0..4]),
        hex(&x[4..6]),
        hex(&x[6..8]),
        hex(&x[8..10]),
        hex(&x[10..16])
    )
}

// ---------------- 自定义超时的 HTTP ----------------

/// 指定超时的自动镜像请求（Modrinth 使用 8s）
pub async fn get_json_auto_with(url: &str, timeout_secs: u64) -> AppResult<Value> {
    let mode = source_mode();
    if mode == "mirror" {
        let c = http(timeout_secs)?;
        match get_json(&c, &mirror_url(url)).await {
            Ok(v) => return Ok(v),
            Err(e) => {
                // 镜像失败自动回退官方
                return get_json(&c, url)
                    .await
                    .map_err(|e2| AppError::api(format!("{} | 官方同样失败: {}", e.msg, e2.msg)));
            }
        }
    }
    if mode == "official" {
        let c = http(timeout_secs)?;
        return get_json(&c, url).await;
    }
    let fast = http(timeout_secs)?;
    match get_json(&fast, url).await {
        Ok(v) => Ok(v),
        Err(e) => {
            let m = mirror_url(url);
            if m == url {
                return Err(e);
            }
            get_json(&fast, &m)
                .await
                .map_err(|e2| AppError::api(format!("{} | 镜像同样失败: {}", e.msg, e2.msg)))
        }
    }
}
