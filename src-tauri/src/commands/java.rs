//! Java 运行时扫描与推荐
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::JavaInfo;
use crate::util::{self, DlTask};
use regex::Regex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::{AppHandle, Emitter};
use walkdir::WalkDir;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn parse_version(text: &str) -> (String, i32, String) {
    // 例：openjdk version "17.0.9" 2023-10-17 / java version "1.8.0_391"
    let re = Regex::new(r#"(?:java|openjdk) version "([^"]+)""#).ok();
    let mut ver = String::new();
    if let Some(r) = &re {
        if let Some(c) = r.captures(text) {
            ver = c.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
        }
    }
    let mut major = 0;
    if !ver.is_empty() {
        let core = ver.split('_').next().unwrap_or("");
        let first = core.split('.').next().unwrap_or("0");
        let n: i32 = first.parse().unwrap_or(0);
        major = if n == 1 {
            core.split('.').nth(1).unwrap_or("0").parse().unwrap_or(0)
        } else {
            n
        };
    }
    let arch = if text.contains("64-Bit") { "x64" } else { "x86" };
    (ver, major, arch.to_string())
}

pub fn detect_java(path: &Path) -> Option<JavaInfo> {
    if !path.exists() {
        return None;
    }
    let mut cmd = Command::new(path);
    cmd.arg("-version");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    // -version 输出在 stderr
    let mut text = String::from_utf8_lossy(&out.stderr).to_string();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&out.stdout).to_string();
    }
    if !text.contains("version") {
        return None;
    }
    let (version, major, arch) = parse_version(&text);
    if major == 0 {
        return None;
    }
    Some(JavaInfo {
        path: path.to_string_lossy().to_string(),
        version,
        major,
        arch,
    })
}

fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(jh) = std::env::var("JAVA_HOME") {
        if !jh.trim().is_empty() {
            dirs.push(PathBuf::from(jh));
        }
    }
    let mut roots = vec![
        PathBuf::from(r"C:\Program Files\Java"),
        PathBuf::from(r"C:\Program Files (x86)\Java"),
        PathBuf::from(r"C:\Program Files\Eclipse Adoptium"),
        PathBuf::from(r"C:\Program Files\Microsoft"),
        PathBuf::from(r"C:\Program Files\Amazon Corretto"),
        PathBuf::from(r"C:\Program Files\Zulu"),
        PathBuf::from(r"C:\Program Files\BellSoft"),
        PathBuf::from(r"C:\Program Files\Semeru"),
    ];
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push(PathBuf::from(&local).join("Programs").join("Microsoft"));
        roots.push(PathBuf::from(&local).join("Programs").join("Eclipse Adoptium"));
        roots.push(PathBuf::from(&local).join("Programs").join("Java"));
        roots.push(PathBuf::from(&local).join(".minecraft").join("runtime"));
        // Microsoft Store 版 Minecraft 启动器的 Java 运行时
        roots.push(
            PathBuf::from(&local)
                .join("Packages")
                .join("Microsoft.4297127D64EC6_8wekyb3d8bbwe")
                .join("LocalCache")
                .join("Local")
                .join("runtime"),
        );
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        // 官方启动器默认的 Java 21/25 运行时
        roots.push(PathBuf::from(appdata).join(".minecraft").join("runtime"));
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        roots.push(PathBuf::from(&home).join(".jdks"));
        roots.push(
            PathBuf::from(&home)
                .join("curseforge")
                .join("minecraft")
                .join("Install")
                .join("runtime"),
        );
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        roots.push(PathBuf::from(pf).join("Microsoft").join("jdk"));
    }
    // 当前自定义游戏目录（例如 PCL 的 .minecraft）也可能有 runtime
    roots.push(util::game_dir().join("runtime"));
    for p in roots {
        if p.exists() {
            if p.join("bin").join("java.exe").exists() {
                dirs.push(p.clone());
            }
            if let Ok(rd) = std::fs::read_dir(&p) {
                for e in rd.flatten() {
                    if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        dirs.push(e.path());
                    }
                }
            }
        }
    }

    // PATH 里的 java.exe（很多用户只装了 JRE 并加入 PATH）
    if let Ok(path) = std::env::var("PATH") {
        for part in path.split(';') {
            let p = PathBuf::from(part);
            if p.join("java.exe").is_file() {
                if let Some(parent) = p.parent() {
                    dirs.push(parent.to_path_buf());
                }
            }
        }
    }

    // 启动器自带运行时
    let bundled = util::launcher_dir().join("java");
    if bundled.exists() {
        dirs.push(bundled);
    }
    dirs.sort();
    dirs.dedup();
    dirs
}

