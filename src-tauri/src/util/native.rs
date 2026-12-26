//! Sequential HTTP downloads use a contiguous prefix. Never append to aria2's
//! sparse output, and never mix two representations without a hash or validator.
use super::{
    append_network, ensure_dir, file_matches, file_size, part_path,
    routing::{Routes, SlowWatch},
    sha1_bytes, DlTask,
};
use crate::{
    commands::transfers,
    error::{AppError, AppResult},
};
use reqwest::{header, Client, Response, StatusCode};
use sha1::{Digest, Sha1};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

fn validator_path(dest: &Path) -> PathBuf {
    let mut name = part_path(dest).into_os_string();
    name.push(".etag");
    name.into()
}

fn read_validator(dest: &Path, url: &str) -> Option<String> {
    let record = fs::read_to_string(validator_path(dest)).ok()?;
    let (key, etag) = record.split_once('\n')?;
    (key == sha1_bytes(url.as_bytes()) && strong(etag)).then(|| etag.to_owned())
}

fn strong(tag: &str) -> bool {
    tag.len() >= 2 && tag.starts_with('"') && tag.ends_with('"') && !tag.contains(['\r', '\n'])
}

pub(super) fn resumable(t: &DlTask) -> bool {
    file_size(&part_path(&t.dest)) > 0
        && (t.sha1.is_some() || read_validator(&t.dest, &t.url).is_some())
}

fn parse_range(resp: &Response, start: u64) -> Option<(u64, u64)> {
    let range = resp.headers().get(header::CONTENT_RANGE)?.to_str().ok()?;
    let (span, size) = range.strip_prefix("bytes ")?.split_once('/')?;
    let (from, to) = span.split_once('-')?;
    let end = to.parse::<u64>().ok()?.checked_add(1)?;
    let total = size.parse::<u64>().ok()?;
    if from.parse::<u64>().ok()? != start
        || end <= start
        || end > total
        || resp.content_length().is_some_and(|n| n != end - start)
    {
        return None;
    }
    Some((end, total))
}

fn network_error(e: reqwest::Error) -> AppError {
    AppError::api(format!("网络请求失败: {}", e.without_url()))
}

async fn open(
    client: &Client,
    url: &str,
    t: &DlTask,
    prefix: u64,
) -> AppResult<(Response, u64, u64, u64)> {
    let tag = if prefix > 0 && t.sha1.is_none() {
        read_validator(&t.dest, url)
    } else {
        None
    };
    let mut start = if (t.sha1.is_some() || tag.is_some()) && (t.size == 0 || prefix < t.size) {
        prefix
    } else {
        0
    };
    loop {
        let mut request = client.get(url).header(header::ACCEPT_ENCODING, "identity");
        if start > 0 {
            request = request.header(header::RANGE, format!("bytes={start}-"));
            if let Some(tag) = &tag {
                request = request.header(header::IF_RANGE, tag);
            }
        }
        let resp = request.send().await.map_err(network_error)?;
        match resp.status() {
            StatusCode::OK => {
                // The server ignored Range or If-Range no longer matches.
                let total = resp.content_length().unwrap_or(t.size);
                return Ok((resp, 0, total, total));
            }
            StatusCode::PARTIAL_CONTENT if start > 0 => {
                let same = tag.as_ref().is_none_or(|tag| {
                    resp.headers()
                        .get(header::ETAG)
                        .is_none_or(|v| v.as_bytes() == tag.as_bytes())
                });
                if let Some((end, total)) = parse_range(&resp, start).filter(|_| same) {
                    return Ok((resp, start, end, total));
                }
                // Malformed offsets must never be appended, even without a checksum.
                start = 0;
            }
            StatusCode::RANGE_NOT_SATISFIABLE if start > 0 => start = 0,
            code => return Err(AppError::api(format!("HTTP {}", code.as_u16()))),
        }
    }
}

