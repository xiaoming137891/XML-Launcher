//! Replace the portable executable only after Windows releases the running image.
use crate::error::{AppError, AppResult};
use std::path::Path;

#[cfg(not(windows))]
pub(super) fn start(_staged: &Path, _sha256: &str) -> AppResult<()> {
    Err(AppError::param("绿色版自动替换仅支持 Windows"))
}

#[cfg(windows)]
pub(super) fn start(staged: &Path, sha256: &str) -> AppResult<()> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::{
        ffi::OsString,
        io::{BufRead, BufReader, Write},
        os::windows::{ffi::OsStringExt, process::CommandExt},
        path::PathBuf,
        process::{Command, Stdio},
        sync::mpsc,
        time::Duration,
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    let target = std::env::current_exe()?;
    if !staged.is_absolute()
        || staged.parent() != target.parent()
        || staged == target
        || !staged.symlink_metadata()?.is_file()
        || sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(AppError::param("更新文件路径或 SHA-256 无效"));
    }

    // Resolve the trusted system binary without consulting PATH, cwd or SystemRoot.
    #[link(name = "kernel32")]
    extern "system" {
        fn GetSystemDirectoryW(buffer: *mut u16, capacity: u32) -> u32;
    }
    let mut system = [0u16; 32768];
    // SAFETY: the buffer is writable for the specified number of UTF-16 code units.
    let len = unsafe { GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32) } as usize;
    if len == 0 || len >= system.len() {
        return Err(AppError::inner("无法定位 Windows 系统目录"));
    }
    let system = PathBuf::from(OsString::from_wide(&system[..len]));
    let script: Vec<u8> = include_str!("install.ps1")
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut helper = Command::new(system.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .current_dir(system)
        .creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-EncodedCommand",
        ])
        .arg(STANDARD.encode(script))
        .env("PCL_UPDATE_PARENT", std::process::id().to_string())
        .env("PCL_UPDATE_TARGET", &target)
        .env("PCL_UPDATE_STAGED", staged)
        .env("PCL_UPDATE_SHA256", sha256)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| AppError::inner(format!("无法启动 Windows 更新助手：{e}")))?;

    // The helper pins the parent process and validates the staged file before READY.
    // It must also receive GO, so a timeout or parent crash here cancels the update.
    let handshake = (|| -> AppResult<()> {
        let stdout = helper
            .stdout
            .take()
            .ok_or_else(|| AppError::inner("更新助手通信失败"))?;
        let (send, receive) = mpsc::channel();
        std::thread::Builder::new().spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(stdout).read_line(&mut line);
            let _ = send.send(line);
        })?;
        let response = receive
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| AppError::inner("等待更新助手超时，当前版本未更改"))?;
        if response.trim() != "READY" {
            let detail = response
                .trim()
                .strip_prefix("ERROR ")
                .and_then(|s| STANDARD.decode(s).ok())
                .and_then(|s| String::from_utf8(s).ok())
                .unwrap_or_else(|| "请检查 Windows PowerShell 和启动器目录的写入权限".into());
            return Err(AppError::inner(format!("更新助手初始化失败：{detail}")));
        }
        helper
            .stdin
            .take()
            .ok_or_else(|| AppError::inner("更新助手通信中断"))?
            .write_all(b"GO\r\n")?;
        Ok(())
    })();
    if handshake.is_err() {
        let _ = helper.kill();
        let _ = helper.wait();
    }
    handshake
}
