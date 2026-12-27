//! 原版下载、版本管理、加载器安装（Fabric / Forge / NeoForge / Quilt）
use crate::commands::{java, launch};
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::{LoaderVersion, LocalVersion, RemoteVersion};
use crate::util::{self, DlTask};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;
use tauri::{AppHandle, Emitter};

// ---------------- 安装状态 ----------------

const INSTALL_MARKER: &str = ".installing";
/// 安装进程异常退出后，残留标记超过 30 分钟自动忽略
const INSTALL_STALE_SECS: u64 = 30 * 60;

fn installing_set() -> &'static Mutex<HashSet<String>> {
    static S: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashSet::new()))
}

fn install_marker_path(version: &str) -> PathBuf {
    util::version_dir(version).join(INSTALL_MARKER)
}

/// 版本是否正在安装。进程内的锁 + 磁盘标记双保险；
/// 进程崩溃留下的旧标记超过 2 小时后自动忽略。
pub fn is_installing(version: &str) -> bool {
    if installing_set()
        .lock()
        .map(|s| s.contains(version))
        .unwrap_or(false)
    {
        return true;
    }
    let path = install_marker_path(version);
    let Ok(meta) = fs::metadata(&path) else {
        return false;
    };
    let stale = meta
        .modified()
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .map(|d| d.as_secs() > INSTALL_STALE_SECS)
        .unwrap_or(false);
    if stale {
        let _ = fs::remove_file(&path);
        return false;
    }
    true
}

pub(super) struct InstallMarker {
    version: String,
    path: PathBuf,
}

impl InstallMarker {
    pub(super) fn create(version: &str) -> AppResult<Self> {
        {
            let mut set = installing_set()
                .lock()
                .map_err(|_| AppError::inner("安装状态锁异常"))?;
            if !set.insert(version.to_string()) {
                return Err(AppError::param(format!("{} 正在安装中，请稍候", version)));
            }
        }
        let path = install_marker_path(version);
        if let Some(parent) = path.parent() {
            util::ensure_dir(parent)?;
        }
        if let Err(e) = fs::write(&path, util::now_string().as_bytes()) {
            if let Ok(mut set) = installing_set().lock() {
                set.remove(version);
            }
            return Err(e.into());
        }
        Ok(Self {
            version: version.to_string(),
            path,
        })
    }
}

impl Drop for InstallMarker {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        if let Ok(mut set) = installing_set().lock() {
            set.remove(&self.version);
        }
    }
}

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 官方版本清单（v2 含 sha1/size）
pub const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const FABRIC_META: &str = "https://meta.fabricmc.net/v2";
pub const QUILT_META: &str = "https://meta.quiltmc.org/v3";
pub const FORGE_MAVEN: &str = "https://maven.minecraftforge.net";
pub const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases";

// ---------------- 规则解析 ----------------

/// 判断带 rules 的库/参数在 Windows x64 下是否生效
pub fn rules_allow(rules: Option<&Value>) -> bool {
    let arr = match rules {
        Some(Value::Array(a)) => a,
        _ => return true,
    };
    let mut allow = false;
    for rule in arr {
        let action = rule.get("action").and_then(|v| v.as_str()).unwrap_or("allow");
        // 启动器不启用 demo / quickPlay 等功能参数；带 features 的规则一律视为不匹配，
        // 窗口宽高由启动参数统一补齐，避免空 quickPlay 参数导致游戏启动失败。
        if rule.get("features").is_some() {
            continue;
        }
        let matched = match rule.get("os") {
            None => true,
            Some(os) => {
                let name_ok = os
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(|n| n == "windows")
                    .unwrap_or(true);
                let arch_ok = match os.get("arch").and_then(|v| v.as_str()) {
                    None => true,
                    Some("x86_64") | Some("amd64") | Some("x64") => true,
                    Some(_) => false,
                };
                name_ok && arch_ok
            }
        };
        if matched {
            allow = action == "allow";
        }
    }
    allow
}

// ---------------- 版本解析 ----------------

fn read_version_json(dir: &Path, name: &str) -> Option<Value> {
    util::read_json(&dir.join(format!("{}.json", name)))
}

/// 沿 inheritsFrom 找到最底层的原版版本号
pub fn base_game_version(version: &str) -> AppResult<String> {
    let mut current = version.to_string();
    let mut seen = HashSet::new();
    for _ in 0..8 {
        if !seen.insert(current.clone()) {
            break;
        }
        let dir = util::version_dir(&current);
        let Some(v) = read_version_json(&dir, &current) else {
            break;
        };
        match v.get("inheritsFrom").and_then(|x| x.as_str()) {
            Some(parent) if !parent.is_empty() => current = parent.to_string(),
            _ => {
                // PCL 自动生成的加载器版本会把原版号写在 clientVersion
                if let Some(cv) = v.get("clientVersion").and_then(|x| x.as_str()) {
                    if !cv.is_empty() {
                        return Ok(cv.to_string());
                    }
                }
                return Ok(v
                    .get("id")
                    .and_then(|x| x.as_str())
                    .unwrap_or(&current)
                    .to_string());
            }
        }
    }
    Ok(current)
}

fn loader_coordinate(meta: &Value) -> Option<(&'static str, &str)> {
    meta["libraries"].as_array()?.iter().find_map(|lib| {
        let mut fields = lib["name"].as_str()?.split(':');
        let pair = (fields.next()?, fields.next()?);
        let v = fields.next()?.split('@').next()?.trim();
        if v.is_empty() {return None;}
        match pair {
            ("net.fabricmc", "fabric-loader") => Some(("fabric",v)),
            ("org.quiltmc", "quilt-loader") => Some(("quilt",v)),
            ("net.neoforged", "neoforge") => Some(("neoforge",v)),
            (group @ ("net.minecraftforge"|"net.neoforged"), "forge"|"fmlloader") => {
                let version = v.split_once('-').map_or(v,|(_,tail)|tail);
                Some((if group=="net.neoforged" {"neoforge"}else{"forge"},version))
            },
            _ => None,
        }
    })
}
fn loader_info(name: &str, meta: &Value) -> (String,String) {
    let coord = loader_coordinate(meta);
    let kind = meta["loader"].as_str().filter(|x| !x.is_empty()).or_else(||coord.map(|x|x.0))
        .map(str::to_ascii_lowercase).unwrap_or_else(||detect_loader(name,meta["mainClass"].as_str().unwrap_or_default()));
    let version = loader_version_of(name,meta,&kind);
    (kind,version)
}
pub(super) fn preserve_loader(meta:&mut Value, name:&str) {
    let (loader,version)=loader_info(name,meta);
    if loader!="vanilla" && meta.is_object() {
        meta["loader"]=json!(loader);
        if !version.is_empty() {meta["loaderVersion"]=json!(version);}
    }
}

/// 加载器版本：优先读 version.json 的 loader 字段，其次从目录名推断
fn loader_version_of(name: &str, vjson: &Value, loader: &str) -> String {
    if let Some(v) = vjson
        .get("loaderVersion")
        .or_else(|| vjson.get("loader_version"))
        .and_then(|x| x.as_str()).filter(|x| !x.is_empty())
    {
        return v.to_string();
    }
    if let Some((_,v)) = loader_coordinate(vjson).filter(|x|x.0==loader) { return v.to_owned(); }
    let name = name.split(" - 副本").next().unwrap_or(name);
    let lower = name.to_lowercase();
    if loader == "fabric" {
        if let Some(rest) = lower.strip_prefix("fabric-loader-") {
            if let Some((ver, _)) = rest.rsplit_once('-') {
                return ver.to_string();
            }
        }
    }
    if loader == "quilt" {
        if let Some(rest) = lower.strip_prefix("quilt-loader-") {
            if let Some((ver, _)) = rest.rsplit_once('-') {
                return ver.to_string();
            }
        }
    }
    if loader == "forge" || loader == "neoforge" {
        let key = if loader == "neoforge" && lower.contains("forge-") {
            "forge"
        } else {
            loader
        };
        if let Some(idx) = lower.rfind(key) {
            let tail = &name[idx + key.len()..];
            let tail = tail.trim_start_matches(['-', '_', ' ']);
            if !tail.is_empty() {
                return tail.to_string();
            }
        }
    }
    // PCL 目录名形如 "26.3-Fabric 0.20.0" / "26.2-Forge_65.0.3"
    if let Some(idx) = lower.rfind(loader) {
        let tail = &name[idx + loader.len()..];
        let tail = tail.trim_start_matches(['-', '_', ' ']);
        if !tail.is_empty() {
            return tail.to_string();
        }
    }
    String::new()
}

// Version names are also Windows directory names. Never accept a path as an instance ID.
pub(super) fn check_name(name: &str) -> AppResult<()> {
    if name.is_empty() || name.ends_with(['.', ' ']) || name.contains(['/', '\\', ':', '?', '*', '"', '<', '>', '|'])
        || name.chars().any(char::is_control) {
        return Err(AppError::param("版本名或文件夹名无效"));
    }
    Ok(())
}

fn asset_hash(hash: &str) -> AppResult<()> {
    if hash.len()!=40 || !hash.bytes().all(|b|b.is_ascii_hexdigit()) {
        return Err(AppError::api("资源索引包含错误的校验值，请重新下载索引"));
    }
    Ok(())
}

