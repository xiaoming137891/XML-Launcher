//! One aria2 process per large game file. Read its byte counters through a pipe
//! so a launcher instance never needs to open a local RPC port.
use super::{ensure_dir, file_matches, DlTask, USER_AGENT};
use crate::{
    commands::transfers,
    error::{AppError, AppResult},
};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
};

fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(suffix);
    value.into()
}

// Do not share a partial file with the HTTP downloader: parallel segments
// can leave holes, so the apparent length is not a valid Range offset.
pub(super) fn discard_partial(dest: &Path) {
    let partial = suffixed(dest, ".aria2.part");
    let _ = fs::remove_file(suffixed(&partial, ".aria2"));
    let _ = fs::remove_file(suffixed(&partial, ".aria2__temp"));
    let _ = fs::remove_file(partial);
}

// aria2 --human-readable=false: [#abcdef 123B/456B(26%) CN:2 DL:...]
// The pipe is delimited by ']', not newlines. Ignore diagnostics and the
// independent [Checksum:...] counter, which otherwise counts the file twice.
fn readout(frame: &[u8]) -> Option<(u64, u64)> {
    let start = frame.windows(2).rposition(|w| w == b"[#")?;
    let line = std::str::from_utf8(&frame[start + 2..]).ok()?;
    let (id, rest) = line.split_once(' ')?;
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (current, rest) = rest.split_once("B/")?;
    let (total, _) = rest.split_once('B')?;
    let current = current.parse().ok()?;
    let total = total.parse().ok()?;
    (total == 0 || current <= total).then_some((current, total))
}

// aria2 HTTP control file v1 (DefaultBtProgressInfoFile::save): completed
// pieces followed by a 16 KiB block bitmap per unfinished piece. This is only
// used to establish a resumed meter's baseline. Never edit aria2's state.
fn resume_counts(mut data: &[u8]) -> Option<(u64, u64)> {
    fn number<const N: usize>(data: &mut &[u8]) -> Option<[u8; N]> {
        let (value, rest) = data.split_at_checked(N)?;
        *data = rest;
        value.try_into().ok()
    }
    fn u32_field(data: &mut &[u8]) -> Option<u64> {
        Some(u32::from_be_bytes(number(data)?) as u64)
    }
    fn bitmap(data: &mut &[u8], size: u64, unit: u64) -> Option<u64> {
        if size == 0 || unit == 0 {
            return None;
        }
        let bits = size.div_ceil(unit);
        let len = u32_field(data)?;
        if len != bits.div_ceil(8) {
            return None;
        }
        let (map, rest) = data.split_at_checked(len as usize)?;
        *data = rest;
        let count: u64 = map.iter().map(|b| b.count_ones() as u64).sum();
        let last = map.last()? & (0x80 >> ((bits - 1) % 8)) != 0;
        let padding = if last { (unit - size % unit) % unit } else { 0 };
        count
            .checked_mul(unit)?
            .checked_sub(padding)
            .filter(|n| *n <= size)
    }
    data = data.strip_prefix(&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0])?;
    let piece = u32_field(&mut data)?;
    let total = u64::from_be_bytes(number(&mut data)?);
    let _upload = number::<8>(&mut data)?;
    let mut completed = bitmap(&mut data, total, piece)?;
    for _ in 0..u32_field(&mut data)? {
        let index = u32_field(&mut data)?;
        let len = u32_field(&mut data)?;
        if len != piece.min(total.checked_sub(index * piece)?) {
            return None;
        }
        completed = completed.checked_add(bitmap(&mut data, len, 16 * 1024)?)?;
    }
    (data.is_empty() && completed <= total).then_some((completed, total))
}

fn checkpoint(control: &Path) -> Option<(u64, u64)> {
    let mut data = Vec::new();
    fs::File::open(control)
        .ok()?
        .take(1024 * 1024)
        .read_to_end(&mut data)
        .ok()?;
    resume_counts(&data)
}

fn report(previous: &mut u64, current: u64, total: u64) {
    let delta = current.saturating_sub(*previous);
    *previous = current.max(*previous);
    transfers::external_progress(current, total, delta);
}

