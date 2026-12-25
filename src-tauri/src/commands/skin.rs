//! 皮肤：本地皮肤库、披风、3D 预览数据、离线账号绑定与微软官方皮肤接口
//!
//! 目录规范对齐 PCL2：
//! - `.minecraft/PCL/Skins`：本地皮肤
//! - `.minecraft/PCL/Capes`：本地披风
//!
//! 账号绑定与官方皮肤缓存保存在 `PCLLauncherData` 中，不会篡改正版账号资源。

use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::Account;
use crate::util;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex as AsyncMutex;

const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const SKIN_DIMS: &[(u32, u32)] = &[(64, 64), (64, 32)];
const CAPE_DIMS: &[(u32, u32)] = &[(64, 32), (22, 17)];
const OFFICIAL_PROFILE: &str = "https://api.minecraftservices.com/minecraft/profile";
const OFFICIAL_SKIN_UPLOAD: &str =
    "https://api.minecraftservices.com/minecraft/profile/skins";

#[derive(Debug, Clone, Serialize)]
pub struct SkinEntry {
    pub file: String,
    pub name: String,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    /// Unix 时间戳（秒）
    pub modified: u64,
    /// data:image/png;base64,...，供预览与缩略图直接使用
    pub data: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CapeEntry {
    pub file: String,
    pub name: String,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub modified: u64,
    pub data: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountSkin {
    pub account_id: String,
    pub account_name: String,
    pub kind: String,
    /// data URL；空字符串表示没有皮肤
    pub skin: String,
    pub cape: String,
    /// 本地皮肤库文件名（正版缓存为空）
    pub skin_file: String,
    /// 本地披风文件名（正版缓存为空）
    pub cape_file: String,
    /// classic | slim
    pub model: String,
    /// local | microsoft | none
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SkinChoice {
    #[serde(default)]
    skin: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    cape: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SkinState {
    #[serde(default)]
    accounts: HashMap<String, SkinChoice>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct OfficialCache {
    #[serde(default)]
    skin_file: String,
    #[serde(default)]
    cape_file: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    fetched_at: u64,
}

fn skin_dir() -> PathBuf {
    let p = util::game_dir().join("PCL").join("Skins");
    let _ = fs::create_dir_all(&p);
    p
}

fn cape_dir() -> PathBuf {
    let p = util::game_dir().join("PCL").join("Capes");
    let _ = fs::create_dir_all(&p);
    p
}

fn cache_dir() -> PathBuf {
    let p = util::launcher_dir().join("skin_cache");
    let _ = fs::create_dir_all(&p);
    p
}

fn state_path() -> PathBuf {
    util::launcher_dir().join("skin-state.json")
}

fn read_state() -> SkinState {
    fs::read_to_string(state_path())
        .ok()
        .and_then(|t| serde_json::from_str::<SkinState>(&t).ok())
        .unwrap_or_default()
}

fn write_state(state: &SkinState) -> AppResult<()> {
    util::write_json(&state_path(), state)
}

fn normalize_model(model: &str) -> String {
    if model.eq_ignore_ascii_case("slim") || model.eq_ignore_ascii_case("alex") {
        "slim".to_string()
    } else {
        "classic".to_string()
    }
}

fn data_url(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(bytes))
}

fn validate_png_bytes(bytes: &[u8], allowed: &[(u32, u32)], label: &str) -> AppResult<(u32, u32)> {
    if bytes.is_empty() {
        return Err(AppError::param(format!("{}文件为空", label)));
    }
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| AppError::param(format!("{}不是有效的 PNG：{}", label, e)))?;
    let (width, height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if !allowed.contains(&(width, height)) {
        let want = allowed
            .iter()
            .map(|(w, h)| format!("{}×{}", w, h))
            .collect::<Vec<_>>()
            .join(" / ");
        return Err(AppError::param(format!(
            "{}尺寸为 {}×{}，仅支持 {}",
            label, width, height, want
        )));
    }
    let buffer_size = reader
        .output_buffer_size()
        .ok_or_else(|| AppError::param(format!("{}图片数据过大或格式不受支持", label)))?;
    let mut out = vec![0u8; buffer_size];
    reader
        .next_frame(&mut out)
        .map_err(|e| AppError::param(format!("{}图片数据损坏：{}", label, e)))?;
    Ok((width, height))
}

fn read_png_file(path: &Path, allowed: &[(u32, u32)], label: &str) -> AppResult<(Vec<u8>, u32, u32)> {
    let meta = fs::metadata(path)?;
    if meta.len() == 0 {
        return Err(AppError::param(format!("{}文件为空", label)));
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return Err(AppError::param(format!(
            "{}文件超过 {} MB",
            label,
            MAX_IMAGE_BYTES / 1024 / 1024
        )));
    }
    if path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("png"))
        != Some(true)
    {
        return Err(AppError::param(format!("{}必须是 PNG 文件", label)));
    }
    let bytes = fs::read(path)?;
    let (w, h) = validate_png_bytes(&bytes, allowed, label)?;
    Ok((bytes, w, h))
}

fn clean_stem(input: &str) -> AppResult<String> {
    let raw = input.trim();
    let raw = raw
        .strip_suffix(".png")
        .or_else(|| raw.strip_suffix(".PNG"))
        .unwrap_or(raw)
        .trim();
    if raw.is_empty() {
        return Err(AppError::param("名称不能为空"));
    }
    if raw.chars().count() > 40 {
        return Err(AppError::param("名称不能超过 40 个字符"));
    }
    if raw.contains('/') || raw.contains('\\') || raw.contains("..") {
        return Err(AppError::param("名称不能包含路径分隔符"));
    }
    let cleaned: String = raw.chars().filter(|c| !":*?\"<>|".contains(*c)).collect();
    let cleaned = cleaned.trim().trim_matches('.').trim().to_string();
    if cleaned.is_empty() {
        return Err(AppError::param("名称无效"));
    }
    Ok(cleaned)
}

fn unique_png_path(dir: &Path, stem: &str) -> PathBuf {
    let mut candidate = dir.join(format!("{}.png", stem));
    if !candidate.exists() {
        return candidate;
    }
    for i in 1..1000 {
        candidate = dir.join(format!("{} ({}).png", stem, i));
        if !candidate.exists() {
            return candidate;
        }
    }
    let fallback = format!("{}-{}", stem, unix_now());
    dir.join(format!("{}.png", fallback))
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 只接受皮肤/披风目录内的纯文件名，拒绝路径穿越。
fn resolve_file(dir: &Path, file: &str) -> AppResult<PathBuf> {
    let file = file.trim();
    if file.is_empty() {
        return Err(AppError::param("文件名不能为空"));
    }
    if file.contains('/') || file.contains('\\') || file.contains("..") {
        return Err(AppError::param("非法文件名"));
    }
    if !file.to_lowercase().ends_with(".png") {
        return Err(AppError::param("只支持 PNG 文件"));
    }
    let full = dir.join(file);
    if !full.is_file() {
        return Err(AppError::param(format!("文件不存在：{}", file)));
    }
    let root = dir
        .canonicalize()
        .map_err(|e| AppError::inner(format!("读取皮肤目录失败：{}", e)))?;
    let canonical = full
        .canonicalize()
        .map_err(|e| AppError::param(format!("文件路径无效：{}", e)))?;
    if !canonical.starts_with(&root) {
        return Err(AppError::param("非法文件路径"));
    }
    Ok(canonical)
}

fn entry_from_file(path: &Path, allowed: &[(u32, u32)], label: &str) -> Option<(SkinEntry, CapeEntry)> {
    let (bytes, width, height) = read_png_file(path, allowed, label).ok()?;
    let meta = fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let file = path.file_name()?.to_str()?.to_string();
    let name = path.file_stem()?.to_str()?.to_string();
    let data = data_url(&bytes);
    let size = meta.len();
    let skin = SkinEntry {
        file: file.clone(),
        name: name.clone(),
        size,
        width,
        height,
        modified,
        data: data.clone(),
    };
    let cape = CapeEntry {
        file,
        name,
        size,
        width,
        height,
        modified,
        data,
    };
    Some((skin, cape))
}

fn list_dir_entries(dir: &Path, allowed: &[(u32, u32)], label: &str) -> Vec<(SkinEntry, CapeEntry)> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            if p.extension()
                .and_then(|s| s.to_str())
                .map(|s| s.eq_ignore_ascii_case("png"))
                != Some(true)
            {
                continue;
            }
            if let Some(pair) = entry_from_file(&p, allowed, label) {
                out.push(pair);
            }
        }
    }
    out.sort_by(|a, b| b.0.modified.cmp(&a.0.modified).then(a.0.name.cmp(&b.0.name)));
    out
}

// ---------------- 本地皮肤库 ----------------

#[tauri::command]
pub fn list_skins() -> ApiResp<Vec<SkinEntry>> {
    let dir = skin_dir();
    let list = list_dir_entries(&dir, SKIN_DIMS, "皮肤")
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    ApiResp::ok(list)
}

#[tauri::command]
pub fn read_skin(file: String) -> ApiResp<String> {
    let r = (|| -> AppResult<String> {
        let path = resolve_file(&skin_dir(), &file)?;
        let bytes = fs::read(path)?;
        validate_png_bytes(&bytes, SKIN_DIMS, "皮肤")?;
        Ok(data_url(&bytes))
    })();
    to_resp(r)
}

#[tauri::command]
pub fn import_skin(path: String, name: String) -> ApiResp<SkinEntry> {
    let r = (|| -> AppResult<SkinEntry> {
        let src = PathBuf::from(path.trim());
        if !src.is_file() {
            return Err(AppError::param("请选择存在的皮肤 PNG 文件"));
        }
        let (bytes, width, height) = read_png_file(&src, SKIN_DIMS, "皮肤")?;
        let stem = if name.trim().is_empty() {
            src.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("skin")
                .to_string()
        } else {
            name
        };
        let stem = clean_stem(&stem)?;
        let dest = unique_png_path(&skin_dir(), &stem);
        fs::write(&dest, &bytes)?;
        let meta = fs::metadata(&dest)?;
        let file = dest
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("skin.png")
            .to_string();
        Ok(SkinEntry {
            file,
            name: stem,
            size: meta.len(),
            width,
            height,
            modified: unix_now(),
            data: data_url(&bytes),
        })
    })();
    to_resp(r)
}

#[tauri::command]
pub fn save_skin_data(data: String, name: String) -> ApiResp<SkinEntry> {
    let r = (|| -> AppResult<SkinEntry> {
        let b64 = data
            .split(',')
            .next_back()
            .unwrap_or(data.as_str())
            .trim();
        let bytes = STANDARD
            .decode(b64)
            .map_err(|e| AppError::param(format!("皮肤数据不是有效的 base64：{}", e)))?;
        if bytes.len() as u64 > MAX_IMAGE_BYTES {
            return Err(AppError::param("皮肤图片过大"));
        }
        let (width, height) = validate_png_bytes(&bytes, SKIN_DIMS, "皮肤")?;
        let stem = clean_stem(if name.trim().is_empty() { "随机皮肤" } else { &name })?;
        let dest = unique_png_path(&skin_dir(), &stem);
        fs::write(&dest, &bytes)?;
        let file = dest
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("skin.png")
            .to_string();
        Ok(SkinEntry {
            file,
            name: stem,
            size: bytes.len() as u64,
            width,
            height,
            modified: unix_now(),
            data: data_url(&bytes),
        })
    })();
    to_resp(r)
}

#[tauri::command]
pub fn delete_skin(file: String) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let path = resolve_file(&skin_dir(), &file)?;
        fs::remove_file(path)?;
        let mut state = read_state();
        for choice in state.accounts.values_mut() {
            if choice.skin == file {
                choice.skin.clear();
            }
        }
        write_state(&state)?;
        Ok(())
    })();
    to_resp(r)
}