/// 合并 inheritsFrom 链，得到可直接启动的完整 version.json
pub fn resolve_version_json(version: &str) -> AppResult<Value> {
    check_name(version)?;
    let dir = util::version_dir(version);
    let mut v = read_version_json(&dir, version)
        .ok_or_else(|| AppError::param(format!("版本 {} 未安装", version)))?;

    let mut depth = 0;
    let mut next = v
        .get("inheritsFrom")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    while let Some(parent_name) = next {
        depth += 1;
        if depth > 6 {
            return Err(AppError::inner("版本继承链过深"));
        }
        check_name(&parent_name)?;
        let pdir = util::version_dir(&parent_name);
        let parent = read_version_json(&pdir, &parent_name)
            .ok_or_else(|| AppError::inner(format!("缺少父版本 {}", parent_name)))?;
        v = merge_version(&v, &parent);
        next = parent
            .get("inheritsFrom")
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
    }
    if let Some(jar)=v["jar"].as_str().filter(|s| !s.is_empty()) {check_name(jar)?;}
    Ok(v)
}

fn merge_version(child: &Value, parent: &Value) -> Value {
    let mut out = parent.clone();
    let child_obj = match child.as_object() {
        Some(o) => o,
        None => return out,
    };
    if let Some(obj) = out.as_object_mut() {
        for (k, v) in child_obj {
            match k.as_str() {
                "libraries" => {
                    let mut libs = parent
                        .get("libraries")
                        .and_then(|x| x.as_array())
                        .cloned()
                        .unwrap_or_default();
                    libs.extend(v.as_array().cloned().unwrap_or_default());
                    obj.insert("libraries".to_string(), Value::Array(libs));
                }
                "arguments" => {
                    let mut game = parent
                        .get("arguments")
                        .and_then(|a| a.get("game"))
                        .and_then(|x| x.as_array())
                        .cloned()
                        .unwrap_or_default();
                    game.extend(v.get("game").and_then(|x| x.as_array()).cloned().unwrap_or_default());
                    let mut jvm = parent
                        .get("arguments")
                        .and_then(|a| a.get("jvm"))
                        .and_then(|x| x.as_array())
                        .cloned()
                        .unwrap_or_default();
                    jvm.extend(v.get("jvm").and_then(|x| x.as_array()).cloned().unwrap_or_default());
                    obj.insert("arguments".to_string(), json!({ "game": game, "jvm": jvm }));
                }
                _ => {
                    obj.insert(k.clone(), v.clone());
                }
            }
        }
    }
    out
}

/// 清理用户输入的版本名：剔除路径分隔符、Windows 保留字符和保留设备名。
pub(super) fn clean_version_name(desired: &str) -> String {
    let mapped: String = desired
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    let filtered: String = mapped
        .chars()
        .filter(|c| !":*?\"<>|".contains(*c))
        .collect();
    let mut base = filtered.trim().trim_matches('.').trim().to_string();
    base = base.chars().take(80).collect();
    while base.ends_with('.') || base.ends_with(' ') {
        base.pop();
    }
    let stem = base
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    const RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM1", "COM2", "COM3", "COM4", "COM5",
        "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7",
        "LPT8", "LPT9",
    ];
    if RESERVED.contains(&stem.as_str()) {
        base.insert(0, '_');
    }
    base
}

/// 整合包版本名：优先使用整合包名字，冲突时追加序号。
pub fn unique_modpack_version_name(desired: &str) -> String {
    let cleaned = clean_version_name(desired);
    let base: String = if cleaned.is_empty() {
        "整合包".to_string()
    } else {
        cleaned
    };
    if !util::version_dir(&base).exists() {
        return base;
    }
    for i in 2..1000 {
        let candidate = format!("{} ({})", base, i);
        if !util::version_dir(&candidate).exists() {
            return candidate;
        }
    }
    let stamp = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{} ({})", base, stamp)
}

/// 把加载器版本合并成独立整合包版本：
/// - 移除 inheritsFrom，避免启动器里出现父版本依赖
/// - 复制客户端 jar 到整合包目录
/// - 保留 clientVersion / loader / loaderVersion 供版本列表识别
pub fn write_standalone_modpack_version(
    source_version: &str,
    pack_name: &str,
    mc: &str,
    loader: &str,
    loader_ver: &str,
    dir: &Path,
) -> AppResult<()> {
    let merged = resolve_version_json(source_version)?;
    let (_, client_jar) = client_jar_path(source_version, &merged);
    if !client_jar.is_file() || util::file_size(&client_jar) == 0 {
        return Err(AppError::inner("缺少客户端 jar，无法创建整合包独立版本"));
    }

    util::ensure_dir(dir)?;
    let pack_jar = dir.join(format!("{}.jar", pack_name));
    fs::copy(&client_jar, &pack_jar)?;

    let mut standalone = merged;
    if let Some(obj) = standalone.as_object_mut() {
        obj.insert("id".to_string(), Value::String(pack_name.to_string()));
        obj.insert("jar".to_string(), Value::String(pack_name.to_string()));
        obj.remove("inheritsFrom");
        obj.insert("clientVersion".to_string(), Value::String(mc.to_string()));
        obj.insert("type".to_string(), Value::String("modpack".to_string()));
        if !loader.is_empty() {
            obj.insert("loader".to_string(), Value::String(loader.to_string()));
        }
        if !loader_ver.is_empty() {
            obj.insert(
                "loaderVersion".to_string(),
                Value::String(loader_ver.to_string()),
            );
        }
    }
    util::write_json(&dir.join(format!("{}.json", pack_name)), &standalone)?;
    create_dirs_at(dir)?;
    Ok(())
}

fn detect_loader(id: &str, main: &str) -> String {
    let low = format!("{} {}", id, main).to_lowercase();
    if low.contains("neoforge") {
        "neoforge".to_string()
    } else if low.contains("fabric") {
        "fabric".to_string()
    } else if low.contains("quilt") {
        "quilt".to_string()
    } else if low.contains("forge") {
        "forge".to_string()
    } else {
        "vanilla".to_string()
    }
}

// ---------------- 版本图标 ----------------

const ICON_LIMIT: u64 = 8 * 1024 * 1024;

fn image_mime(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("image/png", "png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("image/jpeg", "jpg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("image/gif", "gif"))
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some(("image/webp", "webp"))
    } else {
        None
    }
}

fn image_data_url(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > ICON_LIMIT {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let (mime, _) = image_mime(&bytes)?;
    Some(format!("data:{};base64,{}", mime, B64.encode(bytes)))
}

fn custom_icon_file(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if name.starts_with(".launcher-icon.")
            && entry.file_type().map(|t| t.is_file()).unwrap_or(false)
        {
            Some(entry.path())
        } else {
            None
        }
    })
}

fn pcl_logo_file(dir: &Path) -> Option<PathBuf> {
    for folder in [dir.join("PCL"), dir.join("pcl")] {
        let Ok(rd) = fs::read_dir(&folder) else { continue };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name == "logo.png" && entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                return Some(entry.path());
            }
        }
    }
    None
}

fn version_icon_data_url(dir: &Path) -> String {
    custom_icon_file(dir)
        .and_then(|p| image_data_url(&p))
        .or_else(|| pcl_logo_file(dir).and_then(|p| image_data_url(&p)))
        .unwrap_or_default()
}

#[tauri::command]
pub fn set_version_icon(version: String, path: Option<String>) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let dir = util::version_dir(version.trim());
        if !dir.is_dir() {
            return Err(AppError::param("版本不存在"));
        }
        // 先验证新图片，再删除旧图标，避免选错文件后把已有图标一起丢掉。
        let prepared = if let Some(path) = path.filter(|p| !p.trim().is_empty()) {
            let src = PathBuf::from(path.trim());
            if !src.is_file() {
                return Err(AppError::param("选择图片失败：文件不存在"));
            }
            let meta = fs::metadata(&src)?;
            if meta.len() == 0 || meta.len() > ICON_LIMIT {
                return Err(AppError::param("图标大小需在 8MB 以内"));
            }
            let bytes = fs::read(&src)?;
            let (_, ext) = image_mime(&bytes)
                .ok_or_else(|| AppError::param("图标仅支持 PNG / JPG / WebP / GIF"))?;
            Some((bytes, ext))
        } else {
            None
        };
        if let Ok(rd) = fs::read_dir(&dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if name.starts_with(".launcher-icon.") {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
        if let Some((bytes, ext)) = prepared {
            fs::write(dir.join(format!(".launcher-icon.{}", ext)), bytes)?;
            util::append_log("INFO", &format!("已更新版本 {} 的自定义图标", version.trim()));
        }
        Ok(())
    })();
    to_resp(r)
}

// ---------------- 本地版本 ----------------

#[tauri::command]
pub fn get_local_versions() -> ApiResp<Vec<LocalVersion>> {
    to_resp(local_versions())
}

