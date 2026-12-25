//! User-exported launch scripts only carry the local instance key.
//! Accounts and launch arguments stay inside XML, including after an update.
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::util;
use std::{
    fs,
    io::Write,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

fn key(name: &str) -> String {
    let location = util::version_dir(name).to_string_lossy().to_lowercase();
    format!("{:x}", md5::compute(location.as_bytes()))
}

fn script(executable: &str, instance: &str) -> AppResult<String> {
    if executable.contains('"')
        || executable.chars().any(char::is_control)
        || instance.len() != 32
        || !instance.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err(AppError::param("无法使用此启动器路径或版本"));
    }
    let executable = executable.replace('%', "%%");
    Ok(format!("@echo off\r\nsetlocal DisableDelayedExpansion\r\nchcp 65001 >nul\r\nstart \"\" \"{executable}\" --xml-instance {instance}\r\n"))
}

#[tauri::command]
pub fn export_launch_script(version: String, directory: String) -> ApiResp<String> {
    to_resp((|| {
        super::version::check_name(&version)?;
        let path = Path::new(&directory);
        if !path.is_absolute()
            || !path.is_dir()
            || !util::version_dir(&version)
                .join(format!("{version}.json"))
                .is_file()
        {
            return Err(AppError::param("请选择已安装的版本和现有目录"));
        }
        let body = script(&std::env::current_exe()?.to_string_lossy(), &key(&version))?;
        let dest = path.join(format!("XML - {version}.cmd"));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&dest)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    AppError::param("已存在同名启动脚本，请先重命名或更换保存目录")
                } else {
                    e.into()
                }
            })?;
        file.write_all(body.as_bytes())?;
        Ok(dest.to_string_lossy().into_owned())
    })())
}

#[tauri::command]
pub fn requested_instance() -> ApiResp<String> {
    static CONSUMED: AtomicBool = AtomicBool::new(false);
    if CONSUMED.swap(true, Ordering::Relaxed) {
        return ApiResp::empty();
    }
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--xml-instance")) {
        return ApiResp::empty();
    }
    let Some(instance) = args.next().and_then(|s| s.into_string().ok()) else {
        return ApiResp::empty();
    };
    to_resp((|| {
        let version = super::version::local_versions()?
            .into_iter()
            .find(|v| key(&v.name) == instance)
            .ok_or_else(|| AppError::param("脚本对应的游戏版本已移动或更名，请重新导出启动脚本"))?;
        Ok(version.name)
    })())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn script_only_contains_escaped_executable_and_local_id() {
        let text = script(r"D:\我的游戏\100% & !\XML.exe", &"ab".repeat(16)).unwrap();
        assert!(text.contains(r#"start "" "D:\我的游戏\100%% & !\XML.exe" --xml-instance "#));
        assert!(script("wrong\npath", &"ab".repeat(16)).is_err());
        assert!(script("XML.exe", "bad instance").is_err());
    }
}