#[tauri::command]
pub fn rename_skin(file: String, name: String) -> ApiResp<SkinEntry> {
    let r = (|| -> AppResult<SkinEntry> {
        let old = resolve_file(&skin_dir(), &file)?;
        let stem = clean_stem(&name)?;
        let current_stem = old
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if current_stem == stem {
            return Err(AppError::param("新名称与当前名称相同"));
        }
        let new_path = unique_png_path(&skin_dir(), &stem);
        fs::rename(&old, &new_path)?;
        let (bytes, width, height) = read_png_file(&new_path, SKIN_DIMS, "皮肤")?;
        let new_file = new_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("skin.png")
            .to_string();

        let mut state = read_state();
        for choice in state.accounts.values_mut() {
            if choice.skin == file {
                choice.skin = new_file.clone();
            }
        }
        write_state(&state)?;

        Ok(SkinEntry {
            file: new_file,
            name: stem,
            size: bytes.len() as u64,
            width,
            height,
            modified: unix_now(),
            data: data_url(&bytes),
        })
    })();
    to_resp(r)
}

// ---------------- 本地披风 ----------------

#[tauri::command]
pub fn list_capes() -> ApiResp<Vec<CapeEntry>> {
    let dir = cape_dir();
    let list = list_dir_entries(&dir, CAPE_DIMS, "披风")
        .into_iter()
        .map(|(_, c)| c)
        .collect();
    ApiResp::ok(list)
}