pub fn local_versions() -> AppResult<Vec<LocalVersion>> {
    let root = util::game_dir();
    let dir = root.join("versions");
    util::ensure_dir(&dir)?;
    let mut out: Vec<LocalVersion> = Vec::new();
    let mut shared_mods = None;
    for entry in fs::read_dir(&dir)?.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let vdir = entry.path();
        let vjson = match read_version_json(&vdir, &name) {
            Some(v) => v,
            None => continue,
        };
        let id = vjson
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(&name)
            .to_string();
        let main_class = vjson
            .get("mainClass")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let inherits = vjson
            .get("inheritsFrom")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let (loader, lv) = loader_info(&name,&vjson);
        let game_version = base_game_version(&name).unwrap_or_else(|_| id.clone());
        // 改名后游戏版本号和实际目录名可以不同。按启动时的规则定位客户端。
        let (jar_name, jar_path) = client_jar_path(&name, &vjson);
        let has_jar = jar_path.is_file();
        let size = util::file_size(&jar_path);
        let profile = super::profile::read_from_version_dir(&vdir);
        let game_dir = profile.game_dir(&root, &vdir);
        let count_mods = || {
            fs::read_dir(game_dir.join("mods")).map_or(0, |rd| {
                rd.flatten().filter(|e| {
                    let n = e.file_name().to_string_lossy().to_lowercase();
                    n.ends_with(".jar") || n.ends_with(".jar.disabled")
                }).count()
            })
        };
        let mods = if profile.shared_game_dir {
            *shared_mods.get_or_insert_with(count_mods)
        } else {
            count_mods()
        };
        let kind = vjson
            .get("type")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("release")
            .to_string();
        out.push(LocalVersion {
            game_dir: game_dir.to_string_lossy().into_owned(),
            version_dir: vdir.to_string_lossy().into_owned(),
            root_dir: root.to_string_lossy().into_owned(),
            profile,
            name: name.clone(),
            id,
            game_version,
            main_class,
            loader,
            loader_version: lv,
            jar: jar_name,
            inherits_from: inherits,
            kind,
            icon: version_icon_data_url(&vdir),
            mods,
            size,
            has_jar,
            installing: is_installing(&name),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[tauri::command]
pub fn get_version_detail(version: String) -> ApiResp<Value> {
    to_resp(resolve_version_json(&version))
}

// ---------------- 远端版本 ----------------

#[tauri::command]
pub async fn fetch_remote_versions() -> ApiResp<Vec<RemoteVersion>> {
    to_resp(remote_versions().await)
}

async fn remote_versions() -> AppResult<Vec<RemoteVersion>> {
    let m = util::get_json_auto(MANIFEST_URL).await?;
    let arr = m
        .get("versions")
        .and_then(|v| v.as_array())
        .ok_or_else(|| AppError::api("版本清单格式异常"))?;
    let mut out = Vec::with_capacity(arr.len());
    for v in arr {
        out.push(RemoteVersion {
            id: v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            kind: v.get("type").and_then(|x| x.as_str()).unwrap_or("release").to_string(),
            url: v.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            release_time: v
                .get("releaseTime")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
        });
    }
    Ok(out)
}

// ---------------- 依赖收集 ----------------

pub fn maven_path(name: &str) -> Option<String> {
    // group:artifact:version[:classifier][@extension]
    let (coord, ext) = match name.split_once('@') {
        Some((c, e)) => (c, e),
        None => (name, "jar"),
    };
    let parts: Vec<&str> = coord.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).copied().filter(|s| !s.is_empty());
    let file = match classifier {
        Some(c) => format!("{}-{}-{}.{}", artifact, version, c, ext),
        None => format!("{}-{}.{}", artifact, version, ext),
    };
    Some(format!("{}/{}/{}/{}", group, artifact, version, file))
}

fn join_maven(base: &str, path: &str) -> String {
    if base.trim().is_empty() {
        format!("https://libraries.minecraft.net/{}", path)
    } else {
        format!("{}/{}", base.trim_end_matches('/'), path)
    }
}

fn is_native_path(path: &str) -> bool {
    // 只接受 x64 的 natives-windows，排除 arm64 / x86 变体
    let file = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    file.ends_with("-natives-windows.jar")
}

/// 元数据里 Windows natvies 会同时列出 x64 / arm64 / x86，
/// 必须只保留 x64 版本，否则会解压错误的 DLL 覆盖正确文件。
fn skip_wrong_native_variant(name: &str, path: &str) -> bool {
    let low_name = name.to_lowercase();
    let low_path = path.to_lowercase();
    let native = low_name.contains(":natives-") || low_path.contains("-natives-");
    if !native {
        return false;
    }
    let x86_or_arm = low_name.contains("natives-windows-arm64")
        || low_name.contains("natives-windows-x86")
        || low_name.contains("natives-macos")
        || low_name.contains("natives-linux")
        || low_path.contains("natives-windows-arm64")
        || low_path.contains("natives-windows-x86")
        || low_path.contains("natives-macos")
        || low_path.contains("natives-linux");
    x86_or_arm
}

/// 收集 library 下载任务 + natives 压缩包。
///
/// 兼容三类元数据：
/// - 官方版本：downloads.artifact
/// - Fabric / Quilt：只有 name + url + 顶层 sha1
/// - Forge / NeoForge：installer 生成的混合形式
fn library_tasks(vjson: &Value, version: &str) -> (Vec<DlTask>, Vec<PathBuf>) {
    let lib_root = util::game_dir().join("libraries");
    let mut tasks: Vec<DlTask> = Vec::new();
    let mut natives: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let libs = match vjson.get("libraries").and_then(|v| v.as_array()) {
        Some(a) => a,
        None => return (tasks, natives),
    };

    for lib in libs {
        if !rules_allow(lib.get("rules")) {
            continue;
        }
        let name = lib.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let base = lib.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let downloads = lib.get("downloads");
        let top_sha1 = lib.get("sha1").and_then(|v| v.as_str()).map(|s| s.to_string());
        if skip_wrong_native_variant(name, "") {
            continue;
        }

        // 1) 普通 artifact
        let artifact = downloads.and_then(|d| d.get("artifact"));
        let artifact_path = artifact
            .and_then(|a| a.get("path"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| maven_path(name));
        if let Some(path) = artifact_path {
            if seen.insert(path.clone()) {
                let url = artifact
                    .and_then(|a| a.get("url"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| join_maven(base, &path));
                let sha1 = artifact
                    .and_then(|a| a.get("sha1"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| top_sha1.clone());
                let size = artifact
                    .and_then(|a| a.get("size"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let dest = lib_root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
                let label = dest
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("library")
                    .to_string();
                if is_native_path(&path) {
                    natives.push(dest.clone());
                }
                if !url.trim().is_empty() {
                    tasks.push(DlTask::new(url, dest, sha1, label).with_size(size));
                }
            }
        }

        // 2) 老版本 natives classifier
        let natives_key = lib
            .get("natives")
            .and_then(|n| n.get("windows"))
            .and_then(|v| v.as_str())
            .map(|s| s.replace("${arch}", "64"));
        if let Some(key) = natives_key {
            if let Some(clf) = downloads
                .and_then(|d| d.get("classifiers"))
                .and_then(|c| c.get(&key))
            {
                let path = clf
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| maven_path(&format!("{}:{}", name, key)));
                if let Some(path) = path {
                    let url = clf
                        .get("url")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| join_maven(base, &path));
                    let sha1 = clf.get("sha1").and_then(|v| v.as_str()).map(|s| s.to_string());
                    let size = clf.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                    let dest = lib_root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
                    if seen.insert(path.clone()) && !url.trim().is_empty() {
                        tasks.push(DlTask::new(url, dest.clone(), sha1, key.clone()).with_size(size));
                    }
                    natives.push(dest);
                }
            }
        }

        // 3) 现代 LWJGL：独立 natives-windows classifier 库
        if let Some(clfs) = downloads.and_then(|d| d.get("classifiers")).and_then(|c| c.as_object()) {
            for (key, clf) in clfs {
                if !key.to_lowercase().contains("windows") {
                    continue;
                }
                let path = clf
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| maven_path(&format!("{}:{}", name, key)));
                let Some(path) = path else { continue };
                let url = clf
                    .get("url")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| join_maven(base, &path));
                let sha1 = clf.get("sha1").and_then(|v| v.as_str()).map(|s| s.to_string());
                let size = clf.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                let dest = lib_root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
                if seen.insert(path.clone()) && !url.trim().is_empty() {
                    tasks.push(DlTask::new(url, dest.clone(), sha1, key.clone()).with_size(size));
                }
                natives.push(dest);
            }
        }
    }
    let _ = version;
    let mut dedup = HashSet::new();
    natives.retain(|p| dedup.insert(p.to_string_lossy().to_string()));
    (tasks, natives)
}

fn extract_natives(vjson: &Value, version: &str) -> AppResult<()> {
    let (_, natives) = library_tasks(vjson, version);
    if natives.is_empty() {
        return Ok(());
    }
    let out = util::game_dir().join("natives").join(version);
    // 每次启动前重建，避免历史版本残留的 arm64/x86 DLL 覆盖 x64
    if out.exists() {
        let _ = fs::remove_dir_all(&out);
    }
    util::ensure_dir(&out)?;
    for jar in natives {
        if jar.exists() {
            if let Err(e) = util::extract_zip(&jar, &out, &["META-INF/"]) {
                let msg = format!(
                    "解压原生库失败 {}：{}",
                    jar.to_string_lossy(),
                    e.msg
                );
                util::append_log("WARN", &msg);
                return Err(AppError::inner(msg));
            }
        }
    }
    Ok(())
}

// ---------------- 原版安装 ----------------

#[tauri::command]
pub async fn install_version(app: AppHandle, version: String) -> ApiResp<()> {
    let _lock = INSTALL_LOCK.lock().await;
    to_resp(do_install(&app, &version).await)
}

/// 已安装版本的完整性修复：不再要求版本名出现在 Mojang 清单中，
/// 因此加载器版本、整合包独立版本和重命名后的版本也能使用。
#[tauri::command]
pub async fn repair_version(app: AppHandle, version: String) -> ApiResp<Value> {
    let r = async {
        check_name(&version)?;
        let _lock = INSTALL_LOCK.try_lock().map_err(|_|AppError::param("正在安装版本，请完成后再检查完整性"))?;
        if is_installing(&version) {
            return Err(AppError::param("该版本正在安装，完成后再检查完整性"));
        }
        if launch::is_launching() {
            return Err(AppError::param("游戏正在启动/校验，请稍后再检查完整性"));
        }
        if launch::running_version() == version {
            return Err(AppError::param("该版本正在运行，请先退出游戏"));
        }
        let vdir = util::version_dir(&version);
        let vjson = read_version_json(&vdir, &version)
            .ok_or_else(|| AppError::param(format!("版本 {} 未安装或 version.json 缺失", version)))?;
        if let Some(parent) = vjson.get("inheritsFrom").and_then(|x| x.as_str()) {
            if !parent.is_empty() { check_name(parent)?; }
            if !parent.is_empty()
                && !util::version_dir(parent)
                    .join(format!("{}.json", parent))
                    .is_file()
            {
                append_repair_log(&format!("修复 {}：先补齐父版本 {}", version, parent));
                do_install(&app, parent).await?;
            }
        }
        append_repair_log(&format!("开始校验版本 {}", version));
        verify_runtime(Some(&app), &version, true).await
    }
    .await;
    to_resp(r)
}

fn append_repair_log(msg: &str) {
    util::append_log("INFO", msg);
}

pub async fn do_install(app: &AppHandle, version: &str) -> AppResult<()> {
    do_install_inner(Some(app), version).await
}

/// 可脱离 Tauri 运行的安装核心（单元测试/命令行自检也使用）
pub async fn do_install_inner(app: Option<&AppHandle>, version: &str) -> AppResult<()> {
    install_base(app, version, true).await
}

// Parent versions are shared by game, loader and pack installs. Serialize their
// preparation and report completion only after the outer task has committed.
pub(super) static INSTALL_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn install_base(app: Option<&AppHandle>, version: &str, notify: bool) -> AppResult<()> {
    let handle = app.cloned();
    util::append_log("INFO", &format!("开始安装版本 {}", version));
    if let Some(h) = app {
        let _ = h.emit(
            "download-state",
            json!({ "stage": "meta", "msg": "获取版本清单" }),
        );
    }

    let manifest = util::get_json_auto(MANIFEST_URL).await?;
    let entry = manifest
        .get("versions")
        .and_then(|v| v.as_array())
        .and_then(|a| {
            a.iter()
                .find(|v| v.get("id").and_then(|x| x.as_str()) == Some(version))
        })
        .cloned()
        .ok_or_else(|| AppError::param(format!("未找到版本 {}", version)))?;
    let meta_url = entry
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    if meta_url.is_empty() {
        return Err(AppError::api("版本元数据地址缺失"));
    }
    let vjson = util::get_json_auto(&meta_url).await?;

    let vdir = util::version_dir(version);
    util::ensure_dir(&vdir)?;
    // 安装标记：安装完成前禁止启动该版本
    let _install_marker = InstallMarker::create(version)?;
    util::write_json(&vdir.join(format!("{}.json", version)), &vjson)?;

    // 1. client.jar（官方失败时可用 BMCL 的 /version/<id>/client）
    if let Some(client) = vjson.get("downloads").and_then(|d| d.get("client")) {
        if let Some(url) = client.get("url").and_then(|v| v.as_str()) {
            let sha1 = client.get("sha1").and_then(|v| v.as_str()).map(|s| s.to_string());
            let size = client.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            let jar = vdir.join(format!("{}.jar", version));
            if util::STAGED_GAME.try_with(|_| ()).is_ok() && sha1.is_some() {
                let cached = util::configured_game_dir().join("versions").join(version).join(format!("{version}.jar"));
                if util::file_matches(&cached, sha1.as_deref()) {
                    fs::copy(&cached, &jar)?;
                }
            }
            if let Some(h) = app {
                let _ = h.emit(
                    "download-state",
                    json!({ "stage": "client", "msg": "下载客户端 jar" }),
                );
            }
            let task = DlTask::new(url, jar, sha1, format!("{}.jar", version))
                .with_size(size)
                .with_alt(format!("{}/version/{}/client", util::BMCLAPI, version));
            util::download_many(handle.clone(), "client", vec![task]).await?;
        }
    }

    // 2. libraries + natives
    if let Some(h) = app {
        let _ = h.emit(
            "download-state",
            json!({ "stage": "library", "msg": "下载依赖库" }),
        );
    }
    let (lib_tasks, _) = library_tasks(&vjson, version);
    if util::STAGED_GAME.try_with(|_| ()).is_ok() {
        let root = util::game_dir().join("libraries");
        let shared = util::configured_game_dir().join("libraries");
        for t in &lib_tasks {
            if let Ok(relative) = t.dest.strip_prefix(&root) {
                let existing = shared.join(relative);
                if t.sha1.is_some() && util::file_matches(&existing, t.sha1.as_deref()) && !t.dest.exists() {
                    util::ensure_dir(t.dest.parent().unwrap())?;
                    fs::copy(&existing, &t.dest)?;
                }
            }
        }
    }
    util::download_many_with(handle.clone(), "library", lib_tasks, 16).await?;
    extract_natives(&vjson, version)?;

    // Pack installs use the shared assets directory after leaving the staging area.
    if util::STAGED_GAME.try_with(|_| ()).is_err() {
    if let Some(h) = app {
        let _ = h.emit(
            "download-state",
            json!({ "stage": "asset", "msg": "下载游戏资源" }),
        );
    }
    install_assets(handle.as_ref(), &vjson).await?;
    }

    create_version_dirs(version)?;
    util::append_log("INFO", &format!("版本 {} 安装完成", version));
    if let Some(h) = app.filter(|_| notify) {
        let _ = h.emit(
            "download-state",
            json!({ "stage": "done", "msg": "安装完成" }),
        );
    }
    Ok(())
}

pub(super) async fn install_assets(app: Option<&AppHandle>, vjson: &Value) -> AppResult<()> {
    let index = match vjson.get("assetIndex") {
        Some(i) => i,
        None => return Ok(()),
    };
    let index_id = index.get("id").and_then(|v| v.as_str()).unwrap_or("legacy");
    let url = index.get("url").and_then(|v| v.as_str()).unwrap_or_default();
    if url.is_empty() {
        return Ok(());
    }
    let sha1 = index.get("sha1").and_then(|v| v.as_str()).map(|s| s.to_string());
    let assets_root = util::game_dir().join("assets");
    check_name(index_id)?;
    let index_dir = assets_root.join("indexes");
    util::ensure_dir(&index_dir)?;
    let index_path = index_dir.join(format!("{}.json", index_id));
    util::download_many(
        app.cloned(),
        "asset-index",
        vec![DlTask::new(url, index_path.clone(), sha1, format!("{}.json", index_id))],
    )
    .await?;

    let data = util::read_json(&index_path).ok_or_else(|| AppError::inner("资源索引解析失败"))?;
    let objects = match data.get("objects").and_then(|o| o.as_object()) {
        Some(o) => o,
        None => return Ok(()),
    };
    let objects_root = assets_root.join("objects");
    let mut tasks: Vec<DlTask> = Vec::with_capacity(objects.len());
    let mut seen = HashSet::new();
    for (name, obj) in objects {
        let hash = match obj.get("hash").and_then(|v| v.as_str()) {
            Some(h) => h.to_string(),
            None => continue,
        };
        asset_hash(&hash)?;
        if !seen.insert(hash.clone()) {continue;}
        let prefix = &hash[..2];
        let dest = objects_root.join(prefix).join(&hash);
        let url = format!("https://resources.download.minecraft.net/{}/{}", prefix, hash);
        let size = obj.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        // name 仅作为展示
        let _ = name;
        tasks.push(DlTask::new(url, dest, Some(hash.clone()), hash).with_size(size));
    }
    util::download_many_with(app.cloned(), "asset", tasks, 32).await?;

    // 老版本虚拟资源目录
    if data.get("virtual").and_then(|v| v.as_bool()).unwrap_or(false) || index_id == "pre-1.6" {
        let virtual_dir = assets_root.join("virtual").join(index_id);
        for (name, obj) in objects {
            if let Some(hash) = obj.get("hash").and_then(|v| v.as_str()) {
                if hash.len() < 2 {
                    continue;
                }
                let src = objects_root.join(&hash[..2]).join(hash);
                let dst = util::safe_join(&virtual_dir,name).ok_or_else(|| AppError::param("虚拟资源文件路径无效"))?;
                if src.exists() {
                    if let Some(p) = dst.parent() {
                        util::ensure_dir(p)?;
                    }
                    let _ = fs::copy(src, dst);
                }
            }
        }
    }
    Ok(())
}

fn create_version_dirs(version: &str) -> AppResult<()> {
    create_dirs_at(&util::version_dir(version))
}

fn create_dirs_at(base: &Path) -> AppResult<()> {
    for d in [
        "mods",
        "config",
        "saves",
        "resourcepacks",
        "shaderpacks",
        "schematics",
        "screenshots",
        "logs",
        "crash-reports",
    ] {
        util::ensure_dir(&base.join(d))?;
    }
    Ok(())
}

/// 客户端 jar 的实际位置：加载器版本通常复用父版本的 jar。
pub fn client_jar_path(version: &str, merged: &Value) -> (String, PathBuf) {
    // Forge/NeoForge 的 ignoreList 使用 ${version_name}.jar，因此优先使用
    // versions/<加载器版本>/<加载器版本>.jar（由 ensure_runtime_files 从原版 jar 复制）。
    let specific = util::version_dir(version).join(format!("{}.jar", version));
    let has_jar_field = merged
        .get("jar")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .is_some();
    if !has_jar_field && specific.exists() {
        return (version.to_string(), specific);
    }
    let jar_version = merged
        .get("jar")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .or_else(|| {
            merged
                .get("inheritsFrom")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| version.to_string());
    let path = util::version_dir(&jar_version).join(format!("{}.jar", jar_version));
    (jar_version, path)
}

/// 校验全部资源（index/objects），缺失或大小不一致的自动补下。
async fn ensure_assets(app: Option<&AppHandle>, merged: &Value) -> AppResult<()> {
    let Some(index) = merged.get("assetIndex") else {
        return Ok(());
    };
    let index_id = index
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("legacy")
        .to_string();
    let url = index.get("url").and_then(|v| v.as_str()).unwrap_or("");
    if url.is_empty() {
        return Ok(());
    }
    let assets_root = util::game_dir().join("assets");
    check_name(&index_id)?;
    let index_path = assets_root.join("indexes").join(format!("{}.json", index_id));
    let sha1 = index.get("sha1").and_then(|v| v.as_str()).map(|s| s.to_string());
    if !util::file_matches(&index_path, sha1.as_deref()) {
        util::download_many(
            app.cloned(),
            "asset-index",
            vec![DlTask::new(url, index_path.clone(), sha1, format!("{}.json", index_id))],
        )
        .await?;
    }
    let data = match util::read_json(&index_path) {
        Some(v) => v,
        None => return Err(AppError::inner("资源索引解析失败")),
    };
    let Some(objects) = data.get("objects").and_then(|o| o.as_object()) else {
        return Ok(());
    };
    let root = assets_root.join("objects");
    let mut tasks = Vec::new();
    let mut seen = HashSet::new();
    for (_, obj) in objects {
        let Some(hash) = obj.get("hash").and_then(|v| v.as_str()) else {
            continue;
        };
        asset_hash(hash)?;
        if !seen.insert(hash) {continue;}
        let dest = root.join(&hash[..2]).join(hash);
        let size = obj.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        let ok = dest.exists() && (size == 0 || util::file_size(&dest) == size);
        if !ok {
            let url = format!("https://resources.download.minecraft.net/{}/{}", &hash[..2], hash);
            tasks.push(
                DlTask::new(url, dest, Some(hash.to_string()), hash.to_string()).with_size(size),
            );
        }
    }
    util::download_many_with(app.cloned(), "asset-verify", tasks, 32).await?;
    Ok(())
}

/// 启动前完整性校验并补齐：主 jar、全部 libraries、natives、assets。
pub async fn ensure_runtime_files(app: &AppHandle, version: &str) -> AppResult<Value> {
    ensure_runtime_files_inner(Some(app), version).await
}

/// 可脱离 Tauri 运行的完整性校验核心。
pub async fn ensure_runtime_files_inner(app: Option<&AppHandle>, version: &str) -> AppResult<Value> {
    verify_runtime(app, version, false).await
}

async fn verify_runtime(app: Option<&AppHandle>, version: &str, deep:bool) -> AppResult<Value> {
    let handle = app.cloned();
    let merged = resolve_version_json(version)?;
    if let Some(h) = app {
        let _ = h.emit(
            "download-state",
            json!({ "stage": "verify", "msg": "检查版本文件完整性" }),
        );
    }

    // 1. 客户端 jar（加载器版本复用父版本）
    let (jar_version, jar_path) = client_jar_path(version, &merged);
    let expected=merged["downloads"]["client"]["sha1"].as_str();
    if !jar_path.is_file() || util::file_size(&jar_path) == 0 || (deep && !util::file_matches(&jar_path,expected)) {
        let client = merged
            .get("downloads")
            .and_then(|d| d.get("client"))
            .ok_or_else(|| AppError::inner("version.json 缺少 client 下载信息"))?;
        let url = client
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| AppError::inner("client 下载地址缺失"))?;
        let sha1 = client.get("sha1").and_then(|v| v.as_str()).map(|s| s.to_string());
        let size = client.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        let alt = if jar_version != version {
            format!("{}/version/{}/client", util::BMCLAPI, jar_version)
        } else {
            format!("{}/version/{}/client", util::BMCLAPI, version)
        };
        util::download_many(
            handle.clone(),
            "client",
            vec![DlTask::new(url, jar_path.clone(), sha1, format!("{}.jar", jar_version))
                .with_size(size)
                .with_alt(alt)],
        )
        .await?;
    }

    // Forge/NeoForge 的启动参数以 `${version_name}.jar` 作为 ignoreList 条目，
    // 在版本目录生成同名客户端 jar（内容与原版 jar 相同）。
    let (loader, _) = loader_info(version, &merged);
    if (loader == "forge" || loader == "neoforge")
        && merged.get("jar").and_then(|v| v.as_str()).is_none()
        && jar_version != version
    {
        let specific = util::version_dir(version).join(format!("{}.jar", version));
        if !specific.exists() && jar_path.exists() {
            if let Some(parent) = specific.parent() {
                util::ensure_dir(parent)?;
            }
            fs::copy(&jar_path, &specific)?;
            util::append_log(
                "INFO",
                &format!("为 {} 生成版本客户端 jar: {}", version, specific.to_string_lossy()),
            );
        }
    }

    // 2. 依赖库（按 sha1 校验，缺失/损坏都重下）
    let (libs, _) = library_tasks(&merged, version);
    let mut tasks: Vec<DlTask> = Vec::new();
    for t in libs {
        if !util::file_matches(&t.dest, t.sha1.as_deref()) {
            tasks.push(t);
        }
    }
    util::download_many(handle.clone(), "library-verify", tasks).await?;

    // 3. natives 解压（现代版本是 classifier 库）
    extract_natives(&merged, version)?;

    // 4. assets
    if util::STAGED_GAME.try_with(|_| ()).is_err() {
        if deep { install_assets(handle.as_ref(), &merged).await?; }
        else { ensure_assets(handle.as_ref(), &merged).await?; }
    }

    Ok(merged)
}

// ---------------- 删除 / 重命名 ----------------

fn dependent_versions(name: &str) -> Vec<String> {
    let root = util::game_dir().join("versions");
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(root) {
        for entry in rd.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let other = entry.file_name().to_string_lossy().to_string();
            if other == name {
                continue;
            }
            if let Some(v) = read_version_json(&entry.path(), &other) {
                if ["inheritsFrom","jar"].iter().any(|k| v[*k].as_str().is_some_and(|x|x.eq_ignore_ascii_case(name))) {
                    out.push(other);
                }
            }
        }
    }
    out.sort();
    out
}

// 原版清单通常只有 id。第一次改名时保留它，后续改名只改变实例名。
// 子版本继续沿 inheritsFrom 获取原版号，不能把加载器实例名当成原版号。
fn rename_metadata(meta: &mut Value, old: &str, new: &str) {
    preserve_loader(meta, old);
    let Some(obj) = meta.as_object_mut() else { return };
    let has_value = |key: &str| {
        obj.get(key).and_then(Value::as_str).is_some_and(|s| !s.is_empty())
    };
    if !has_value("inheritsFrom") && !has_value("clientVersion") {
        let original = obj.get("id").and_then(Value::as_str)
            .filter(|s| !s.is_empty()).unwrap_or(old).to_owned();
        obj.insert("clientVersion".into(), Value::String(original));
    }
    obj.insert("id".into(), Value::String(new.into()));
    if obj.get("jar").and_then(Value::as_str).is_some_and(|x|x.eq_ignore_ascii_case(old)) {
        obj.insert("jar".into(), Value::String(new.into()));
    }
}

// 先检查所有目标，再写清单和改名。按相反顺序撤回失败操作。
fn rename_files(old_name:&str,new_name:&str, move_instance:bool)->AppResult<()> {
    let old = util::version_dir(old_name);
    let mut moves=Vec::new();
    let mut changes=Vec::new();
    if move_instance {
        for ext in ["json","jar"] {
            let from=old.join(format!("{old_name}.{ext}"));
            if from.exists() { moves.push((from,old.join(format!("{new_name}.{ext}")))); }
        }
        let natives=util::game_dir().join("natives");
        if natives.join(old_name).is_dir() { moves.push((natives.join(old_name),natives.join(new_name))); }
        let profile=super::profile::path(old_name);
        if profile.is_file() {moves.push((profile,super::profile::path(new_name)));}
        moves.push((old.clone(),util::version_dir(new_name)));
    }
    for (_,dest) in &moves {if dest.symlink_metadata().is_ok() {return Err(AppError::param(format!("目标已存在：{}",dest.display())));}}
    let mut names=dependent_versions(old_name);
    if move_instance && old.join(format!("{old_name}.json")).exists(){names.push(old_name.to_owned());}
    for name in names {
        let file=super::library::owned_version_dir(&name)?.join(format!("{name}.json"));
        if file.symlink_metadata()?.is_symlink(){return Err(AppError::param("版本清单不能是链接"));}
        fs::OpenOptions::new().write(true).open(&file)?;
        let before=fs::read(&file)?;
        let mut v=util::read_json(&file).filter(Value::is_object).ok_or_else(||AppError::param("无法读取版本清单"))?;
        if name==old_name {rename_metadata(&mut v,old_name,new_name);} else {
            for k in ["inheritsFrom","jar"] {if v[k].as_str().is_some_and(|x|x.eq_ignore_ascii_case(old_name)){v[k]=json!(new_name);}}
        }
        changes.push((file,before,v));
    }
    let (mut written, mut moved)=(0,0);
    let result=(|| -> AppResult<()> {
        for (path,_,v) in &changes {written+=1;util::write_json(path,v)?;}
        for (from,to) in &moves {fs::rename(from,to)?;moved+=1;}
        Ok(())
    })();
    if let Err(err)=result {
        let mut failed=false;
        for (from,to) in moves[..moved].iter().rev(){failed |= fs::rename(to,from).is_err();}
        for (file,before,_) in changes[..written].iter().rev(){failed |= fs::write(file,before).is_err();}
        if failed {return Err(AppError::inner(format!("改名失败且未完全回滚，请检查版本目录：{err}")));}
        return Err(err);
    }
    Ok(())
}

#[tauri::command]
pub fn delete_version(version: String) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let dir = super::library::owned_version_dir(&version)?;
        if is_installing(&version) {
            return Err(AppError::param("该版本正在安装，完成后再删除"));
        }
        if launch::is_launching() {
            return Err(AppError::param("游戏正在启动/校验，请稍后再删除版本"));
        }
        if launch::running_version().eq_ignore_ascii_case(&version) {
            return Err(AppError::param("该版本正在运行，请先退出游戏"));
        }
        let dependents = dependent_versions(&version);
        if !dependents.is_empty() {
            return Err(AppError::param(format!(
                "以下版本依赖 {}，请先删除或重命名它们：{}",
                version,
                dependents.join("、")
            )));
        }
        // The version owns its installation directory. A shared runtime root is never
        // used as a deletion target, even when this is the only version using it.
        fs::remove_dir_all(&dir)?;
        let _ = fs::remove_file(super::profile::path(&version));
        let _ = fs::remove_dir_all(util::game_dir().join("natives").join(&version));
        util::append_log("WARN", &format!("已删除版本 {}", version));
        Ok(())
    })();
    to_resp(r)
}

