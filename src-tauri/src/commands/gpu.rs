//! 显卡检测与 GPU 渲染偏好。
//!
//! 启动器通过两种方式控制 GPU 使用：
//! 1. WebView2 启动参数（`--force_high_performance_gpu` / `--force_low_power_gpu`），
//!    影响整个启动器界面与投影预览，需要重启启动器生效。
//! 2. Windows 图形首选项注册表（`UserGpuPreferences`），作为系统级的辅助设置。
//!
//! 投影查看器的 WebGL 上下文还会根据同一偏好请求 high-performance / low-power。

use crate::error::{ApiResp, AppResult};
use crate::util;
use serde::Serialize;
use serde_json::Value;
use std::process::Command;

/// WebView2 读取的附加浏览器参数环境变量
const WEBVIEW2_ARGS: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
const HIGH_GPU: &str = "--force_high_performance_gpu";
const LOW_GPU: &str = "--force_low_power_gpu";
const GPU_REG_KEY: &str = r"HKCU\Software\Microsoft\DirectX\UserGpuPreferences";

#[derive(Debug, Clone, Serialize)]
pub struct GpuAdapter {
    pub name: String,
    pub vendor: String,
    /// discrete | integrated | other
    pub kind: String,
    pub memory_mb: u64,
    pub driver: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuStatus {
    /// 设置中保存的偏好：auto | discrete | integrated
    pub preference: String,
    /// 当前进程启动时实际生效的偏好
    pub active: String,
    pub adapters: Vec<GpuAdapter>,
    /// 切换后是否需要重启启动器才能让 WebView2 完全生效
    pub restart_required: bool,
    /// Windows 图形首选项是否写入成功
    pub registry_ok: bool,
    pub message: String,
}

fn normalize_preference(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | "auto" | "default" | "system" => Some("auto"),
        "discrete" | "high" | "high-performance" | "high_performance" | "独显" => {
            Some("discrete")
        }
        "integrated" | "low" | "low-power" | "low_power" | "核显" => Some("integrated"),
        _ => None,
    }
}

fn preference_flag(preference: &str) -> Option<&'static str> {
    match preference {
        "discrete" => Some(HIGH_GPU),
        "integrated" => Some(LOW_GPU),
        _ => None,
    }
}

/// 在 WebView2 创建前设置启动参数。
///
/// 只清理本启动器自己添加的两个标志，保留用户或系统已有的其他参数。
pub fn apply_webview2_gpu_env() {
    let preference = normalize_preference(&util::load_settings().gpu_preference).unwrap_or("auto");
    let flag = preference_flag(preference);
    let existing = std::env::var(WEBVIEW2_ARGS).unwrap_or_default();
    let cleaned = existing.replace(HIGH_GPU, "").replace(LOW_GPU, "");
    let cleaned = cleaned.trim();
    let next = match (cleaned.is_empty(), flag) {
        (true, None) => String::new(),
        (true, Some(f)) => f.to_string(),
        (false, None) => cleaned.to_string(),
        (false, Some(f)) => format!("{} {}", cleaned, f),
    };
    if next.is_empty() {
        std::env::remove_var(WEBVIEW2_ARGS);
    } else {
        std::env::set_var(WEBVIEW2_ARGS, &next);
    }
    let args_label = if next.is_empty() {
        "默认".to_string()
    } else {
        next
    };
    util::append_log(
        "INFO",
        &format!(
            "GPU 渲染偏好: {}（WebView2 参数: {}）",
            preference, args_label
        ),
    );
}

fn active_preference() -> String {
    let args = std::env::var(WEBVIEW2_ARGS).unwrap_or_default();
    if args.contains(HIGH_GPU) {
        "discrete".to_string()
    } else if args.contains(LOW_GPU) {
        "integrated".to_string()
    } else {
        "auto".to_string()
    }
}