#[tauri::command]
pub fn read_cape(file: String) -> ApiResp<String> {
    let r = (|| -> AppResult<String> {
        let path = resolve_file(&cape_dir(), &file)?;
        let bytes = fs::read(path)?;
        validate_png_bytes(&bytes, CAPE_DIMS, "披风")?;
        Ok(data_url(&bytes))
    })();
    to_resp(r)
}

#[tauri::command]
pub fn import_cape(path: String, name: String) -> ApiResp<CapeEntry> {
    let r = (|| -> AppResult<CapeEntry> {
        let src = PathBuf::from(path.trim());
        if !src.is_file() {
            return Err(AppError::param("请选择存在的披风 PNG 文件"));
        }
        let (bytes, width, height) = read_png_file(&src, CAPE_DIMS, "披风")?;
        let stem = if name.trim().is_empty() {
            src.file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("cape")
                .to_string()
        } else {
            name
        };
        let stem = clean_stem(&stem)?;
        let dest = unique_png_path(&cape_dir(), &stem);
        fs::write(&dest, &bytes)?;
        let meta = fs::metadata(&dest)?;
        let file = dest
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("cape.png")
            .to_string();
        Ok(CapeEntry {
            file,
            name: stem,
            size: meta.len(),
            width,
            height,
            modified: unix_now(),
            data: data_url(&bytes),
        })
    })();
    to_resp(r)
}