#[tauri::command]
pub fn rename_version(old_name: String, new_name: String) -> ApiResp<String> {
    let r = (|| -> AppResult<String> {
        check_name(&old_name)?;
        let new_name = clean_version_name(&new_name);
        if new_name.trim().is_empty() {
            return Err(AppError::param("版本名不能为空"));
        }
        if new_name == old_name {
            return Ok(new_name);
        }
        let old_dir = super::library::owned_version_dir(&old_name)?;
        let new_dir = util::version_dir(&new_name);
        if is_installing(&old_name) {
            return Err(AppError::param("该版本正在安装，完成后再重命名"));
        }
        if launch::is_launching() {
            return Err(AppError::param("游戏正在启动/校验，请稍后再重命名版本"));
        }
        if launch::running_version().eq_ignore_ascii_case(&old_name) {
            return Err(AppError::param("该版本正在运行，请先退出游戏"));
        }
        if new_dir.symlink_metadata().is_ok() {
            return Err(AppError::param("目标版本名已存在"));
        }
        if old_dir.join(format!("{new_name}.json")).exists() || old_dir.join(format!("{new_name}.jar")).exists() {
            return Err(AppError::param("当前目录内已有目标名称的文件，请换一个版本名"));
        }
        rename_files(&old_name,&new_name,true)?;
        Ok(new_name)
    })();
    to_resp(r)
}

