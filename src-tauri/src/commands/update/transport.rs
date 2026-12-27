//! Read-only update sources. Release metadata can identify an asset, never an arbitrary URL.
use super::*;
use reqwest::{header, redirect::Policy, Client, Response, StatusCode, Url};
use std::net::IpAddr;

const MANIFEST: &str = "XML-update.json";
pub(super) const EXE: &str = "XML.exe";
const API_LIMIT: usize = 2 * 1024 * 1024;

pub(super) fn normalize_mirror(input: &str) -> AppResult<String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(String::new());
    }
    let invalid = || AppError::param("镜像请填写公网 HTTPS 目录地址，不能包含账号、查询参数或片段");
    let url = Url::parse(input).map_err(|_| invalid())?;
    let domain = url.domain().ok_or_else(invalid)?;
    if input.len() > 2048
        || input.chars().any(|c| c.is_whitespace() || c.is_control())
        || input.contains(['\\', '@'])
        || !input.to_ascii_lowercase().starts_with("https://")
        || url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.port() == Some(0)
        || !domain.contains('.')
        || domain.split('.').any(|s| {
            s.is_empty()
                || s.len() > 63
                || s.starts_with('-')
                || s.ends_with('-')
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || [".localhost", ".local", ".internal", ".lan", ".home.arpa"]
            .iter()
            .any(|suffix| domain.ends_with(suffix))
    {
        return Err(invalid());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_documentation()
                && (1..224).contains(&a)
                && !matches!(
                    (a, b, c),
                    (100, 64..=127, _) | (192, 0, 0) | (192, 88, 99) | (198, 18..=19, _)
                )
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..0x4000).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}

fn client() -> reqwest::ClientBuilder {
    Client::builder()
        .user_agent(concat!("XML-Launcher/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .referer(false)
        .connect_timeout(Duration::from_secs(5))
}

async fn mirror_get(base: &str, path: &str, seconds: u64) -> AppResult<Response> {
    let unavailable = || AppError::api("无法连接更新镜像");
    let base = normalize_mirror(base)?;
    let url = Url::parse(&format!("{base}/{path}")).map_err(|_| unavailable())?;
    let host = url.domain().ok_or_else(unavailable)?;
    // Resolve once, pin the public endpoints and keep the original hostname for TLS.
    let addresses: Vec<_> = tokio::time::timeout(
        Duration::from_secs(3),
        tokio::net::lookup_host((host, url.port_or_known_default().unwrap_or(443))),
    )
    .await
    .map_err(|_| unavailable())?
    .map_err(|_| unavailable())?
    .filter(|address| public_ip(address.ip()))
    .collect();
    if addresses.is_empty() {
        return Err(unavailable());
    }
    let res = client()
        .no_proxy()
        .resolve_to_addrs(host, &addresses)
        .redirect(Policy::none())
        .read_timeout(Duration::from_secs(10))
        .build()?
        .get(url)
        .timeout(Duration::from_secs(seconds))
        .send()
        .await
        .map_err(|_| unavailable())?;
    if res.status() != StatusCode::OK {
        return Err(unavailable());
    }
    Ok(res)
}

fn github_redirect(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url
            .host_str()
            .is_some_and(|h| h == "github.com" || h.ends_with(".githubusercontent.com"))
}

fn github_client() -> AppResult<Client> {
    Ok(client()
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() < 6 && github_redirect(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .read_timeout(Duration::from_secs(30))
        .build()?)
}

fn ok(response: Response) -> AppResult<Response> {
    match response.status().as_u16() {
        200 => Ok(response),
        404 => Err(AppError::api(
            "找不到仓库或版本附件，请核对公开仓库、版本标签和附件",
        )),
        n => Err(AppError::api(format!("GitHub 获取更新失败（HTTP {n}）"))),
    }
}

pub(super) async fn read(mut response: Response, limit: usize) -> AppResult<Vec<u8>> {
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if chunk.len() > limit - data.len() {
            return Err(AppError::api("更新信息超过大小限制"));
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

#[derive(Deserialize)]
struct Release {
    draft: bool,
    prerelease: bool,
    tag_name: String,
    assets: Vec<Attachment>,
}

#[derive(Deserialize)]
struct Attachment {
    id: u64,
    state: String,
    name: String,
}

impl Release {
    fn attachment(&self, name: &str, expected: Option<&str>) -> AppResult<u64> {
        let tag = self.tag_name.strip_prefix('v').unwrap_or_default();
        if self.draft
            || self.prerelease
            || version(tag).is_err()
            || expected.is_some_and(|v| v != tag)
        {
            return Err(AppError::api("GitHub 正式版标签与所需版本不一致"));
        }
        self.assets
            .iter()
            .find(|a| a.name == name && a.id > 0 && a.state == "uploaded")
            .map(|a| a.id)
            .ok_or_else(|| AppError::api(format!("GitHub 正式版缺少附件 {name}")))
    }
}

async fn api_get(client: &Client, url: String, accept: &str, seconds: u64) -> AppResult<Response> {
    client
        .get(url)
        .header(header::ACCEPT, accept)
        .header("X-GitHub-Api-Version", "2026-03-10")
        .timeout(Duration::from_secs(seconds))
        .send()
        .await
        .map_err(network_error)
}

async fn api_asset(
    client: &Client,
    repo: &str,
    target: Option<&str>,
    name: &str,
    seconds: u64,
) -> AppResult<Option<(Response, String)>> {
    let api = format!("https://api.github.com/repos/{repo}/releases");
    let endpoint = target.map_or_else(|| "latest".into(), |v| format!("tags/v{v}"));
    let json = "application/vnd.github+json";
    let invalid = || AppError::api("无法读取 GitHub 发布信息");
    let res = api_get(client, format!("{api}/{endpoint}"), json, 7).await?;
    // A 404 alone can also mean a missing repository or a missing release attachment.
    if target.is_none() && res.status() == StatusCode::NOT_FOUND {
        let list = ok(api_get(client, format!("{api}?per_page=1"), json, 7).await?)?;
        let bytes = read(list, API_LIMIT).await?;
        let releases: Vec<serde::de::IgnoredAny> =
            serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if releases.is_empty() {
            return Ok(None);
        }
        return Err(AppError::api("仓库已有发布记录，但没有可读取的最新正式版"));
    }
    let bytes = read(ok(res)?, API_LIMIT).await?;
    let release: Release = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let id = release.attachment(name, target)?;
    if target.is_none() {
        release.attachment(EXE, None)?;
    }
    let asset = api_get(
        client,
        format!("{api}/assets/{id}"),
        "application/octet-stream",
        seconds,
    )
    .await?;
    Ok(Some((ok(asset)?, release.tag_name)))
}

async fn direct(client: &Client, repo: &str, path: &str, seconds: u64) -> AppResult<Response> {
    ok(client
        .get(format!("https://github.com/{repo}/releases/{path}"))
        .timeout(Duration::from_secs(seconds))
        .send()
        .await
        .map_err(network_error)?)
}

async fn signed(res: Response, repo: &str) -> AppResult<Manifest> {
    authenticated_manifest(&read(res, MAX_MANIFEST).await?, repo, &key()?)
}

async fn github_manifest(repo: &str) -> AppResult<Option<Manifest>> {
    let client = github_client()?;
    if let Ok(res) = direct(&client, repo, "latest/download/XML-update.json", 7).await {
        if let Ok(m) = signed(res, repo).await {
            return Ok(Some(m));
        }
    }
    let Some((res, tag)) = api_asset(&client, repo, None, MANIFEST, 7).await? else {
        return Ok(None);
    };
    let m = signed(res, repo).await?;
    if tag != format!("v{}", m.version) {
        return Err(AppError::api("发布标签与签名清单版本不一致"));
    }
    Ok(Some(m))
}

pub(super) async fn fetch(repo: &str, mirror: &str) -> AppResult<Option<Manifest>> {
    if mirror.is_empty() {
        return github_manifest(repo).await;
    }
    let cached = async { signed(mirror_get(mirror, MANIFEST, 7).await?, repo).await };
    select_manifest(github_manifest(repo), cached).await
}

// A mirror at or below the installed version must wait for the official check.
async fn select_manifest(
    official: impl std::future::Future<Output = AppResult<Option<Manifest>>>,
    cached: impl std::future::Future<Output = AppResult<Manifest>>,
) -> AppResult<Option<Manifest>> {
    tokio::pin!(official, cached);
    tokio::select! {
        result = &mut official => match result {
            Ok(release) => Ok(release),
            Err(e) => cached.await.map(Some).map_err(|_| e),
        },
        result = &mut cached => {
            let Ok(m) = result else { return official.await };
            if m.available()? {
                match tokio::time::timeout(Duration::from_secs(2), official).await {
                    Ok(Ok(release)) => Ok(release),
                    _ => Ok(Some(m)),
                }
            } else {
                official.await.or(Ok(Some(m)))
            }
        }
    }
}

pub(super) async fn asset(
    repo: &str,
    mirror: &str,
    ver: &str,
    name: &str,
    timeout: u64,
) -> AppResult<Response> {
    version(ver)?;
    if !mirror.is_empty() {
        return mirror_get(mirror, &format!("v{ver}/{name}"), timeout).await;
    }
    let client = github_client()?;
    if let Ok(res) = direct(&client, repo, &format!("download/v{ver}/{name}"), timeout).await {
        return Ok(res);
    }
    api_asset(&client, repo, Some(ver), name, timeout)
        .await?
        .map(|(res, _)| res)
        .ok_or_else(|| AppError::api("未找到此版本的 XML.exe"))
}

pub(super) struct Transfer {
    pub response: Response,
    pub prefix: Vec<u8>,
}

pub(super) async fn start(
    m: &Manifest,
    name: &str,
    mirror: &str,
    sample: bool,
) -> AppResult<Transfer> {
    let mut response = asset(&m.repository, mirror, &m.version, name, 1800).await?;
    if response.content_length().is_some_and(|n| n != m.size) {
        return Err(AppError::api("更新包长度与签名清单不符"));
    }
    // Race real bytes, not just DNS and response headers. Keep the winning stream.
    let threshold = if sample { m.size.min(128 * 1024) } else { 0 };
    let mut prefix = Vec::with_capacity(threshold as usize);
    while (prefix.len() as u64) < threshold {
        let chunk = response
            .chunk()
            .await
            .map_err(network_error)?
            .ok_or_else(|| AppError::api("更新包传输中断"))?;
        if (prefix.len() + chunk.len()) as u64 > m.size {
            return Err(AppError::api("更新包超过已签名的大小"));
        }
        prefix.extend_from_slice(&chunk);
    }
    Ok(Transfer { response, prefix })
}

// Dropping the other future cancels its response. If the winner fails later,
// the caller can start a clean download on the remaining route.
pub(super) async fn first_ready<T>(
    official: impl std::future::Future<Output = AppResult<T>>,
    cached: impl std::future::Future<Output = AppResult<T>>,
) -> AppResult<(T, bool)> {
    tokio::pin!(official, cached);
    tokio::select! {
        result = &mut official => match result {
            Ok(stream) => Ok((stream, false)),
            Err(err) => cached.await.map(|stream| (stream, true)).map_err(|_| err),
        },
        result = &mut cached => match result {
            Ok(stream) => Ok((stream, true)),
            Err(_) => official.await.map(|stream| (stream, false)),
        },
    }
}

pub(super) async fn choose<'a>(
    m: &Manifest,
    mirror: &'a str,
    name: &str,
) -> AppResult<(Transfer, Option<&'a str>)> {
    if mirror.is_empty() {
        return Ok((start(m, name, "", false).await?, None));
    }
    if m.repository == DEFAULT_REPOSITORY && mirror == DEFAULT_MIRROR {
        let (stream, via_mirror) =
            first_ready(start(m, name, "", true), start(m, name, mirror, true)).await?;
        return Ok((stream, Some(if via_mirror { "" } else { mirror })));
    }
    // A user-specified server retains priority over GitHub.
    match start(m, name, mirror, false).await {
        Ok(stream) => Ok((stream, Some(""))),
        Err(e) if e.code == 502 => Ok((start(m, name, "", false).await?, None)),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn route_selection_uses_first_success_and_tolerates_either_failure() {
        let slow = || std::future::pending::<AppResult<u8>>();
        let ok = || async { Ok(1u8) };
        let failed = || async { Err::<u8, _>(AppError::api("离线")) };
        assert_eq!(first_ready(ok(), slow()).await.unwrap(), (1, false));
        assert_eq!(first_ready(slow(), ok()).await.unwrap(), (1, true));
        assert_eq!(first_ready(ok(), failed()).await.unwrap(), (1, false));
        assert_eq!(first_ready(failed(), ok()).await.unwrap(), (1, true));
        assert!(first_ready(failed(), failed()).await.is_err());
    }

    #[tokio::test]
    async fn stale_or_invalid_mirror_does_not_block_official_updates() {
        let manifest = |v: &str| Manifest {
            repository: "example/xml".into(),
            version: v.into(),
            notes: String::new(),
            sha256: "a".repeat(64),
            size: 1,
        };
        let mut newer = version(CURRENT).unwrap();
        newer.patch += 1;
        let next = newer.to_string();
        let github = || async {
            tokio::task::yield_now().await;
            Ok(Some(manifest(&next)))
        };
        let stale = select_manifest(github(), async { Ok(manifest(CURRENT)) }).await;
        assert_eq!(stale.unwrap().unwrap().version, next);
        let bad = select_manifest(github(), async { Err(AppError::api("签名无效")) }).await;
        assert_eq!(bad.unwrap().unwrap().version, next);
        let offline = select_manifest(async { Err(AppError::api("离线")) }, async {
            Ok(manifest(&next))
        })
        .await;
        assert_eq!(offline.unwrap().unwrap().version, next);
        let empty = select_manifest(async { Ok(None) }, async { Ok(manifest(&next)) }).await;
        assert!(empty.unwrap().is_none());
    }

    #[test]
    fn mirror_requires_public_https_directory() {
        assert_eq!(normalize_mirror(" ").unwrap(), "");
        assert_eq!(
            normalize_mirror(" https://CDN.example.com/xml/// ").unwrap(),
            "https://cdn.example.com/xml"
        );
        for bad in [
            "https://localhost",
            "https://foo.localhost",
            "https://foo.local",
            "https://127.1",
            "https://[::1]",
            "https://192.168.0.1",
            "https://mirror",
            "http://cdn.example.com",
            "https://user@cdn.example.com",
            "https://cdn.example.com/?token=x",
            "https://cdn.example.com#test",
            "https://cdn.example.com\\test",
        ] {
            assert!(normalize_mirror(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn local_dns_and_untrusted_redirects_are_refused() {
        for ip in [
            "127.0.0.1",
            "169.254.1.1",
            "10.0.0.1",
            "192.168.0.1",
            "172.16.0.1",
            "100.64.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fe80::1",
            "fd00::2",
            "2002:7f00:1::",
        ] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(public_ip("1.1.1.1".parse().unwrap()));
        assert!(public_ip("2606:4700:4700::1111".parse().unwrap()));
        assert!(github_redirect(
            &Url::parse("https://release-assets.githubusercontent.com/path").unwrap()
        ));
        for bad in [
            "http://github.com",
            "https://u@github.com",
            "https://github.com.evil.example",
            "https://invalidgithubusercontent.com",
            "https://github.com:9000",
        ] {
            assert!(!github_redirect(&Url::parse(bad).unwrap()));
        }
    }

    #[test]
    fn api_requires_exact_published_release_and_asset() {
        let mut release = Release {
            draft: false,
            prerelease: false,
            tag_name: "v1.2.3".into(),
            assets: vec![Attachment {
                id: 12,
                state: "uploaded".into(),
                name: EXE.into(),
            }],
        };
        assert_eq!(release.attachment(EXE, Some("1.2.3")).unwrap(), 12);
        assert!(release.attachment(EXE, Some("1.2.4")).is_err());
        assert!(release.attachment(MANIFEST, None).is_err());
        release.prerelease = true;
        assert!(release.attachment(EXE, None).is_err());
        release.prerelease = false;
        release.draft = true;
        assert!(release.attachment(EXE, None).is_err());
        release.draft = false;
        release.assets[0].state = "open".into();
        assert!(release.attachment(EXE, None).is_err());
    }
}

pub(super) async fn previous(repo: &str, target: &str) -> AppResult<Vec<String>> {
    let client = github_client()?;
    let next = version(target)?;
    let mut versions = vec![];
    for page in 1..=10 {
        let res = ok(api_get(
            &client,
            format!("https://api.github.com/repos/{repo}/releases?per_page=20&page={page}"),
            "application/vnd.github+json",
            15,
        )
        .await?)?;
        let list: Vec<Release> = serde_json::from_slice(&read(res, API_LIMIT).await?)?;
        for r in &list {
            if !r.draft && !r.prerelease {
                if let Some(v) = r.tag_name.strip_prefix('v').and_then(|s| version(s).ok()) {
                    if v >= Version::new(0, 8, 0) && v < next {
                        versions.push(v)
                    }
                }
            }
        }
        if list.len() < 20 || versions.len() >= 3 {
            break;
        }
    }
    versions.sort_unstable();
    versions.dedup();
    Ok(versions
        .into_iter()
        .rev()
        .take(3)
        .map(|v| v.to_string())
        .collect())
}