#[tauri::command]
pub fn delete_cape(file: String) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let path = resolve_file(&cape_dir(), &file)?;
        fs::remove_file(path)?;
        let mut state = read_state();
        for choice in state.accounts.values_mut() {
            if choice.cape == file {
                choice.cape.clear();
            }
        }
        write_state(&state)?;
        Ok(())
    })();
    to_resp(r)
}

// ---------------- 账号皮肤绑定 ----------------

fn find_account(id: &str) -> AppResult<Account> {
    let (list, _) = util::load_accounts();
    list.into_iter()
        .find(|a| a.id == id)
        .ok_or_else(|| AppError::param("账号不存在"))
}

fn offline_account_skin(account: &Account, choice: &SkinChoice) -> AccountSkin {
    let mut skin = String::new();
    let mut cape = String::new();
    let mut message = String::new();

    if !choice.skin.trim().is_empty() {
        match resolve_file(&skin_dir(), &choice.skin) {
            Ok(path) => match fs::read(&path) {
                Ok(bytes) => skin = data_url(&bytes),
                Err(e) => message = format!("读取本地皮肤失败：{}", e),
            },
            Err(e) => message = e.msg,
        }
    }
    if !choice.cape.trim().is_empty() {
        match resolve_file(&cape_dir(), &choice.cape) {
            Ok(path) => {
                if let Ok(bytes) = fs::read(&path) {
                    cape = data_url(&bytes);
                }
            }
            Err(e) => message = format!("读取本地披风失败：{}", e.msg),
        }
    }

    AccountSkin {
        account_id: account.id.clone(),
        account_name: account.name.clone(),
        kind: account.kind.clone(),
        skin,
        cape,
        skin_file: choice.skin.clone(),
        cape_file: choice.cape.clone(),
        model: normalize_model(&choice.model),
        source: "local".to_string(),
        message,
    }
}