#[test]
fn renaming_standalone_instances_preserves_the_game_version() {
    let mut vanilla = json!({"id": "1.20.1"});
    rename_metadata(&mut vanilla, "1.20.1", "生存");
    rename_metadata(&mut vanilla, "生存", "生存二周目");
    assert_eq!(vanilla, json!({"id": "生存二周目", "clientVersion": "1.20.1"}));

    let mut pack = json!({"id": "Pack", "jar": "Pack", "clientVersion": "1.21.1"});
    rename_metadata(&mut pack, "Pack", "副本");
    assert_eq!(pack, json!({"id": "副本", "jar": "副本", "clientVersion": "1.21.1"}));
}

#[tokio::test]
async fn renaming_parent_and_child_keeps_inheritance_and_jar_references() {
    let root = std::env::temp_dir().join(format!("xml-rename-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    util::STAGED_GAME.scope(root.clone(), async {
        let mut parent = json!({"id": "1.20.1"});
        let mut child = json!({"id": "Fabric", "inheritsFrom": "1.20.1", "jar": "1.20.1"});
        rename_metadata(&mut child, "Fabric", "模组");
        assert!(child.get("clientVersion").is_none());
        let child_file = util::version_dir("模组").join("模组.json");
        util::write_json(&child_file, &child).unwrap();
        rename_metadata(&mut parent, "1.20.1", "原版");
        let parent_dir = util::version_dir("原版");
        util::write_json(&parent_dir.join("原版.json"), &parent).unwrap();
        rename_files("1.20.1", "原版",false).unwrap();
        let updated = util::read_json(&child_file).unwrap();
        assert_eq!(updated["inheritsFrom"], "原版");
        assert_eq!(updated["jar"], "原版");
        assert_eq!(base_game_version("模组").unwrap(), "1.20.1");
        assert_eq!(client_jar_path("模组", &updated).1, parent_dir.join("原版.jar"));
    }).await;
    fs::remove_dir_all(root).unwrap();
}