pub(super) async fn download(
    exe: &Path,
    urls: &[String],
    t: &DlTask,
    automatic: bool,
) -> AppResult<()> {
    let urls = if automatic {
        urls
    } else {
        &urls[..urls.len().min(1)]
    };
    // Signed links stay in the in-process HTTP client, never in process arguments.
    if urls.is_empty()
        || urls.iter().any(|s| {
            !reqwest::Url::parse(s).is_ok_and(|u| {
                matches!(u.scheme(), "http" | "https")
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.query().is_none()
                    && u.fragment().is_none()
            })
        })
    {
        return Err(AppError::param("此地址需使用内置下载器"));
    }
    transfers::wait_running().await?;
    let partial = suffixed(&t.dest, ".aria2.part");
    let control = suffixed(&partial, ".aria2");
    let parent = partial.parent().unwrap_or(Path::new("."));
    ensure_dir(parent)?;
    let out = partial
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::param("下载文件名无效"))?;
    let checksum = t.sha1.as_deref().map(str::trim).filter(|h| !h.is_empty());
    // Without an expected hash there is no way to validate mixing two versions.
    let resume = checksum
        .filter(|_| partial.is_file())
        .and_then(|_| checkpoint(&control))
        .filter(|&(_, size)| t.size == 0 || t.size == size);
    if resume.is_none() {
        discard_partial(&t.dest);
        if partial.exists() || control.exists() {
            return Err(AppError::inner("无法清理未完成的 aria2 下载"));
        }
    }
    let (mut previous, size) = resume.unwrap_or((0, t.size));
    transfers::external_progress(previous, size, 0);
    transfers::sources(urls);
    let mut cmd = Command::new(exe);
    // Use the Windows resolver, like the built-in client. The bundled async
    // resolver can return unreachable routes on IPv4-only and VPN connections.
    // Do not disable IPv6 globally: Windows can select it on dual-stack hosts.
    #[cfg(windows)]
    cmd.arg("--async-dns=false");
    cmd.args([
        "--no-conf",
        "--split=16",
        "--max-connection-per-server=16",
        "--min-split-size=1M",
        "--continue=true",
        "--auto-save-interval=2",
        "--allow-overwrite=true",
        "--auto-file-renaming=false",
        "--file-allocation=none",
        "--max-tries=3",
        "--retry-wait=2",
        "--timeout=20",
        "--connect-timeout=6",
        "--console-log-level=warn",
        "--summary-interval=0",
        "--show-console-readout=true",
        "--human-readable=false",
        "--enable-color=false",
        "--truncate-console-readout=false",
        "--download-result=hide",
        "--follow-torrent=false",
        "--follow-metalink=false",
        "--uri-selector=inorder",
    ])
    .arg(format!("--dir={}", parent.display()))
    .arg(format!("--out={out}"))
    .arg(format!("--user-agent={USER_AGENT}"))
    .arg(format!("--stop-with-process={}", std::process::id()));
    if urls.len() > 1 {
        // The launcher's fastest candidate comes first. Drop a persistently
        // slow connection only if aria2 has another mirror for its segment.
        cmd.arg("--lowest-speed-limit=16K");
    }
    if let Some(hash) = checksum {
        cmd.arg("--check-integrity=true")
            .arg(format!("--checksum=sha-1={hash}"));
    }
    #[cfg(windows)]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    let mut child = cmd
        .arg("--")
        .args(urls)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| AppError::inner(format!("启动 aria2 失败: {e}")))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::inner("无法读取 aria2 下载进度"))?;
    let mut frames = BufReader::new(stdout).split(b']');
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    loop {
        tokio::select! {
            frame = frames.next_segment() => {
                let Some(frame) = frame? else { break };
                if let Some((current, total)) = readout(&frame) {
                    report(&mut previous, current, total);
                }
            }
            _ = tick.tick() => if transfers::cancelled() {
                let _ = child.kill().await;
                return Err(AppError::new(499, "已取消本批下载"));
            }
        }
    }
    let status = child.wait().await?;
    if !status.success() {
        if let Some((current, total)) = checkpoint(&control) {
            report(&mut previous, current, total);
        }
        // Never log stdout/stderr: upstream diagnostics can contain signed links.
        return Err(AppError::api(format!("aria2 下载失败 ({status})")));
    }
    // Only a successful exit makes the final file length meaningful. Include
    // the tail since the last sample and jobs shorter than one readout interval.
    let actual = fs::metadata(&partial)?.len();
    if actual == 0 || (t.size > 0 && actual != t.size) || !file_matches(&partial, checksum) {
        discard_partial(&t.dest);
        return Err(AppError::api("aria2 文件大小或 SHA1 校验失败"));
    }
    if transfers::cancelled() {
        return Err(AppError::new(499, "已取消本批下载"));
    }
    report(&mut previous, actual, actual);
    fs::rename(&partial, &t.dest)?;
    discard_partial(&t.dest);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_raw_pipe_bytes_and_ignores_checksum_and_diagnostics() {
        assert_eq!(
            readout(b"\r   \r[#a72280 1589248B/8388608B(18%) CN:4 DL:1623338B ETA:4s"),
            Some((1_589_248, 8_388_608))
        );
        assert_eq!(readout(b"[#a72280 1234B/0B CN:1"), Some((1234, 0)));
        assert_eq!(readout(b"[Checksum:#a72280 3B/5B(60%)"), None);
        assert_eq!(readout(b"[ERROR"), None);
        assert_eq!(readout(b"[#a72280 9B/5B(180%)"), None);
    }

    #[test]
    fn resume_counts_sparse_blocks_and_the_short_last_piece() {
        // The first and third pieces are complete. The middle piece has 40
        // blocks of 16 KiB each, as observed with the bundled aria2 1.37.
        let mut data = vec![0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        data.extend(1_048_576u32.to_be_bytes());
        data.extend(2_097_157u64.to_be_bytes());
        data.extend(0u64.to_be_bytes());
        data.extend(1u32.to_be_bytes());
        data.push(0b1010_0000);
        data.extend(1u32.to_be_bytes());
        data.extend(1u32.to_be_bytes());
        data.extend(1_048_576u32.to_be_bytes());
        data.extend(8u32.to_be_bytes());
        data.extend([255, 255, 255, 255, 255, 0, 0, 0]);
        assert_eq!(
            resume_counts(&data),
            Some((1_048_576 + 655_360 + 5, 2_097_157))
        );
        assert_eq!(resume_counts(&data[..data.len() - 1]), None);
        data[1] = 2;
        assert_eq!(resume_counts(&data), None);
    }

    #[tokio::test]
    async fn resumed_and_duplicate_readouts_do_not_inflate_speed() {
        let batch = transfers::Batch::start(0);
        batch
            .run(true, async {
                let mut previous = 655_360;
                for current in [655_360, 700_000, 700_000, 1_048_576, 1_048_576] {
                    report(&mut previous, current, 1_048_576);
                }
                Ok(())
            })
            .await
            .unwrap();
        assert_eq!(batch.transferred(), 1_048_576 - 655_360);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn bundled_aria_reports_before_eof_and_commits_only_on_success() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
            sync::oneshot,
        };
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("../aria2/aria2c.exe");
        if !exe.is_file() {
            return; // Source exports omit the optional executable.
        }
        let dest = std::env::temp_dir().join(format!("xml-aria-{}.bin", uuid::Uuid::new_v4()));
        let partial = suffixed(&dest, ".aria2.part");
        fs::write(&partial, b"orphan without a control file").unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let (release, wait) = oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let _ = socket.read(&mut request).await.unwrap();
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 524288\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
            let block = vec![42; 262_144];
            socket.write_all(&block).await.unwrap();
            wait.await.unwrap();
            socket.write_all(&block).await.unwrap();
        });
        let task = DlTask::new(&url, dest.clone(), None, "fixture");
        let urls = [url];
        let batch = transfers::Batch::start(0);
        let run = batch.run(true, download(&exe, &urls, &task, true));
        let monitor = async {
            while batch.transferred() == 0 {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            assert!(batch.transferred() <= 262_144);
            assert!(!dest.exists());
            release.send(()).unwrap();
        };
        tokio::time::timeout(Duration::from_secs(10), async {
            let (result, ()) = tokio::join!(run, monitor);
            result.unwrap();
            server.await.unwrap();
        })
        .await
        .unwrap();
        assert_eq!(batch.transferred(), 524_288);
        assert_eq!(fs::read(&dest).unwrap(), vec![42; 524_288]);
        assert!(!partial.exists());
        fs::remove_file(&dest).unwrap();
    }
}