fn cache_key(account: &Account) -> String {
    let raw = if account.uuid.trim().is_empty() {
        account.id.clone()
    } else {
        account.uuid.clone()
    };
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

fn official_cache_path(account: &Account) -> PathBuf {
    cache_dir().join(format!("{}.json", cache_key(account)))
}

fn read_official_cache(account: &Account) -> Option<AccountSkin> {
    let meta: OfficialCache = serde_json::from_str(&fs::read_to_string(official_cache_path(account)).ok()?).ok()?;
    if meta.skin_file.trim().is_empty() {
        return None;
    }
    let skin_path = cache_dir().join(&meta.skin_file);
    if !skin_path.is_file() {
        return None;
    }
    let skin_bytes = fs::read(&skin_path).ok()?;
    validate_png_bytes(&skin_bytes, SKIN_DIMS, "正版皮肤缓存").ok()?;
    let cape = if !meta.cape_file.trim().is_empty() {
        fs::read(cache_dir().join(&meta.cape_file))
            .ok()
            .filter(|b| validate_png_bytes(b, CAPE_DIMS, "正版披风缓存").is_ok())
            .map(|b| data_url(&b))
            .unwrap_or_default()
    } else {
        String::new()
    };
    Some(AccountSkin {
        account_id: account.id.clone(),
        account_name: account.name.clone(),
        kind: account.kind.clone(),
        skin: data_url(&skin_bytes),
        cape,
        skin_file: String::new(),
        cape_file: String::new(),
        model: normalize_model(&meta.model),
        source: "microsoft".to_string(),
        message: String::new(),
    })
}

static OFFICIAL_FETCH_LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();

fn official_fetch_lock() -> &'static AsyncMutex<()> {
    OFFICIAL_FETCH_LOCK.get_or_init(|| AsyncMutex::new(()))
}