// ---------------- 加载器 ----------------

// Only use the names of installers offered for this exact Minecraft release.
// Opening the official download page does not execute third-party code.
fn optifine_files(mc: &str, catalog: &str) -> Vec<LoaderVersion> {
    let pattern = format!(r"(?:preview_)?OptiFine_{}_([a-zA-Z0-9_]+)\.jar", regex::escape(mc));
    let re = Regex::new(&pattern).expect("escaped Minecraft version");
    let mut names = HashSet::new();
    let mut files = Vec::new();
    for item in re.find_iter(catalog) {
        let name = item.as_str();
        if names.insert(name) {
            files.push(LoaderVersion {
                version: name.to_owned(),
                stable: !name.to_lowercase().contains("pre"),
                release_time: String::new(),
            });
        }
    }
    files
}

async fn optifine_versions(mc: &str) -> AppResult<Vec<LoaderVersion>> {
    check_name(mc)?;
    if mc.len() > 80 { return Err(AppError::param("游戏版本号过长")); }
    let official = "https://optifine.net/downloads";
    let mirror = "https://bmclapi2.bangbang93.com/optifine/versionList";
    let mode = util::source_mode();
    let urls = match mode.as_str() {
        "official" => vec![official],
        "mirror" => vec![mirror],
        _ => vec![official, mirror],
    };
    let client = util::http(12)?;
    let mut response = None;
    let mut failure = None;
    for url in urls {
        match util::get_text(&client, url).await {
            Ok(catalog) if catalog.contains("OptiFine_") => {
                let files = optifine_files(mc, &catalog);
                if !files.is_empty() { return Ok(files); }
                response = Some(files);
            }
            Ok(_) => failure = Some(AppError::api("OptiFine 版本列表格式异常")),
            Err(e) => failure = Some(e),
        }
    }
    response.ok_or_else(|| failure.unwrap_or_else(|| AppError::api("无法读取 OptiFine 列表")))
}

#[test]
fn optifine_catalog_matches_the_selected_game_only() {
    let files = optifine_files("1.20.1", "OptiFine_1.20.1_HD_U_I6.jar OptiFine_1.20.1_HD_U_I6.jar OptiFine_1.20_HD_U_I5.jar preview_OptiFine_1.20.1_HD_U_I5_pre4.jar");
    assert_eq!(files.len(), 2);
    assert!(files[0].stable && !files[1].stable);
    assert!(files[1].version.starts_with("preview_"));
}

async fn fabric_loader_versions(mc: &str) -> AppResult<Vec<LoaderVersion>> {
    let url = format!("{}/versions/loader/{}", FABRIC_META, mc);
    let v = util::get_json_auto(&url).await?;
    let arr = v.as_array().ok_or_else(|| AppError::api("Fabric 加载器列表异常"))?;
    let mut out = Vec::new();
    for item in arr {
        let ver = item
            .get("loader")
            .and_then(|l| l.get("version"))
            .and_then(|x| x.as_str())
            .unwrap_or("");
        if ver.is_empty() {
            continue;
        }
        out.push(LoaderVersion {
            version: ver.to_string(),
            stable: item
                .get("loader")
                .and_then(|l| l.get("stable"))
                .and_then(|x| x.as_bool())
                .unwrap_or(false),
            release_time: String::new(),
        });
    }
    Ok(out)
}

async fn quilt_loader_versions(mc: &str) -> AppResult<Vec<LoaderVersion>> {
    let url = format!("{}/versions/loader/{}", QUILT_META, mc);
    let v = util::get_json_auto(&url).await?;
    let arr = v.as_array().ok_or_else(|| AppError::api("Quilt 加载器列表异常"))?;
    let mut out = Vec::new();
    for item in arr {
        let ver = item
            .get("loader")
            .and_then(|l| l.get("version"))
            .and_then(|x| x.as_str())
            .unwrap_or("");
        if !ver.is_empty() {
            out.push(LoaderVersion {
                version: ver.to_string(),
                stable: true,
                release_time: String::new(),
            });
        }
    }
    Ok(out)
}

async fn maven_versions(url: &str) -> AppResult<Vec<String>> {
    let xml = util::get_text_auto(url).await?;
    let re = Regex::new(r"<version>([^<]+)</version>").map_err(|e| AppError::inner(e.to_string()))?;
    Ok(re
        .captures_iter(&xml)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .collect())
}

fn neoforge_prefix(mc: &str) -> String {
    // NeoForge 1.20.1 使用独立的 net.neoforged:forge 与 1.20.1-47.1.x 版本号；
    // 1.20.2+ 才开始使用 net.neoforged:neoforge 与 "<minor>.<patch>" 方案。
    if mc == "1.20.1" {
        return "47.1".to_string();
    }
    let parts: Vec<&str> = mc.split('.').collect();
    if parts.len() >= 3 {
        format!("{}.{}", parts[1], parts[2])
    } else if parts.len() == 2 {
        format!("{}.0", parts[1])
    } else {
        "0.0".to_string()
    }
}

