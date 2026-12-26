//! 启动器设置、目录与系统操作
use crate::error::{to_resp, ApiResp, AppResult};
use crate::models::{LanWorld, Settings};
use crate::util;
use tokio::net::UdpSocket;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

pub mod portable;

#[tauri::command]
pub fn get_settings() -> ApiResp<Settings> {
    ApiResp::ok(util::load_settings())
}

#[tauri::command]
pub fn save_settings(settings: Settings) -> ApiResp<Settings> {
    let mut s = settings;
    if s.named_game_dirs.iter().any(|(path, name)| {
        !std::path::Path::new(path).is_absolute() || name.trim().is_empty()
            || name.chars().count() > 48 || name.chars().any(char::is_control)
    }) {
        return ApiResp::err(400, "请选择完整的游戏目录，并为它填写 1 到 48 字的名称");
    }
    if s.download_concurrency > 64 {
        return ApiResp::err(400, "最大并发文件数应为 0 至 64 的整数");
    }
    if s.download_limit_kib > 1_048_576 {
        return ApiResp::err(400, "下载限速应为 0 至 1048576 KiB/s 的整数");
    }
    let old=util::load_settings();
    if old.game_dir!=s.game_dir {
        if super::launch::is_launching() || !super::launch::running_version().is_empty() || super::version::INSTALL_LOCK.try_lock().is_err() {
            return ApiResp::err(400,"游戏运行或安装期间无法切换游戏目录");
        }
        let mut paths=old.recent_game_dirs;
        let previous=util::game_dir().to_string_lossy().to_string();
        paths.retain(|p|!p.eq_ignore_ascii_case(&previous)&&!p.eq_ignore_ascii_case(&s.game_dir));
        paths.insert(0,previous);
        paths.truncate(10);
        s.recent_game_dirs=paths;
        s.selected_version.clear();
    }
    if s.memory_mb < 512 {
        s.memory_mb = 512;
    }
    to_resp(util::save_settings(&s).map(|_| s))
}

#[derive(serde::Serialize)]
pub struct DownloadEngineInfo {
    /// 设置里是否启用了 aria2
    pub aria2_enabled: bool,
    /// 是否找到了 aria2c.exe
    pub aria2_found: bool,
    /// 设置里填写的路径（可能为空）
    pub aria2_path: String,
    /// 实际检测到的 aria2c.exe（可能来自启动器目录）
    pub detected_path: String,
}

#[tauri::command]
pub fn get_download_engine_info() -> ApiResp<DownloadEngineInfo> {
    let s = util::load_settings();
    let detected = util::aria2_detect_path();
    ApiResp::ok(DownloadEngineInfo {
        aria2_enabled: s.aria2_enabled,
        aria2_found: detected.is_some(),
        aria2_path: s.aria2_path,
        detected_path: detected
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
    })
}

#[tauri::command]
pub fn get_game_dir() -> ApiResp<String> {
    ApiResp::ok(util::game_dir().to_string_lossy().to_string())
}

#[tauri::command]
pub fn get_launcher_dir() -> ApiResp<String> {
    ApiResp::ok(util::launcher_dir().to_string_lossy().to_string())
}

fn reveal(path: &PathBuf) -> AppResult<()> {
    if !path.exists() {
        util::ensure_dir(path)?;
    }
    Command::new("explorer")
        .arg(path.as_os_str())
        .spawn()
        .map(|_| ())
        .map_err(|e| crate::error::AppError::inner(format!("打开目录失败: {}", e)))
}

#[tauri::command]
pub fn open_path(path: String) -> ApiResp<()> {
    let p = PathBuf::from(path.trim());
    to_resp(reveal(&p))
}

#[tauri::command]
pub fn open_version_dir(version: String) -> ApiResp<()> {
    to_resp(super::library::owned_version_dir(&version).and_then(|dir| reveal(&dir)))
}

#[tauri::command]
pub fn open_mods_dir(version: String) -> ApiResp<()> {
    to_resp(super::library::runtime_folder(&version, "mods").and_then(|dir| reveal(&dir)))
}