async fn fetch_official_skin(account: &Account, refresh: bool) -> AppResult<AccountSkin> {
    if account.kind != "microsoft" {
        return Err(AppError::param("只有微软正版账号可以读取正版皮肤"));
    }

    if !refresh {
        if let Some(cached) = read_official_cache(account) {
            return Ok(cached);
        }
    }

    // 头像和皮肤页可能同时请求；串行化并再次检查缓存，避免重复下载和写坏缓存。
    let _guard = official_fetch_lock().lock().await;
    if !refresh {
        if let Some(cached) = read_official_cache(account) {
            return Ok(cached);
        }
    }

    let cached = read_official_cache(account);
    if account.access_token.trim().is_empty() {
        return Ok(cached.unwrap_or_else(|| AccountSkin {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            kind: account.kind.clone(),
            skin: String::new(),
            cape: String::new(),
            skin_file: String::new(),
            cape_file: String::new(),
            model: "classic".to_string(),
            source: "none".to_string(),
            message: "正版访问令牌不可用，请重新登录微软账号".to_string(),
        }));
    }

    let client = util::http(30)?;
    let resp = client
        .get(OFFICIAL_PROFILE)
        .bearer_auth(account.access_token.trim())
        .send()
        .await?;
    if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
        return Ok(cached.unwrap_or_else(|| AccountSkin {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            kind: account.kind.clone(),
            skin: String::new(),
            cape: String::new(),
            skin_file: String::new(),
            cape_file: String::new(),
            model: "classic".to_string(),
            source: "none".to_string(),
            message: "正版登录已过期，请重新登录微软账号".to_string(),
        }));
    }
    if !resp.status().is_success() {
        let text = resp.text().await.unwrap_or_default();
        let msg = format!("读取正版皮肤失败：{}", text.chars().take(200).collect::<String>());
        return Ok(cached.unwrap_or_else(|| AccountSkin {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            kind: account.kind.clone(),
            skin: String::new(),
            cape: String::new(),
            skin_file: String::new(),
            cape_file: String::new(),
            model: "classic".to_string(),
            source: "none".to_string(),
            message: msg,
        }));
    }
    let profile: Value = resp.json().await?;

    let mut model = "classic".to_string();
    let mut skin_url = String::new();
    if let Some(skins) = profile.get("skins").and_then(|s| s.as_array()) {
        let chosen = skins
            .iter()
            .find(|s| s.get("state").and_then(|v| v.as_str()) == Some("ACTIVE"))
            .or_else(|| skins.first());
        if let Some(skin) = chosen {
            skin_url = skin
                .get("url")
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string();
            model = normalize_model(
                skin.get("variant").and_then(|v| v.as_str()).unwrap_or("CLASSIC"),
            );
        }
    }

    let mut cape_url = String::new();
    if let Some(capes) = profile.get("capes").and_then(|c| c.as_array()) {
        if let Some(cape) = capes
            .iter()
            .find(|c| c.get("state").and_then(|v| v.as_str()) == Some("ACTIVE"))
            .or_else(|| capes.first())
        {
            cape_url = cape
                .get("url")
                .and_then(|u| u.as_str())
                .unwrap_or("")
                .to_string();
        }
    }

    if skin_url.is_empty() {
        return Ok(cached.unwrap_or_else(|| AccountSkin {
            account_id: account.id.clone(),
            account_name: account.name.clone(),
            kind: account.kind.clone(),
            skin: String::new(),
            cape: String::new(),
            skin_file: String::new(),
            cape_file: String::new(),
            model,
            source: "microsoft".to_string(),
            message: "该正版账号当前没有皮肤".to_string(),
        }));
    }

    let key = cache_key(account);
    let skin_name = format!("{}.png", key);
    let skin_bytes = download_bytes(&client, &skin_url).await?;
    validate_png_bytes(&skin_bytes, SKIN_DIMS, "正版皮肤")?;
    fs::write(cache_dir().join(&skin_name), &skin_bytes)?;

    let mut cape_name = String::new();
    if !cape_url.is_empty() {
        if let Ok(bytes) = download_bytes(&client, &cape_url).await {
            if validate_png_bytes(&bytes, CAPE_DIMS, "正版披风").is_ok() {
                let name = format!("{}-cape.png", key);
                fs::write(cache_dir().join(&name), &bytes)?;
                cape_name = name;
            }
        }
    }

    let meta = OfficialCache {
        skin_file: skin_name,
        cape_file: cape_name.clone(),
        model: model.clone(),
        fetched_at: unix_now(),
    };
    util::write_json(&official_cache_path(account), &meta)?;

    Ok(AccountSkin {
        account_id: account.id.clone(),
        account_name: account.name.clone(),
        kind: account.kind.clone(),
        skin: data_url(&skin_bytes),
        cape: if cape_name.is_empty() {
            String::new()
        } else {
            fs::read(cache_dir().join(cape_name))
                .map(|b| data_url(&b))
                .unwrap_or_default()
        },
        skin_file: String::new(),
        cape_file: String::new(),
        model,
        source: "microsoft".to_string(),
        message: String::new(),
    })
}