async fn neoforge_metadata(mc: &str) -> AppResult<Vec<String>> {
    let url = if mc == "1.20.1" {
        format!("{}/net/neoforged/forge/maven-metadata.xml", NEOFORGE_MAVEN)
    } else {
        format!("{}/net/neoforged/neoforge/maven-metadata.xml", NEOFORGE_MAVEN)
    };
    maven_versions(&url).await
}

fn neoforge_versions(mc: &str, list: Vec<String>) -> Vec<LoaderVersion> {
    let mut out: Vec<LoaderVersion> = if mc == "1.20.1" {
        let prefix = "1.20.1-";
        list.into_iter()
            .filter(|v| v.starts_with(prefix))
            .map(|v| v[prefix.len()..].to_string())
            .filter(|v| v.starts_with("47.1."))
            .map(|v| LoaderVersion {
                stable: !v.contains("beta"),
                version: v,
                release_time: String::new(),
            })
            .collect()
    } else {
        let prefix = format!("{}.", neoforge_prefix(mc));
        list.into_iter()
            .filter(|v| v.starts_with(&prefix))
            .map(|v| LoaderVersion {
                stable: !v.contains("beta") && !v.contains("alpha"),
                version: v,
                release_time: String::new(),
            })
            .collect()
    };
    out.reverse();
    out
}

/// NeoForge installer 的完整版本号与文件名（兼容 1.20.1 遗留命名）。
pub(super) fn neoforge_installer_info(mc: &str, loader: &str) -> (String, String, String, String) {
    if mc == "1.20.1" {
        let full = format!("{}-{}", mc, loader);
        (
            format!("/net/neoforged/forge/{}/forge-{}-installer.jar", full, full),
            format!("forge-{}-installer.jar", full),
            full,
            "legacy".to_string(),
        )
    } else {
        (
            format!(
                "/net/neoforged/neoforge/{}/neoforge-{}-installer.jar",
                loader, loader
            ),
            format!("neoforge-{}-installer.jar", loader),
            loader.to_string(),
            "modern".to_string(),
        )
    }
}

#[tauri::command]
pub async fn fetch_loader_versions(loader: String, mc_version: String) -> ApiResp<Vec<LoaderVersion>> {
    let r = async {
        match loader.as_str() {
            "optifine" => optifine_versions(&mc_version).await,
            "fabric" => fabric_loader_versions(&mc_version).await,
            "quilt" => quilt_loader_versions(&mc_version).await,
            "forge" => {
                let list = maven_versions(&format!(
                    "{}/net/minecraftforge/forge/maven-metadata.xml",
                    FORGE_MAVEN
                ))
                .await?;
                let prefix = format!("{}-", mc_version);
                let mut out: Vec<LoaderVersion> = list
                    .into_iter()
                    .filter(|v| v.starts_with(&prefix))
                    .map(|v| LoaderVersion {
                        version: v[prefix.len()..].to_string(),
                        stable: true,
                        release_time: String::new(),
                    })
                    .collect();
                out.reverse();
                Ok(out)
            }
            "neoforge" => {
                let list = neoforge_metadata(&mc_version).await?;
                Ok::<Vec<LoaderVersion>, AppError>(neoforge_versions(&mc_version, list))
            }
            _ => Err(AppError::param("未知加载器")),
        }
    }
    .await;
    to_resp(r)
}

pub async fn install_fabric(mc: &str, loader: &str) -> AppResult<String> {
    let lv = if loader.is_empty() {
        let list = fabric_loader_versions(mc).await?;
        list.iter()
            .find(|l| l.stable)
            .or_else(|| list.first())
            .map(|l| l.version.clone())
            .ok_or_else(|| AppError::api("没有可用的 Fabric 加载器版本"))?
    } else {
        loader.to_string()
    };
    let url = format!(
        "{}/versions/loader/{}/{}/profile/json",
        FABRIC_META, mc, lv
    );
    let mut vjson = util::get_json_auto(&url).await?;
    let name = format!("fabric-loader-{}-{}", lv, mc);
    if let Some(obj) = vjson.as_object_mut() {
        obj.entry("id".to_string()).or_insert_with(|| Value::String(name.clone()));
        obj.entry("jar".to_string()).or_insert_with(|| Value::String(mc.to_string()));
        obj.entry("inheritsFrom".to_string()).or_insert_with(|| Value::String(mc.to_string()));
    }
    let dir = util::version_dir(&name);
    util::ensure_dir(&dir)?;
    util::write_json(&dir.join(format!("{}.json", name)), &vjson)?;
    Ok(name)
}

pub async fn install_quilt(mc: &str, loader: &str) -> AppResult<String> {
    let lv = if loader.is_empty() {
        let list = quilt_loader_versions(mc).await?;
        list.first()
            .map(|l| l.version.clone())
            .ok_or_else(|| AppError::api("没有可用的 Quilt 加载器版本"))?
    } else {
        loader.to_string()
    };
    let url = format!(
        "{}/versions/loader/{}/{}/profile/json",
        QUILT_META, mc, lv
    );
    let mut vjson = util::get_json_auto(&url).await?;
    let name = format!("quilt-loader-{}-{}", lv, mc);
    if let Some(obj) = vjson.as_object_mut() {
        obj.entry("id".to_string()).or_insert_with(|| Value::String(name.clone()));
        obj.entry("jar".to_string()).or_insert_with(|| Value::String(mc.to_string()));
        obj.entry("inheritsFrom".to_string()).or_insert_with(|| Value::String(mc.to_string()));
    }
    let dir = util::version_dir(&name);
    util::ensure_dir(&dir)?;
    util::write_json(&dir.join(format!("{}.json", name)), &vjson)?;
    Ok(name)
}

fn read_zip_text(path: &Path, name: &str) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let mut entry = archive.by_name(name).ok()?;
    let mut text = String::new();
    use std::io::Read;
    entry.read_to_string(&mut text).ok()?;
    Some(text)
}

/// 预下载 installer 内的全部依赖。NeoForge 官方 Maven 在部分网络下不可达，
/// 但 BMCLAPI 镜像可用；提前放好文件后 installer 会直接跳过下载。
async fn preload_installer_libraries(
    app: Option<&AppHandle>,
    installer: &Path,
) -> AppResult<()> {
    let Some(text) = read_zip_text(installer, "install_profile.json") else {
        return Ok(());
    };
    let profile: Value = serde_json::from_str(&text)
        .map_err(|e| AppError::inner(format!("install_profile.json 解析失败: {}", e)))?;
    let mut all_libs: Vec<Value> = Vec::new();
    if let Some(arr) = profile
        .get("libraries")
        .or_else(|| profile.get("versionInfo").and_then(|v| v.get("libraries")))
        .and_then(|v| v.as_array())
    {
        all_libs.extend(arr.iter().cloned());
    }
    // installer 生成 version.json 时还会下载自身 FML 库；一并预下载，
    // 避免官方 Maven 不通时安装器卡在 Connect timed out。
    if let Some(text) = read_zip_text(installer, "version.json") {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            let arr = v
                .get("libraries")
                .or_else(|| v.get("versionInfo").and_then(|x| x.get("libraries")))
                .and_then(|x| x.as_array());
            if let Some(arr) = arr {
                all_libs.extend(arr.iter().cloned());
            }
        }
    }
    let lib_root = util::game_dir().join("libraries");
    let mut tasks = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for lib in &all_libs {
        let Some(art) = lib.get("downloads").and_then(|d| d.get("artifact")) else {
            continue;
        };
        let Some(path) = art.get("path").and_then(|v| v.as_str()) else {
            continue;
        };
        if path.trim().is_empty() {
            continue;
        }
        // Forge/NeoForge 的安装器会自己生成部分产物（例如 1.20.4 的
        // forge-<版本>-client.jar），这些条目的 url 是空字符串。
        // 不能把它们当成下载任务，否则会抛出“没有可用下载地址”。
        let Some(url) = art
            .get("url")
            .and_then(|v| v.as_str())
            .filter(|u| !u.trim().is_empty())
        else {
            continue;
        };
        if !seen.insert(path.to_string()) {
            continue;
        }
        let sha1 = art.get("sha1").and_then(|v| v.as_str()).map(|s| s.to_string());
        let size = art.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        let dest = lib_root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR));
        if !util::file_matches(&dest, sha1.as_deref()) {
            let name = Path::new(path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("installer-library")
                .to_string();
            tasks.push(DlTask::new(url, dest, sha1, name).with_size(size));
        }
    }
    if !tasks.is_empty() {
        util::append_log(
            "INFO",
            &format!("预下载 installer 依赖 {} 个", tasks.len()),
        );
        util::download_many(app.cloned(), "installer-lib", tasks).await?;
    }
    Ok(())
}

/// Forge/NeoForge installer 会检查 launcher_profiles.json；官方启动器未运行时自动补一个空档案。
fn ensure_launcher_profiles(game_dir: &Path) -> AppResult<()> {
    let p = game_dir.join("launcher_profiles.json");
    if !p.exists() {
        util::write_json(
            &p,
            &json!({
                "profiles": {},
                "settings": {
                    "gameDir": game_dir.to_string_lossy(),
                    "javaDir": "",
                    "language": "zh_CN"
                },
                "version": 3
            }),
        )?;
    }
    Ok(())
}