fn run_quiet(command: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(command);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let output = cmd.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn vendor_of(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.contains("nvidia")
        || lower.contains("geforce")
        || lower.contains("quadro")
        || lower.contains("rtx")
        || lower.contains("gtx")
    {
        "NVIDIA"
    } else if lower.contains("amd") || lower.contains("radeon") || lower.contains("ati ") {
        "AMD"
    } else if lower.contains("intel") {
        "Intel"
    } else if lower.contains("apple") {
        "Apple"
    } else {
        "其他"
    }
}

/// 根据型号与显存判断独显/核显。
fn classify(name: &str, memory_mb: u64) -> &'static str {
    let lower = name.to_ascii_lowercase();
    let compact = lower
        .replace("(tm)", "")
        .replace("(r)", "")
        .replace("  ", " ");
    let vendor = vendor_of(name);
    match vendor {
        // NVIDIA 桌面与移动显卡均为独立显卡
        "NVIDIA" => "discrete",
        "Intel" => {
            // Intel Arc A/B 系列为独显；Core Ultra 的 "Arc Graphics" 为核显
            if (compact.contains("arc a")
                || compact.contains("arc b")
                || compact.contains("arc pro"))
                && !compact.contains("arc graphics")
            {
                "discrete"
            } else {
                "integrated"
            }
        }
        "AMD" => {
            if compact.contains("rx ")
                || compact.contains("rx-")
                || compact.contains("radeon pro")
                || compact.contains("firepro")
                || compact.contains("instinct")
            {
                "discrete"
            } else if compact.contains("graphics")
                || compact.contains("vega")
                || compact.contains("780m")
            {
                "integrated"
            } else if memory_mb >= 4096 {
                "discrete"
            } else {
                "integrated"
            }
        }
        "Apple" => "integrated",
        _ => {
            if memory_mb >= 4096 {
                "discrete"
            } else {
                "other"
            }
        }
    }
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "discrete" => "独立显卡",
        "integrated" => "集成显卡",
        _ => "显示适配器",
    }
}

fn make_adapter(name: &str, memory_mb: u64, driver: String) -> Option<GpuAdapter> {
    let name = name.trim();
    if name.is_empty()
        || name.contains("Microsoft Basic")
        || name.contains("Remote Display")
        || name.contains("Basic Display")
    {
        return None;
    }
    let kind = classify(name, memory_mb);
    Some(GpuAdapter {
        name: name.to_string(),
        vendor: vendor_of(name).to_string(),
        kind: kind.to_string(),
        memory_mb,
        driver,
        detail: kind_label(kind).to_string(),
    })
}

fn parse_memory(value: Option<&Value>) -> u64 {
    let raw = value
        .and_then(|v| {
            if let Some(n) = v.as_u64() {
                Some(n)
            } else {
                v.as_str().and_then(|s| s.trim().parse::<u64>().ok())
            }
        })
        .unwrap_or(0);
    raw / 1024 / 1024
}

fn detect_with_cim() -> Vec<GpuAdapter> {
    let script = "Get-CimInstance Win32_VideoController | Where-Object { $_.Name -notmatch 'Basic|Remote|Microsoft' } | Select-Object Name,AdapterRAM,DriverVersion | ConvertTo-Json -Compress";
    let Some(text) = run_quiet(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    ) else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let items: Vec<&Value> = if let Some(arr) = value.as_array() {
        arr.iter().collect()
    } else {
        vec![&value]
    };
    let mut out = Vec::new();
    for item in items {
        let name = item.get("Name").and_then(|v| v.as_str()).unwrap_or("");
        let mem = parse_memory(item.get("AdapterRAM"));
        let driver = item
            .get("DriverVersion")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if let Some(adapter) = make_adapter(name, mem, driver) {
            out.push(adapter);
        }
    }
    out
}