async fn download_bytes(client: &reqwest::Client, url: &str) -> AppResult<Vec<u8>> {
    let resp = client.get(url).send().await?;
    if !resp.status().is_success() {
        return Err(AppError::new(
            502,
            format!("下载正版皮肤失败：HTTP {}", resp.status().as_u16()),
        ));
    }
    let bytes = resp.bytes().await?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(AppError::inner("正版皮肤文件过大"));
    }
    Ok(bytes.to_vec())
}

async fn account_skin_inner(account_id: &str, refresh: bool) -> AppResult<AccountSkin> {
    let account = find_account(account_id)?;
    if account.kind == "microsoft" {
        fetch_official_skin(&account, refresh).await
    } else {
        let state = read_state();
        let choice = state.accounts.get(&account.id).cloned().unwrap_or_default();
        Ok(offline_account_skin(&account, &choice))
    }
}

#[tauri::command]
pub async fn get_account_skin(account_id: String, refresh: bool) -> ApiResp<AccountSkin> {
    to_resp(account_skin_inner(&account_id, refresh).await)
}

#[tauri::command]
pub async fn refresh_skin_cache(account_id: String) -> ApiResp<AccountSkin> {
    to_resp(account_skin_inner(&account_id, true).await)
}

fn multipart_upload_body(boundary: &str, variant: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(bytes.len() + 512);
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"variant\"\r\n\r\n{}\r\n",
            boundary, variant
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\nContent-Type: image/png\r\n\r\n",
            boundary
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());
    body
}

async fn upload_official_skin(account: &Account, bytes: &[u8], model: &str) -> AppResult<()> {
    if account.access_token.trim().is_empty() {
        return Err(AppError::param("正版访问令牌不可用，请重新登录微软账号"));
    }
    let boundary = format!(
        "----PCCSkin{:x}{:x}",
        unix_now(),
        std::process::id()
    );
    let body = multipart_upload_body(&boundary, model, bytes);
    let client = util::http(60)?;
    let resp = client
        .post(OFFICIAL_SKIN_UPLOAD)
        .bearer_auth(account.access_token.trim())
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={}", boundary),
        )
        .body(body)
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        let hint = if status == 429 {
            "请稍后再试（官方接口限制每分钟一次）"
        } else if status == 401 || status == 403 {
            "正版登录已过期，请重新登录微软账号"
        } else {
            "上传失败"
        };
        return Err(AppError::new(
            status as i32,
            format!("{}：{}", hint, text.chars().take(200).collect::<String>()),
        ));
    }
    Ok(())
}

/// 直接应用一段皮肤数据（官方默认皮肤 / 当前皮肤添加到库后使用）。
/// 正版账号只上传官方接口，不额外保存副本；离线账号才写入本地皮肤库并绑定。
#[tauri::command]
pub async fn apply_skin_data(
    account_id: String,
    data: String,
    model: String,
    cape: String,
    name: String,
) -> ApiResp<AccountSkin> {
    let r = async {
        let account = find_account(&account_id)?;
        let model = normalize_model(&model);
        let b64 = data
            .split(',')
            .next_back()
            .unwrap_or(data.as_str())
            .trim();
        let bytes = STANDARD
            .decode(b64)
            .map_err(|e| AppError::param(format!("皮肤数据无效：{}", e)))?;
        validate_png_bytes(&bytes, SKIN_DIMS, "皮肤")?;

        if account.kind == "microsoft" {
            upload_official_skin(&account, &bytes, &model).await?;
            let mut skin = fetch_official_skin(&account, true).await?;
            if !cape.trim().is_empty() {
                skin.message =
                    "自定义披风仅用于本地预览；正版账号的披风由 Minecraft 官方管理。"
                        .to_string();
            }
            return Ok(skin);
        }

        let stem = clean_stem(if name.trim().is_empty() { "官方默认皮肤" } else { &name })?;
        let dir = skin_dir();
        let same_name = dir.join(format!("{}.png", stem));
        let file_name = if same_name.is_file()
            && fs::read(&same_name).ok().as_deref() == Some(bytes.as_slice())
        {
            // 重复使用同一个默认皮肤时复用已有文件，避免产生 Steve (1)、Steve (2)…
            format!("{}.png", stem)
        } else {
            let dest = unique_png_path(&dir, &stem);
            fs::write(&dest, &bytes)?;
            dest.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("skin.png")
                .to_string()
        };
        let cape_file = if cape.trim().is_empty() {
            String::new()
        } else {
            let p = resolve_file(&cape_dir(), &cape)?;
            validate_png_bytes(&fs::read(&p)?, CAPE_DIMS, "披风")?;
            cape.trim().to_string()
        };
        let mut state = read_state();
        state.accounts.insert(
            account.id.clone(),
            SkinChoice {
                skin: file_name.clone(),
                model: model.clone(),
                cape: cape_file.clone(),
            },
        );
        write_state(&state)?;
        Ok(offline_account_skin(
            &account,
            &SkinChoice {
                skin: file_name,
                model,
                cape: cape_file,
            },
        ))
    }
    .await;
    to_resp(r)
}