fn run_installer(installer: &Path, game_dir: &Path, java_path: &str) -> AppResult<()> {
    ensure_launcher_profiles(game_dir)?;
    util::append_log(
        "INFO",
        &format!("静默运行安装器: {} (java {})", installer.to_string_lossy(), java_path),
    );

    // 优先按 PCL 的 --installClient --target <gameDir> 调用；
    // 部分旧版 installer 未实现 --target，回退为位置参数。
    let attempts: [Vec<String>; 2] = [
        vec![
            "-jar".into(),
            installer.to_string_lossy().to_string(),
            "--installClient".into(),
            "--target".into(),
            game_dir.to_string_lossy().to_string(),
        ],
        vec![
            "-jar".into(),
            installer.to_string_lossy().to_string(),
            "--installClient".into(),
            game_dir.to_string_lossy().to_string(),
        ],
    ];

    let mut last = String::new();
    for args in attempts {
        let mut cmd = Command::new(java_path);
        cmd.args(&args);
        cmd.current_dir(game_dir);
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let out = cmd
            .output()
            .map_err(|e| AppError::inner(format!("运行安装器失败: {}", e)))?;
        let text = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        util::append_log(
            "INFO",
            &format!("installer 参数 {:?} 输出:\n{}", args, text),
        );
        if out.status.success() {
            return Ok(());
        }
        last = format!("安装器退出码 {:?}: {}", out.status.code(), text.trim());
    }
    Err(AppError::inner(last))
}

fn find_installed_version(mc: &str, keyword: &str) -> Option<String> {
    let dir = util::game_dir().join("versions");
    let mut best: Option<(String, std::time::SystemTime)> = None;
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let json_path = e.path().join(format!("{}.json", name));
            let Some(vjson) = util::read_json(&json_path) else {
                continue;
            };
            let main = vjson
                .get("mainClass")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let inherits = vjson
                .get("inheritsFrom")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let name_low = name.to_lowercase();
            let matches_loader = name_low.contains(keyword)
                || main.contains(keyword)
                || vjson
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_lowercase().contains(keyword))
                    .unwrap_or(false);
            let matches_mc = inherits == mc
                || name_low.starts_with(&format!("{}-", mc))
                || name_low == mc;
            if !matches_loader || !matches_mc {
                continue;
            }
            let mtime = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().map(|(_, t)| mtime > *t).unwrap_or(true) {
                best = Some((name, mtime));
            }
        }
    }
    best.map(|(n, _)| n)
}

async fn install_forge(app: &AppHandle, mc: &str, loader: &str) -> AppResult<String> {
    install_forge_inner(Some(app), mc, loader).await
}

pub async fn install_forge_inner(
    app: Option<&AppHandle>,
    mc: &str,
    loader: &str,
) -> AppResult<String> {
    let handle = app.cloned();
    let lv = if loader.is_empty() {
        let list = maven_versions(&format!(
            "{}/net/minecraftforge/forge/maven-metadata.xml",
            FORGE_MAVEN
        ))
        .await?;
        let prefix = format!("{}-", mc);
        list.into_iter()
            .filter(|v| v.starts_with(&prefix))
            .last()
            .map(|v| v[prefix.len()..].to_string())
            .ok_or_else(|| AppError::api(format!("没有适用于 {} 的 Forge 版本", mc)))?
    } else {
        loader.to_string()
    };

    let full = format!("{}-{}", mc, lv);
    let cache = util::launcher_dir().join("download_cache");
    util::ensure_dir(&cache)?;
    let installer = cache.join(format!("forge-{}-installer.jar", full));
    let url = format!(
        "{}/net/minecraftforge/forge/{}/forge-{}-installer.jar",
        FORGE_MAVEN, full, full
    );
    if let Some(h) = app {
        let _ = h.emit(
            "download-state",
            json!({ "stage": "loader", "msg": "下载 Forge 安装器" }),
        );
    }
    util::download_many(
        handle.clone(),
        "loader",
        vec![DlTask::new(url, installer.clone(), None, "forge-installer.jar").with_aria2()],
    )
    .await?;
    preload_installer_libraries(app, &installer).await?;
    let java_info = java::ensure_java_for_version(app, mc).await?;

    let gd = util::game_dir();
    let inst = installer.clone();
    let java_path = java_info.path.clone();
    tokio::task::spawn_blocking(move || run_installer(&inst, &gd, &java_path))
        .await
        .map_err(|e| AppError::inner(format!("安装器线程异常: {}", e)))??;

    find_installed_version(mc, "forge")
        .ok_or_else(|| AppError::inner("Forge 安装未生成版本目录，请查看日志"))
}

async fn install_neoforge(app: &AppHandle, mc: &str, loader: &str) -> AppResult<String> {
    install_neoforge_inner(Some(app), mc, loader).await
}

pub async fn install_neoforge_inner(
    app: Option<&AppHandle>,
    mc: &str,
    loader: &str,
) -> AppResult<String> {
    let handle = app.cloned();
    let lv = if loader.is_empty() {
        let list = neoforge_metadata(mc).await?;
        neoforge_versions(mc, list)
            .into_iter()
            .next()
            .map(|v| v.version)
            .ok_or_else(|| AppError::api(format!("没有适用于 {} 的 NeoForge 版本", mc)))?
    } else {
        loader.to_string()
    };

    let (url_path, file_name, full, _kind) = neoforge_installer_info(mc, &lv);
    let cache = util::launcher_dir().join("download_cache");
    util::ensure_dir(&cache)?;
    let installer = cache.join(&file_name);
    let url = format!("{}{}", NEOFORGE_MAVEN, url_path);
    if let Some(h) = app {
        let _ = h.emit(
            "download-state",
            json!({ "stage": "loader", "msg": "下载 NeoForge 安装器" }),
        );
    }
    util::download_many(
        handle.clone(),
        "loader",
        vec![DlTask::new(url, installer.clone(), None, file_name.clone()).with_aria2()],
    )
    .await?;
    preload_installer_libraries(app, &installer).await?;
    let java_info = java::ensure_java_for_version(app, mc).await?;

    let gd = util::game_dir();
    let inst = installer.clone();
    let java_path = java_info.path.clone();
    tokio::task::spawn_blocking(move || run_installer(&inst, &gd, &java_path))
        .await
        .map_err(|e| AppError::inner(format!("安装器线程异常: {}", e)))??;
    let _ = full;

    // 1.20.1 的 NeoForge 产物名为 <mc>-forge-<version>，按具体版本号定位
    let keyword = if mc == "1.20.1" { lv.as_str() } else { "neoforge" };
    find_installed_version(mc, keyword)
        .ok_or_else(|| AppError::inner("NeoForge 安装未生成版本目录，请查看日志"))
}

/// 安装加载器：先保证原版完整，再安装加载器并补齐依赖
#[tauri::command]
pub async fn install_loader(
    app: AppHandle,
    mc_version: String,
    loader: String,
    loader_version: String,
) -> ApiResp<String> {
    let _lock = INSTALL_LOCK.lock().await;
    let result = prepare_loader(&app, mc_version, loader, loader_version).await;
    if result.is_ok() {
        let _ = app.emit("download-state", json!({ "stage": "done", "msg": "安装完成" }));
    }
    to_resp(result)
}

pub(super) async fn prepare_loader(
    app: &AppHandle,
    mc_version: String,
    loader: String,
    loader_version: String,
) -> AppResult<String> {
    install_base(Some(app), &mc_version, false).await?;
    if loader == "vanilla" { return Ok(mc_version); }
    let name = match loader.as_str() {
        "fabric" => install_fabric(&mc_version, &loader_version).await?,
        "quilt" => install_quilt(&mc_version, &loader_version).await?,
        "forge" => install_forge(app, &mc_version, &loader_version).await?,
        "neoforge" => install_neoforge(app, &mc_version, &loader_version).await?,
        _ => return Err(AppError::param("未知加载器类型")),
    };
    // 加载器版本 JSON 一写出来就会出现在版本列表里，
    // 这里立刻加安装标记，避免资源还没下完就被启动。
    let _loader_marker = InstallMarker::create(&name)?;
    // 补齐加载器依赖并校验
    let _ = app.emit(
        "download-state",
        json!({ "stage": "loader-lib", "msg": "补齐加载器依赖" }),
    );
    ensure_runtime_files(app, &name).await?;
    create_version_dirs(&name)?;
    util::append_log("INFO", &format!("加载器安装完成: {}", name));
    Ok(name)
}

/// 自动安装 Fabric API（可选）
#[tauri::command]
pub async fn install_fabric_api(app: AppHandle, version: String, mc_version: String) -> ApiResp<Vec<String>> {
    let r = crate::commands::download::install_mod_by_slug(
        &app,
        "fabric-api",
        &version,
        &mc_version,
        "fabric",
    )
    .await;
    to_resp(r)
}


#[test]
fn detect_loader_from_coordinates_before_fallback_to_folder() {
    for (coordinate,kind,version) in [
        ("net.minecraftforge:forge:1.20.1-47.3.0:universal","forge","47.3.0"),
        ("net.neoforged:neoforge:21.1.90:universal","neoforge","21.1.90"),
        ("net.neoforged:forge:1.20.1-47.1.99","neoforge","47.1.99"),
        ("net.fabricmc:fabric-loader:0.16.10","fabric","0.16.10"),
        ("org.quiltmc:quilt-loader:0.24.0","quilt","0.24.0"),
    ] {
        let mut meta=json!({"id":"原始","libraries":[{"name":coordinate}]});
        rename_metadata(&mut meta,"原始","测试 - 副本");
        assert_eq!(loader_info("我的游戏",&meta),(kind.to_owned(),version.to_owned()));
    }
    assert_eq!(loader_info("1.20.1-forge-47.3.0 - 副本",&json!({})).1,"47.3.0");
}