fn detect_with_wmic() -> Vec<GpuAdapter> {
    let Some(text) = run_quiet(
        "wmic",
        &[
            "path",
            "win32_VideoController",
            "get",
            "Name,AdapterRAM,DriverVersion",
            "/format:csv",
        ],
    ) else {
        return Vec::new();
    };
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let Some(header) = lines.next() else {
        return Vec::new();
    };
    let cols: Vec<&str> = header.split(',').map(|s| s.trim()).collect();
    let name_idx = cols.iter().position(|c| c.eq_ignore_ascii_case("Name"));
    let mem_idx = cols
        .iter()
        .position(|c| c.eq_ignore_ascii_case("AdapterRAM"));
    let driver_idx = cols
        .iter()
        .position(|c| c.eq_ignore_ascii_case("DriverVersion"));
    let mut out = Vec::new();
    for line in lines {
        let cells: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
        let Some(name) = name_idx.and_then(|i| cells.get(i)).copied() else {
            continue;
        };
        let mem = mem_idx
            .and_then(|i| cells.get(i))
            .and_then(|v| v.parse::<u64>().ok())
            .map(|b| b / 1024 / 1024)
            .unwrap_or(0);
        let driver = driver_idx
            .and_then(|i| cells.get(i))
            .unwrap_or(&"")
            .to_string();
        if let Some(adapter) = make_adapter(name, mem, driver) {
            out.push(adapter);
        }
    }
    out
}

fn detect_adapters() -> Vec<GpuAdapter> {
    let mut adapters = detect_with_cim();
    if adapters.is_empty() {
        adapters = detect_with_wmic();
    }
    // nvidia-smi 能补齐 CIM 未列出的 NVIDIA 显卡
    if !adapters.iter().any(|a| a.vendor == "NVIDIA") {
        if let Some(text) = run_quiet(
            "nvidia-smi",
            &[
                "--query-gpu=name,memory.total,driver_version",
                "--format=csv,noheader,nounits",
            ],
        ) {
            if let Some(line) = text.lines().find(|l| !l.trim().is_empty()) {
                let mut parts = line.splitn(3, ',');
                let name = parts.next().unwrap_or("NVIDIA GPU").trim();
                let mem = parts
                    .next()
                    .and_then(|v| v.trim().parse::<f64>().ok())
                    .map(|v| v.round() as u64)
                    .unwrap_or(0);
                let driver = parts.next().unwrap_or("").trim().to_string();
                if let Some(adapter) = make_adapter(name, mem, driver) {
                    adapters.push(adapter);
                }
            }
        }
    }
    // 去重并保持顺序
    let mut out: Vec<GpuAdapter> = Vec::new();
    for adapter in adapters {
        if !out
            .iter()
            .any(|a| a.name.eq_ignore_ascii_case(&adapter.name))
        {
            out.push(adapter);
        }
    }
    out
}

