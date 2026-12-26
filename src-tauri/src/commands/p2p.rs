//! P2P 联机与文件传输
//!
//! 使用 iroh 处理 QUIC 连接、NAT 打洞和中继，iroh-blobs 校验文件完整性。
//! 游戏资源下载和启动器更新均独立于此节点。
//!
//! 文件传输模型：
//! - 发送端把一个文件加入本地 blob 存储，得到分享码（ticket + 文件名 + 大小）。
//! - 接收端粘贴分享码，通过 iroh 从发送端拉取文件，保存到
//!   `PCLLauncherData/p2p/downloads/`，不会自动执行。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use if_addrs::{get_if_addrs, IfAddr};
use iroh::{endpoint::presets, protocol::Router, Endpoint, SecretKey};
use iroh_blobs::{store::fs::FsStore, ticket::BlobTicket, BlobsProtocol};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::util;

mod minecraft;
pub mod room;

// ---------------- 常量 ----------------

/// 默认游戏端口仅用于界面提示，实际端口以游戏内局域网开放为准。
const DEFAULT_PORT: u16 = 25565;

// ---------------- 虚拟网卡 ----------------

#[derive(Debug, Clone, Serialize)]
pub struct AdapterInfo {
    pub name: String,
    pub ip: String,
    pub is_virtual: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct P2pInfo {
    /// 所有非环回 IPv4 网卡
    pub adapters: Vec<AdapterInfo>,
    /// 当前选中的虚拟网卡
    pub selected_adapter: Option<AdapterInfo>,
    /// 检测到多个虚拟网卡且尚未选择
    pub needs_selection: bool,
    /// 没有检测到虚拟网卡
    pub needs_install: bool,
    /// 旧版 UI 兼容字段
    pub virtual_ip: String,
    pub virtual_adapter: String,
    pub lan_ip: String,
    pub preferred_ip: String,
    pub kind: String,
    pub hostname: String,
    pub port: u16,
    // P2P 节点状态
    pub node_running: bool,
    pub node_id: String,
    pub download_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct P2pStatus {
    pub running: bool,
    pub node_id: String,
    pub download_dir: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ShareInfo {
    /// iroh 原始 ticket
    pub ticket: String,
    /// 方便复制粘贴的分享码（base64 JSON：ticket + 文件名 + 大小）
    pub code: String,
    pub name: String,
    pub size: u64,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadInfo {
    pub path: String,
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ShareCode {
    ticket: String,
    name: String,
    size: u64,
}

/// 网卡名称里出现这些关键字时视为虚拟局域网网卡。
const VIRTUAL_HINTS: &[&str] = &[
    "zerotier",
    "radmin",
    "hamachi",
    "tailscale",
    "wireguard",
    "openvpn",
    "softether",
    "tap",
    "tun",
    "vpn",
    "蓝盾",
    "blueshield",
];

fn scan_adapters() -> Vec<AdapterInfo> {
    let mut out = Vec::new();
    if let Ok(adapters) = get_if_addrs() {
        for adapter in adapters {
            let IfAddr::V4(v4) = adapter.addr else {
                continue;
            };
            let ip = v4.ip;
            if ip.is_loopback() || ip.is_link_local() {
                continue;
            }
            let lower = adapter.name.to_lowercase();
            let is_virtual = VIRTUAL_HINTS.iter().any(|k| lower.contains(k));
            out.push(AdapterInfo {
                name: adapter.name,
                ip: ip.to_string(),
                is_virtual,
            });
        }
    }
    // 虚拟网卡排前面，方便用户选择
    out.sort_by(|a, b| b.is_virtual.cmp(&a.is_virtual).then(a.name.cmp(&b.name)));
    out
}

fn primary_lan_ip() -> String {
    if let Ok(adapters) = get_if_addrs() {
        for adapter in adapters {
            if let IfAddr::V4(v4) = adapter.addr {
                if !v4.ip.is_loopback() && !v4.ip.is_link_local() && v4.ip.is_private() {
                    return v4.ip.to_string();
                }
            }
        }
    }
    String::new()
}

fn build_p2p_info(adapters: Vec<AdapterInfo>, settings: &crate::models::Settings) -> P2pInfo {
    let virtuals: Vec<AdapterInfo> = adapters.iter().filter(|a| a.is_virtual).cloned().collect();
    let selected = if settings.p2p_adapter.trim().is_empty() {
        if virtuals.len() == 1 {
            Some(virtuals[0].clone())
        } else {
            None
        }
    } else {
        adapters
            .iter()
            .find(|a| a.name == settings.p2p_adapter || a.ip == settings.p2p_adapter)
            .cloned()
            .or_else(|| {
                if virtuals.len() == 1 {
                    Some(virtuals[0].clone())
                } else {
                    None
                }
            })
    };
    let lan_ip = adapters
        .iter()
        .find(|a| !a.is_virtual && !a.ip.is_empty())
        .map(|a| a.ip.clone())
        .unwrap_or_else(primary_lan_ip);
    let virtual_ip = selected
        .as_ref()
        .filter(|a| a.is_virtual)
        .map(|a| a.ip.clone())
        .or_else(|| virtuals.first().map(|a| a.ip.clone()))
        .unwrap_or_default();
    let virtual_adapter = selected
        .as_ref()
        .filter(|a| a.is_virtual)
        .map(|a| a.name.clone())
        .or_else(|| virtuals.first().map(|a| a.name.clone()))
        .unwrap_or_default();
    let preferred_ip = if !virtual_ip.is_empty() {
        virtual_ip.clone()
    } else if !lan_ip.is_empty() {
        lan_ip.clone()
    } else {
        String::new()
    };
    let kind = if !virtual_ip.is_empty() {
        "virtual"
    } else if !lan_ip.is_empty() {
        "lan"
    } else {
        "none"
    };
    let needs_selection = selected.is_none() && virtuals.len() > 1;
    let needs_install = virtuals.is_empty();

    P2pInfo {
        adapters,
        selected_adapter: selected,
        needs_selection,
        needs_install,
        virtual_ip,
        virtual_adapter,
        lan_ip,
        preferred_ip,
        kind: kind.to_string(),
        hostname: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Unknown".to_string()),
        port: DEFAULT_PORT,
        node_running: false,
        node_id: String::new(),
        download_dir: util::launcher_dir()
            .join("p2p")
            .join("downloads")
            .to_string_lossy()
            .to_string(),
    }
}

// ---------------- iroh 运行时 ----------------

struct P2pRuntime {
    endpoint: Endpoint,
    store: FsStore,
    router: Router,
    rooms: room::Rooms,
}

static RUNTIME: OnceLock<Mutex<Option<P2pRuntime>>> = OnceLock::new();

fn runtime() -> &'static Mutex<Option<P2pRuntime>> {
    RUNTIME.get_or_init(|| Mutex::new(None))
}

fn p2p_dir() -> PathBuf {
    util::launcher_dir().join("p2p")
}

fn downloads_dir() -> PathBuf {
    p2p_dir().join("downloads")
}

fn load_or_create_secret(path: &Path) -> AppResult<SecretKey> {
    if let Ok(bytes) = fs::read(path) {
        if bytes.len() == 32 {
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&bytes);
            return Ok(SecretKey::from_bytes(&arr));
        }
    }
    let secret = SecretKey::generate();
    if let Some(parent) = path.parent() {
        util::ensure_dir(parent)?;
    }
    fs::write(path, secret.to_bytes())?;
    Ok(secret)
}

async fn ensure_started() -> AppResult<()> {
    // P2P 总开关：关闭后所有 P2P 命令都拒绝启动节点
    if !util::load_settings().p2p_enabled {
        return Err(AppError::param("P2P 功能已在设置中关闭"));
    }

    let mut guard = runtime().lock().await;
    if guard.is_some() {
        return Ok(());
    }

    let dir = p2p_dir();
    util::ensure_dir(&dir)?;
    util::ensure_dir(&downloads_dir())?;
    let secret = load_or_create_secret(&dir.join("secret.key"))?;

    let store = FsStore::load(dir.join("store"))
        .await
        .map_err(|e| AppError::inner(format!("P2P 存储初始化失败: {}", e)))?;

    let endpoint = Endpoint::builder(presets::N0)
        .path_selector(std::sync::Arc::new(room::LowestLatency))
        .secret_key(secret)
        .bind()
        .await
        .map_err(|e| AppError::api(format!("P2P 节点启动失败: {}", e)))?;

    let blobs = BlobsProtocol::new(&store, None);
    let rooms = room::Rooms::default();
    let router = Router::builder(endpoint.clone())
        .accept(iroh_blobs::ALPN, blobs)
        .accept(room::ALPN, rooms.clone())
        .spawn();

    util::append_log(
        "INFO",
        &format!("P2P 节点已启动: {}", endpoint.id().to_string()),
    );
    *guard = Some(P2pRuntime {
        endpoint,
        store,
        router,
        rooms,
    });
    Ok(())
}

async fn runtime_status() -> P2pStatus {
    let guard = runtime().lock().await;
    if let Some(rt) = guard.as_ref() {
        P2pStatus {
            running: true,
            node_id: rt.endpoint.id().to_string(),
            download_dir: downloads_dir().to_string_lossy().to_string(),
        }
    } else {
        P2pStatus {
            running: false,
            node_id: String::new(),
            download_dir: downloads_dir().to_string_lossy().to_string(),
        }
    }
}

#[tauri::command]
pub async fn p2p_status() -> ApiResp<P2pStatus> {
    ApiResp::ok(runtime_status().await)
}

/// 启动 P2P 节点（可重复调用）
#[tauri::command]
pub async fn p2p_start() -> ApiResp<P2pStatus> {
    let r = async {
        ensure_started().await?;
        Ok::<P2pStatus, AppError>(runtime_status().await)
    }
    .await;
    to_resp(r)
}

/// 停止 P2P 节点
#[tauri::command]
pub async fn p2p_stop() -> ApiResp<()> {
    let mut guard = runtime().lock().await;
    if let Some(rt) = guard.take() {
        rt.rooms.stop().await;
        let _ = rt.router.shutdown().await;
        util::append_log("INFO", "P2P 节点已停止");
    }
    ApiResp::ok(())
}

/// 获取网卡列表和 P2P 地址信息
#[tauri::command]
pub async fn get_p2p_info() -> ApiResp<P2pInfo> {
    let settings = util::load_settings();
    let adapters = scan_adapters();
    let mut info = build_p2p_info(adapters, &settings);
    let status = runtime_status().await;
    info.node_running = status.running;
    info.node_id = status.node_id;
    info.download_dir = status.download_dir;
    ApiResp::ok(info)
}

/// 保存用户选择的虚拟网卡
#[tauri::command]
pub fn set_p2p_adapter(adapter: String) -> ApiResp<()> {
    let mut settings = util::load_settings();
    settings.p2p_adapter = adapter.trim().to_string();
    to_resp(util::save_settings(&settings))
}

/// 单独返回全部网卡，供设置页/调试使用
#[tauri::command]
pub fn list_virtual_adapters() -> ApiResp<Vec<AdapterInfo>> {
    ApiResp::ok(scan_adapters())
}

// ---------------- 文件传输 ----------------

// 传输可以持续数分钟。只复制句柄，避免传输期间阻塞关闭房间或停止节点。
async fn transfer_handles() -> AppResult<(FsStore, Endpoint)> {
    let guard = runtime().lock().await;
    let rt = guard
        .as_ref()
        .ok_or_else(|| AppError::inner("P2P 节点未启动"))?;
    Ok((rt.store.clone(), rt.endpoint.clone()))
}

static EXPORT_LOCK: Mutex<()> = Mutex::const_new(());

fn safe_filename(name: &str, fallback: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(fallback);
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(120).collect()
    }
}

fn unique_path(dir: &Path, name: &str) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(name);
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    for i in 1..1000 {
        let n = if ext.is_empty() {
            format!("{} ({})", stem, i)
        } else {
            format!("{} ({}).{}", stem, i, ext)
        };
        let p = dir.join(n);
        if !p.exists() {
            return p;
        }
    }
    dir.join(format!("{}.download", stem))
}

/// 分享一个文件，返回分享码
#[tauri::command]
pub async fn p2p_share_file(path: String) -> ApiResp<ShareInfo> {
    let r = async {
        ensure_started().await?;
        let abs = std::path::absolute(path.trim())
            .map_err(|e| AppError::param(format!("文件路径无效: {}", e)))?;
        if !abs.is_file() {
            return Err(AppError::param("请选择一个存在的文件"));
        }
        let size = fs::metadata(&abs)?.len();
        let name = abs
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_string();

        let (ticket, hash) = {
            let (store, endpoint) = transfer_handles().await?;
            let _ = tokio::time::timeout(Duration::from_secs(10), endpoint.online()).await;
            let tag = store
                .blobs()
                .add_path(abs)
                .await
                .map_err(|e| AppError::inner(format!("文件加入 P2P 存储失败: {}", e)))?;
            let ticket = BlobTicket::new(endpoint.addr(), tag.hash, tag.format);
            (ticket, tag.hash)
        };

        let share = ShareCode {
            ticket: ticket.to_string(),
            name: name.clone(),
            size,
        };
        let json = serde_json::to_vec(&share)?;
        let code = STANDARD.encode(json);
        Ok::<ShareInfo, AppError>(ShareInfo {
            ticket: ticket.to_string(),
            code,
            name,
            size,
            hash: hash.to_string(),
        })
    }
    .await;
    to_resp(r)
}

fn parse_share_code(input: &str) -> AppResult<(BlobTicket, String)> {
    // 去掉粘贴时可能带上的换行和空格
    let text: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if text.is_empty() {
        return Err(AppError::param("请粘贴分享码"));
    }
    if let Ok(bytes) = STANDARD.decode(&text) {
        if let Ok(share) = serde_json::from_slice::<ShareCode>(&bytes) {
            let ticket: BlobTicket = share
                .ticket
                .parse()
                .map_err(|_| AppError::param("分享码中的 ticket 无效"))?;
            return Ok((ticket, safe_filename(&share.name, "received-file")));
        }
    }
    // 兼容直接粘贴原始 ticket
    let ticket: BlobTicket = text
        .parse()
        .map_err(|_| AppError::param("分享码格式不正确"))?;
    let name = format!("received-{}.bin", ticket.hash());
    Ok((ticket, name))
}

/// 接收分享码中的文件，保存到 P2P 下载目录
#[tauri::command]
pub async fn p2p_receive_file(code: String) -> ApiResp<DownloadInfo> {
    let r = async {
        let (ticket, name) = parse_share_code(&code)?;
        ensure_started().await?;
        let dest = {
            let (store, endpoint) = transfer_handles().await?;
            store
                .downloader(&endpoint)
                .download(ticket.hash(), Some(ticket.addr().id))
                .await
                .map_err(|e| AppError::api(format!("P2P 文件下载失败: {}", e)))?;
            let _export = EXPORT_LOCK.lock().await;
            util::ensure_dir(&downloads_dir())?;
            let dest = unique_path(&downloads_dir(), &name);
            store
                .blobs()
                .export(ticket.hash(), dest.clone())
                .await
                .map_err(|e| AppError::inner(format!("文件导出失败: {}", e)))?;
            dest
        };
        let size = fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
        let name = dest
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("received-file")
            .to_string();
        util::append_log(
            "INFO",
            &format!(
                "P2P 文件接收完成: {} ({} bytes)",
                dest.to_string_lossy(),
                size
            ),
        );
        Ok::<DownloadInfo, AppError>(DownloadInfo {
            path: dest.to_string_lossy().to_string(),
            name,
            size,
        })
    }
    .await;
    to_resp(r)
}

/// 打开 P2P 下载目录
#[tauri::command]
pub fn p2p_open_downloads() -> ApiResp<()> {
    let dir = downloads_dir();
    let r = (|| -> AppResult<()> {
        util::ensure_dir(&dir)?;
        Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| AppError::inner(format!("打开目录失败: {}", e)))?;
        Ok(())
    })();
    to_resp(r)
}