/// 打开实例当前使用的游戏子目录。
#[tauri::command]
pub fn open_version_folder(version: String, folder: String) -> ApiResp<()> {
    let allowed = [
        "mods",
        "config",
        "saves",
        "resourcepacks",
        "shaderpacks",
        "schematics",
        "screenshots",
        "crash-reports",
        "logs",
    ];
    if !allowed.contains(&folder.as_str()) {
        return ApiResp::err(400, "不支持的目录类型");
    }
    to_resp(super::library::runtime_folder(&version, &folder).and_then(|dir| reveal(&dir)))
}

/// 拖拽导入 .litematic / .schematic 到游戏目录下的 schematics。
#[tauri::command]
pub fn import_schematic(path: String, version: String) -> ApiResp<String> {
    let r = (|| -> AppResult<String> {
        let src = PathBuf::from(path.trim());
        if !src.is_file() {
            return Err(crate::error::AppError::param("文件不存在"));
        }
        let ext = src
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        if !matches!(ext.as_str(), "litematic" | "litematica" | "schem" | "schematic" | "schematica" | "nbt") {
            return Err(crate::error::AppError::param("不支持的投影文件格式"));
        }
        let dir = super::library::writable_folder(&version, "schematics")?;
        util::ensure_dir(&dir)?;
        let name = src
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("schematic.litematica")
            .to_string();
        super::library::copy_new(&src, &dir.join(&name))?;
        Ok(name)
    })();
    to_resp(r)
}

/// 固定总时限。Minecraft 会持续广播，不能在每条消息后重置超时。
#[tauri::command]
pub async fn scan_lan_worlds() -> ApiResp<Vec<LanWorld>> {
    use crate::error::AppError;
    use std::net::Ipv4Addr;
    use tokio::time::{timeout_at, Instant};
    let r = async {
        let socket = UdpSocket::bind("0.0.0.0:4445").await
            .map_err(|e| AppError::inner(format!("无法监听局域网广播端口 4445，请关闭其他扫描窗口后重试：{e}")))?;
        socket
            .join_multicast_v4(Ipv4Addr::new(224, 0, 2, 60), Ipv4Addr::UNSPECIFIED)
            .map_err(|e| AppError::inner(format!("加入局域网广播组失败：{e}")))?;
        let deadline = Instant::now() + Duration::from_millis(1800);
        let mut out: Vec<LanWorld> = Vec::new();
        let mut buf = [0u8; 4096];
        while Instant::now() < deadline && out.len() < 128 {
            let Ok(packet) = timeout_at(deadline, socket.recv_from(&mut buf)).await else { break };
            let (n, addr) = packet.map_err(|e| AppError::api(format!("接收广播失败：{e}")))?;
            let text = String::from_utf8_lossy(&buf[..n]);
            let Some((name, ad)) = text.strip_prefix("[MOTD]").and_then(|s| s.split_once("[/MOTD][AD]")) else { continue };
            let Some(port) = ad.strip_suffix("[/AD]").and_then(|s| s.parse::<u16>().ok()).filter(|p| *p > 0) else { continue };
            let address = format!("{}:{}", addr.ip(), port);
            if !out.iter().any(|w| w.address == address) {
                out.push(LanWorld {
                    motd: name.chars().take(256).collect(),
                    address,
                    port,
                    last_seen: util::now_string(),
                });
            }
        }
        Ok::<_, AppError>(out)
    }.await;
    to_resp(r)
}

/// 初始化版本目录骨架（mods/config/saves/...）
#[tauri::command]
pub fn ensure_version_dirs(version: String) -> ApiResp<()> {
    let dirs = [
        "mods",
        "config",
        "saves",
        "resourcepacks",
        "shaderpacks",
        "schematics",
        "screenshots",
        "logs",
        "crash-reports",
    ];
    let result = (|| {
        for folder in dirs {
            let path = super::library::runtime_folder(&version, folder)?;
            util::ensure_dir(&path)?;
        }
        Ok(())
    })();
    to_resp(result)
}