#[tauri::command]
pub async fn apply_skin(
    account_id: String,
    file: String,
    model: String,
    cape: String,
    generated_png: String,
    generated_name: String,
) -> ApiResp<AccountSkin> {
    let r = async {
        let account = find_account(&account_id)?;
        let model = normalize_model(&model);

        let mut use_file = file.trim().to_string();
        let mut created_file = String::new();
        if use_file.is_empty() && !generated_png.trim().is_empty() {
            let b64 = generated_png
                .split(',')
                .next_back()
                .unwrap_or(generated_png.as_str())
                .trim();
            let bytes = STANDARD
                .decode(b64)
                .map_err(|e| AppError::param(format!("皮肤数据无效：{}", e)))?;
            validate_png_bytes(&bytes, SKIN_DIMS, "皮肤")?;
            let stem = clean_stem(if generated_name.trim().is_empty() {
                "随机皮肤"
            } else {
                &generated_name
            })?;
            let dest = unique_png_path(&skin_dir(), &stem);
            fs::write(&dest, &bytes)?;
            let file_name = dest
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("skin.png")
                .to_string();
            created_file = file_name.clone();
            use_file = file_name;
        }

        if use_file.trim().is_empty() {
            return Err(AppError::param("请选择或生成一个皮肤"));
        }

        let skin_path = resolve_file(&skin_dir(), &use_file)?;
        let bytes = fs::read(&skin_path)?;
        validate_png_bytes(&bytes, SKIN_DIMS, "皮肤")?;

        if account.kind == "microsoft" {
            upload_official_skin(&account, &bytes, &model).await?;
            let mut skin = fetch_official_skin(&account, true).await?;
            if !cape.trim().is_empty() {
                skin.message =
                    "自定义披风仅用于本地预览；正版账号的披风由 Minecraft 官方管理。"
                        .to_string();
            }
            return Ok(skin);
        }

        let cape_file = if cape.trim().is_empty() {
            String::new()
        } else {
            let p = resolve_file(&cape_dir(), &cape)?;
            validate_png_bytes(&fs::read(&p)?, CAPE_DIMS, "披风")?;
            cape.trim().to_string()
        };

        let mut state = read_state();
        state.accounts.insert(
            account.id.clone(),
            SkinChoice {
                skin: use_file.clone(),
                model: model.clone(),
                cape: cape_file.clone(),
            },
        );
        write_state(&state)?;

        let mut result = offline_account_skin(
            &account,
            &SkinChoice {
                skin: use_file,
                model,
                cape: cape_file,
            },
        );
        if !created_file.is_empty() {
            result.message = format!("已保存到皮肤库：{}", created_file);
        }
        Ok(result)
    }
    .await;
    to_resp(r)
}