fn scan_list() -> Vec<JavaInfo> {
    let mut found: Vec<JavaInfo> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    for dir in candidate_dirs() {
        for entry in WalkDir::new(&dir).max_depth(5).into_iter().flatten() {
            let p = entry.path();
            if p.is_file() {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if name.eq_ignore_ascii_case("java.exe") {
                    if let Some(info) = detect_java(p) {
                        if !seen.contains(&info.path) {
                            seen.push(info.path.clone());
                            found.push(info);
                        }
                    }
                }
            }
        }
    }
    // 设置里指定的 java
    let s = util::load_settings();
    if !s.java_path.trim().is_empty() {
        let p = PathBuf::from(s.java_path.trim());
        if let Some(info) = detect_java(&p) {
            if !seen.contains(&info.path) {
                found.push(info);
            }
        }
    }
    found.sort_by(|a, b| b.major.cmp(&a.major));
    // 同一 Java 版本可能同时存在于 Mojang runtime、启动器缓存和 Store 包中；
    // 合并重复项，保留路径最短（通常是当前启动器自己的运行时）的一条。
    let mut unique: HashMap<String, JavaInfo> = HashMap::new();
    for info in found {
        let key = format!("{}|{}|{}", info.major, info.version, info.arch);
        match unique.get(&key) {
            Some(old) if old.path.len() <= info.path.len() => {}
            _ => {
                unique.insert(key, info);
            }
        }
    }
    let mut out: Vec<JavaInfo> = unique.into_values().collect();
    out.sort_by(|a, b| b.major.cmp(&a.major).then(a.path.cmp(&b.path)));
    out
}

#[tauri::command]
pub fn scan_java() -> ApiResp<Vec<JavaInfo>> {
    to_resp(Ok(scan_list()))
}

/// 根据版本 JSON 的 javaVersion.majorVersion 推荐 Java；旧版本回退到启发式规则。
pub fn required_major_for(mc_version: &str) -> i32 {
    if let Ok(merged) = crate::commands::version::resolve_version_json(mc_version) {
        if let Some(major) = merged
            .get("javaVersion")
            .and_then(|j| j.get("majorVersion"))
            .and_then(|v| v.as_i64())
        {
            if major > 0 {
                return major as i32;
            }
        }
    }
    recommend_major(mc_version)
}

/// 根据 MC 版本推荐 Java 大版本（未安装时会走启发式规则）
pub fn recommend_major(mc_version: &str) -> i32 {
    let mut parts = mc_version.split('.');
    let a: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let b: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let c: i32 = parts
        .next()
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if a >= 26 { 25 } else if a > 1 {
        // 新版本号（如 26.3）通常继续使用 Java 21+
        21
    } else if a == 1 && (b > 20 || (b == 20 && c >= 5)) {
        21
    } else if a == 1 && b >= 18 {
        17
    } else if a == 1 && b >= 17 {
        16
    } else {
        8
    }
}

#[tauri::command]
pub fn recommend_java(mc_version: String) -> ApiResp<i32> {
    ApiResp::ok(required_major_for(&mc_version))
}

/// 选定可用 Java：优先完全匹配版本 JSON 要求的 Java 大版本。
pub fn pick_java(mc_version: &str) -> AppResult<JavaInfo> {
    let list = scan_list();
    if list.is_empty() {
        return Err(AppError::inner(
            "未检测到 Java，请在设置中手动指定或等待自动下载",
        ));
    }
    let want = required_major_for(mc_version);
    if let Some(exact) = list.iter().find(|j| j.major == want) {
        return Ok(exact.clone());
    }
    Err(AppError::inner(format!(
        "没有找到适用于该版本的 Java {}，请先在设置中自动下载",
        want
    )))
}

fn java_component_for(mc_version: &str, major: i32) -> String {
    if let Ok(merged) = crate::commands::version::resolve_version_json(mc_version) {
        if let Some(component) = merged
            .get("javaVersion")
            .and_then(|j| j.get("component"))
            .and_then(|v| v.as_str())
        {
            if !component.is_empty() {
                return component.to_string();
            }
        }
    }
    match major {
        8 => "jre-legacy",
        16 => "java-runtime-alpha",
        17 => "java-runtime-beta",
        21 => "java-runtime-delta",
        25 => "java-runtime-epsilon",
        _ => "java-runtime-gamma",
    }
    .to_string()
}