fn write_registry(preference: &str) -> AppResult<bool> {
    #[cfg(not(windows))]
    {
        let _ = preference;
        return Ok(false);
    }
    #[cfg(windows)]
    {
        let exe = std::env::current_exe()
            .map_err(|e| crate::error::AppError::inner(format!("读取启动器路径失败: {}", e)))?;
        let exe = exe.to_string_lossy().to_string();
        let mut cmd = Command::new("reg");
        let exe = exe.as_str();
        if preference == "auto" {
            cmd.args(["delete", GPU_REG_KEY, "/v", exe, "/f"]);
        } else {
            let value = if preference == "integrated" {
                "GpuPreference=1;"
            } else {
                "GpuPreference=2;"
            };
            cmd.args([
                "add",
                GPU_REG_KEY,
                "/v",
                exe,
                "/t",
                "REG_SZ",
                "/d",
                value,
                "/f",
            ]);
        }
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        let output = cmd.output().map_err(|e| {
            crate::error::AppError::inner(format!("写入 Windows 图形首选项失败: {}", e))
        })?;
        // 自动模式：删除本程序的首选项；没有写过值时 reg 会返回非零，同样视为成功
        if preference == "auto" {
            return Ok(false);
        }
        if output.status.success() {
            return Ok(true);
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(crate::error::AppError::inner(format!(
            "写入 Windows 图形首选项失败: {}",
            stderr.trim()
        )))
    }
}

/// 查询当前 exe 是否已有 Windows 图形首选项。
fn registry_written() -> bool {
    #[cfg(not(windows))]
    {
        false
    }
    #[cfg(windows)]
    {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let exe = exe.to_string_lossy();
        let mut cmd = Command::new("reg");
        cmd.args(["query", GPU_REG_KEY, "/v", exe.as_ref()]);
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        cmd.output().map(|o| o.status.success()).unwrap_or(false)
    }
}

fn build_status(preference: &str, registry_ok: Option<bool>) -> GpuStatus {
    let adapters = detect_adapters();
    let active = active_preference();
    let restart_required = active != preference;
    let has_discrete = adapters.iter().any(|a| a.kind == "discrete");
    let has_integrated = adapters.iter().any(|a| a.kind == "integrated");

    let mut message = if adapters.is_empty() {
        "未检测到可用的显示适配器，WebView2 将使用系统默认 GPU。".to_string()
    } else {
        format!(
            "检测到 {} 个显示适配器：{} 个独显 / {} 个核显。",
            adapters.len(),
            adapters.iter().filter(|a| a.kind == "discrete").count(),
            adapters.iter().filter(|a| a.kind == "integrated").count()
        )
    };
    if preference == "discrete" && !has_discrete {
        message.push_str(" 未检测到独立显卡，独显模式会回退到系统可用 GPU。");
    }
    if preference == "integrated" && !has_integrated {
        message.push_str(" 未检测到集成显卡，核显模式会回退到系统可用 GPU。");
    }
    if restart_required {
        message.push_str(" 切换显卡后请重启启动器，WebView2 界面才会完全使用新 GPU。");
    }

    GpuStatus {
        preference: preference.to_string(),
        active,
        adapters,
        restart_required,
        registry_ok: registry_ok.unwrap_or(false),
        message,
    }
}

#[tauri::command]
pub async fn get_gpu_status() -> ApiResp<GpuStatus> {
    let preference = normalize_preference(&util::load_settings().gpu_preference)
        .unwrap_or("auto")
        .to_string();
    match tokio::task::spawn_blocking(move || {
        let registry_ok = registry_written();
        build_status(&preference, Some(registry_ok))
    })
    .await
    {
        Ok(status) => ApiResp::ok(status),
        Err(e) => ApiResp::err(500, format!("显卡检测失败: {}", e)),
    }
}

/// 保存 GPU 偏好、写入 Windows 图形首选项，并返回检测结果。
/// WebView2 的启动参数在下次启动时由 `apply_webview2_gpu_env` 注入。
#[tauri::command]
pub async fn apply_gpu_rendering(preference: String) -> ApiResp<GpuStatus> {
    let Some(pref) = normalize_preference(&preference) else {
        return ApiResp::err(400, "不支持的 GPU 渲染偏好");
    };
    let result = tokio::task::spawn_blocking(move || -> AppResult<GpuStatus> {
        let mut settings = util::load_settings();
        settings.gpu_preference = pref.to_string();
        util::save_settings(&settings)?;
        let (registry_ok, registry_error) = match write_registry(pref) {
            Ok(v) => (v, false),
            Err(_) => (false, true),
        };
        util::append_log(
            "INFO",
            &format!(
                "已应用 GPU 渲染偏好: {}（注册表: {}）",
                pref,
                if registry_ok { "成功" } else { "未写入" }
            ),
        );
        let mut status = build_status(pref, Some(registry_ok));
        if registry_error {
            status
                .message
                .push_str(" Windows 图形首选项写入失败，但启动器自身的 GPU 参数仍会生效。");
        }
        Ok(status)
    })
    .await;
    match result {
        Ok(Ok(status)) => ApiResp::ok(status),
        Ok(Err(e)) => ApiResp::err(e.code, e.msg),
        Err(e) => ApiResp::err(500, format!("应用 GPU 设置失败: {}", e)),
    }
}
