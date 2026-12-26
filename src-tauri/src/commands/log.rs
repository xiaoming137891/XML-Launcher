//! 日志读取与清理
use crate::error::{to_resp, ApiResp, AppResult};
use crate::models::LogLine;
use crate::util;
use std::fs;
use std::path::PathBuf;

fn parse_line(line: &str) -> LogLine {
    // 形如 [2026-10-31 12:00:00] [INFO] xxx
    let mut level = "INFO".to_string();
    let mut time = String::new();
    let mut text = line.to_string();

    if let Some(rest) = line.strip_prefix('[') {
        if let Some(idx) = rest.find(']') {
            time = rest[..idx].to_string();
            let after = rest[idx + 1..].trim_start();
            if let Some(r2) = after.strip_prefix('[') {
                if let Some(i2) = r2.find(']') {
                    level = r2[..i2].to_string();
                    text = r2[i2 + 1..].trim().to_string();
                }
            }
        }
    }

    if level.is_empty() {
        level = "INFO".to_string();
    }
    LogLine { time, level, text }
}

#[tauri::command]
pub fn read_logs(kind: String, lines: usize, version: Option<String>) -> ApiResp<Vec<LogLine>> {
    let max = if lines == 0 { 800 } else { lines.min(5000) };
    let (date, _) = util::now_pair();
    let ver = version.unwrap_or_default();
    if !ver.trim().is_empty() {
        if let Err(err) = super::version::check_name(ver.trim()) {
            return ApiResp::err(err.code, err.msg);
        }
    }
    let game_log = if ver.trim().is_empty() {
        util::game_dir().join("logs").join("latest.log")
    } else {
        super::profile::instance_game_dir(ver.trim()).join("logs").join("latest.log")
    };
    let path: PathBuf = match kind.as_str() {
        "game" => game_log,
        "network" => util::log_dir().join(format!("network-{}.log", date)),
        "launcher" => util::log_dir().join(format!("launcher-{}.log", date)),
        _ => {
            let p = util::log_dir().join(format!("launcher-{}.log", date));
            if p.exists() {
                p
            } else {
                game_log
            }
        }
    };
    let raw = util::tail_lines(&path, max);
    let mut out: Vec<LogLine> = raw.iter().map(|l| parse_line(l)).collect();
    if out.is_empty() {
        out.push(LogLine {
            time: util::now_string(),
            level: "INFO".to_string(),
            text: format!("暂无日志内容（{}）", path.to_string_lossy()),
        });
    }
    ApiResp::ok(out)
}

#[tauri::command]
pub fn list_log_files() -> ApiResp<Vec<String>> {
    let dir = util::log_dir();
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            if let Some(name) = e.file_name().to_str() {
                if name.ends_with(".log") {
                    out.push(name.to_string());
                }
            }
        }
    }
    out.sort();
    out.reverse();
    ApiResp::ok(out)
}

fn clear_dir_logs(dir: &PathBuf) -> AppResult<()> {
    if !dir.exists() {
        return Ok(());
    }
    for e in fs::read_dir(dir)?.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) == Some("log") {
            let _ = fs::remove_file(p);
        }
    }
    Ok(())
}

#[tauri::command]
pub fn clear_logs() -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        clear_dir_logs(&util::log_dir())?;
        clear_dir_logs(&util::game_dir().join("logs"))?;
        Ok(())
    })();
    to_resp(r)
}

#[tauri::command]
pub fn get_crash_reports(version: String) -> ApiResp<Vec<String>> {
    if let Err(err) = super::version::check_name(&version) {
        return ApiResp::err(err.code, err.msg);
    }
    let dir = super::profile::instance_game_dir(&version).join("crash-reports");
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            out.push(e.path().to_string_lossy().to_string());
        }
    }
    out.sort();
    ApiResp::ok(out)
}

#[tauri::command]
pub fn read_crash_report(path: String) -> ApiResp<String> {
    match fs::read_to_string(&path) {
        Ok(t) => {
            let lines: Vec<&str> = t.lines().collect();
            let start = lines.len().saturating_sub(300);
            ApiResp::ok(lines[start..].join("\n"))
        }
        Err(e) => ApiResp::err(500, format!("读取崩溃报告失败: {}", e)),
    }
}