/// PCL 思路：优先使用 Mojang 官方 Java Runtime 清单，并自动走 BMCLAPI 镜像。
pub async fn ensure_java_for_version(
    app: Option<&AppHandle>,
    mc_version: &str,
) -> AppResult<JavaInfo> {
    let major = required_major_for(mc_version);

    ensure_component(app,major,java_component_for(mc_version,major)).await
}

pub(super) async fn ensure_component(app: Option<&AppHandle>,major:i32,component:String)->AppResult<JavaInfo>{
    // 设置中手动指定的 Java 若版本匹配，优先使用
    let settings = util::load_settings();
    if !settings.java_path.trim().is_empty() {
        if let Some(info) = detect_java(Path::new(settings.java_path.trim())) {
            if info.major == major {
                return Ok(info);
            }
        }
    }
    if let Some(info) = scan_list().into_iter().find(|j| j.major == major) {
        return Ok(info);
    }


    util::append_log(
        "INFO",
        &format!("未找到 Java {}，开始自动下载 {} 运行时", major, component),
    );
    if let Some(h) = app {
        let _ = h.emit(
            "download-state",
            serde_json::json!({ "stage": "java", "msg": format!("自动下载 Java {}（{}）", major, component) }),
        );
    }

    let java_root = util::launcher_dir().join("java").join(&component);
    util::ensure_dir(&java_root)?;
    let client = util::http(30)?;

    // 1. Java Runtime 索引（官方失败时使用 BMCLAPI）
    let index_url = "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
    let index = match util::get_json(&client, index_url).await {
        Ok(v) => v,
        Err(_) => {
            let mirror = "https://bmclapi2.bangbang93.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
            util::get_json(&client, mirror).await?
        }
    };
    let manifest_url = index
        .get("windows-x64")
        .and_then(|p| p.get(&component))
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|e| e.get("manifest"))
        .and_then(|m| m.get("url"))
        .and_then(|u| u.as_str())
        .ok_or_else(|| {
            AppError::api(format!("Mojang 没有提供 {} 的 Windows x64 版本", component))
        })?;

    // 2. 运行时文件清单（官方失败时按相同路径走 BMCLAPI）
    let manifest = match util::get_json(&client, manifest_url).await {
        Ok(v) => v,
        Err(_) => {
            let mirror = manifest_url.replace(
                "https://piston-meta.mojang.com",
                "https://bmclapi2.bangbang93.com",
            );
            util::get_json(&client, &mirror).await?
        }
    };
    let files = manifest
        .get("files")
        .and_then(|f| f.as_object())
        .ok_or_else(|| AppError::api("Java Runtime 清单缺少 files"))?;

    let mut tasks: Vec<DlTask> = Vec::new();
    for (rel, entry) in files {
        if entry.get("type").and_then(|t| t.as_str()) != Some("file") {
            continue;
        }
        let raw = entry.get("downloads").and_then(|d| d.get("raw"));
        let url = raw.and_then(|r| r.get("url")).and_then(|u| u.as_str());
        let sha1 = raw.and_then(|r| r.get("sha1")).and_then(|s| s.as_str());
        let Some(url) = url else { continue };
        let Some(dest) = util::safe_join(&java_root, rel) else {
            continue;
        };
        if let Some(parent) = dest.parent() {
            util::ensure_dir(parent)?;
        }
        let size = raw
            .and_then(|r| r.get("size"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        tasks.push(
            DlTask::new(url, dest, sha1.map(|s| s.to_string()), rel.to_string())
                .with_size(size),
        );
    }
    util::download_many(app.cloned(), "java", tasks).await?;

    let java_exe = java_root.join("bin").join("java.exe");
    let info = detect_java(&java_exe)
        .ok_or_else(|| AppError::inner("Mojang Java Runtime 下载完成但无法运行 java.exe"))?;
    util::append_log(
        "INFO",
        &format!("Java {} 自动安装完成: {}", major, info.path),
    );
    if let Some(h) = app {
        let _ = h.emit(
            "download-state",
            serde_json::json!({ "stage": "done", "msg": format!("Java {} 安装完成", major) }),
        );
    }
    Ok(info)
}

#[tauri::command]
pub async fn ensure_java(app: AppHandle, mc_version: String) -> ApiResp<JavaInfo> {
    to_resp(ensure_java_for_version(Some(&app), &mc_version).await)
}

#[tauri::command]
pub fn pick_java_path(mc_version: String) -> ApiResp<String> {
    to_resp(pick_java(&mc_version).map(|j| j.path))
}