async fn once(client: &Client, url: &str, t: &DlTask, can_switch: bool) -> AppResult<(u64, u64)> {
    transfers::source(url);
    let part = part_path(&t.dest);
    let prefix = file_size(&part);
    let (mut resp, offset, end, total) = open(client, url, t, prefix).await?;
    transfers::source(resp.url().as_str());
    if (t.size > 0 && t.size != total)
        || (resp.content_length() == Some(0) && t.sha1.is_none())
        || resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/html"))
    {
        return Err(AppError::api("下载内容与文件信息不符"));
    }
    let validator = validator_path(&t.dest);
    if offset == 0 && (prefix > 0 || t.sha1.is_none()) {
        // Invalidate the old tag before truncating. No signed URL is persisted.
        match fs::remove_file(&validator) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(offset > 0)
        .truncate(offset == 0)
        .open(&part)?;
    if offset == 0 && t.sha1.is_none() {
        if let Some(tag) = resp
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .filter(|s| strong(s))
        {
            let _ = fs::write(&validator, format!("{}\n{tag}", sha1_bytes(url.as_bytes())));
        }
    }
    let mut watch = SlowWatch::new();
    let mut hash = (t.sha1.is_some() && offset == 0).then(Sha1::new);
    let mut written = offset;
    transfers::file_progress(offset, total);
    while let Some(chunk) = resp.chunk().await.map_err(network_error)? {
        transfers::received(chunk.len()).await;
        written += chunk.len() as u64;
        if end > 0 && written > end {
            return Err(AppError::api("服务器返回的数据超出文件长度"));
        }
        file.write_all(&chunk)?;
        if let Some(h) = &mut hash {
            h.update(&chunk);
        }
        transfers::file_progress(written, total);
        if can_switch
            && (total == 0 || total.saturating_sub(written) > 128 * 1024)
            && watch.observe(chunk.len())
        {
            return Err(AppError::new(408, "持续低速，尝试备用下载源"));
        }
    }
    file.flush()?;
    drop(file);
    if (written == 0 && t.sha1.is_none()) || (total > 0 && written != total) {
        return Err(AppError::api("下载未完成，已保留可续传的数据"));
    }
    if let Some(expected) = t.sha1.as_deref() {
        let valid = match hash {
            Some(h) => super::hex(&h.finalize()).eq_ignore_ascii_case(expected),
            None => file_matches(&part, Some(expected)),
        };
        if !valid {
            fs::remove_file(&part)?;
            transfers::file_progress(0, total);
            return Err(AppError::api("SHA1 校验失败"));
        }
    }
    if transfers::cancelled() {
        return Err(AppError::new(499, "已取消本批下载"));
    }
    fs::rename(&part, &t.dest)?;
    if t.sha1.is_none() {
        let _ = fs::remove_file(validator);
    }
    Ok((written, written - offset))
}

pub(super) async fn download(
    client: &Client,
    urls: &[String],
    t: &DlTask,
    routes: &Routes,
    automatic: bool,
) -> AppResult<u64> {
    if let Some(parent) = t.dest.parent() {
        ensure_dir(parent)?;
    }
    let mut last = AppError::api("没有可用下载地址");
    // Try each alternative once, then allow two retries. If a slow but usable
    // source was abandoned, give it a chance to finish when all alternatives fail.
    let mut slow = None;
    for i in 0..urls.len() + 2 {
        let Some(url) = urls
            .get(i)
            .or_else(|| if i == urls.len() + 1 { slow } else { None })
            .or_else(|| urls.last())
        else {
            break;
        };
        if i >= urls.len() {
            tokio::time::sleep(Duration::from_millis(400 * (i + 1 - urls.len()) as u64)).await;
        }
        let started = Instant::now();
        let host = reqwest::Url::parse(url)
            .ok()
            .map(|u| u.origin().ascii_serialization())
            .unwrap_or_default();
        match once(client, url, t, automatic && i + 1 < urls.len()).await {
            Ok((size, received)) => {
                routes.succeeded(url, received, started.elapsed());
                append_network(
                    "GET",
                    &host,
                    None,
                    started.elapsed(),
                    &format!("OK {received} bytes / {size}"),
                );
                return Ok(size);
            }
            Err(e) if e.code == 499 || e.code == 500 => return Err(e),
            Err(e) => {
                transfers::retry();
                routes.failed(url);
                append_network("GET", &host, None, started.elapsed(), &e.msg);
                if e.code == 408 {
                    slow = Some(url);
                }
                last = AppError::api(format!("{} 下载失败 ({}): {}", t.name, host, e.msg));
            }
        }
    }
    Err(last)
}
