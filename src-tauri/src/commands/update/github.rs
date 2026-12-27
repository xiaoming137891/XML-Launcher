//! Publication always targets the GitHub API. Never send credentials to a mirror.

use crate::error::{AppError, AppResult};
use reqwest::{header, redirect::Policy, Client, RequestBuilder, StatusCode};
use ring::digest::{digest, SHA256};
use semver::Version;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::json;
use std::time::Duration;

const EXE: &str = "XML.exe";
const MANIFEST: &str = "XML-update.json";

fn publisher(mut token: String) -> AppResult<Client> {
    for var in ["GH_TOKEN", "GITHUB_TOKEN"] {
        if !token.trim().is_empty() {
            break;
        }
        token = std::env::var(var).unwrap_or_default();
    }
    let token = token.trim();
    if token.is_empty() {
        return Err(AppError::param(
            "请输入 GitHub 令牌或设置 GH_TOKEN / GITHUB_TOKEN",
        ));
    }
    let mut auth = header::HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| AppError::param("GitHub 令牌格式无效"))?;
    auth.set_sensitive(true);
    let mut headers = header::HeaderMap::new();
    headers.insert(header::AUTHORIZATION, auth);
    headers.insert(
        header::ACCEPT,
        header::HeaderValue::from_static("application/vnd.github+json"),
    );
    headers.insert(
        "x-github-api-version",
        header::HeaderValue::from_static("2026-03-10"),
    );
    Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .default_headers(headers)
        .user_agent(concat!("XML/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|_| AppError::inner("无法初始化 GitHub 发布客户端"))
}

// Never surface request details, response bodies or credentials in IPC errors.
async fn request<T: DeserializeOwned>(
    req: RequestBuilder,
    expected: StatusCode,
    action: &str,
) -> AppResult<T> {
    let response = req
        .send()
        .await
        .map_err(|_| AppError::api(format!("{action}失败，请检查网络连接")))?;
    let status = response.status();
    if status != expected {
        let reason = match status.as_u16() {
            300..=399 => "仓库地址发生跳转，请核对仓库名称",
            401 => "请检查 GitHub 令牌是否有效",
            403 => "请检查令牌的 Contents 读写权限及 API 限额",
            404 => "请核对仓库名称和令牌访问范围",
            422 => "请检查版本标签是否重复、仓库是否已有初始提交",
            _ => "请检查 GitHub 服务状态",
        };
        return Err(AppError::api(format!(
            "{action}失败（HTTP {}），{reason}",
            status.as_u16()
        )));
    }
    response
        .json()
        .await
        .map_err(|_| AppError::api(format!("{action}返回了无效数据")))
}

#[derive(Deserialize)]
struct Repository {
    full_name: String,
    private: bool,
    visibility: String,
}

fn check_repo(info: &Repository, repo: &str) -> AppResult<()> {
    if !info.full_name.eq_ignore_ascii_case(repo)
        || info.private
        || info.visibility != "public"
        || matches!(
            repo.to_ascii_lowercase().as_str(),
            "meloong-git/pcl" | "hex-dragon/pcl2"
        )
    {
        return Err(AppError::param(
            "请选择你自己的公开更新仓库，不能使用 PCL 原版仓库",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
struct Release {
    id: u64,
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn check_version(release: &Release, next: &Version, draft_id: Option<u64>) -> AppResult<()> {
    let tag = release
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&release.tag_name);
    if release.draft {
        if tag == next.to_string() && Some(release.id) != draft_id {
            return Err(AppError::param(
                "已有同版本草稿，请先在 GitHub Releases 中检查并处理该草稿",
            ));
        }
    } else if !release.prerelease {
        if let Ok(previous) = Version::parse(tag) {
            if !next.cmp_precedence(&previous).is_gt() {
                return Err(AppError::param(format!(
                    "新版本必须高于已发布的 v{previous}"
                )));
            }
        }
    }
    Ok(())
}

// Check all stable versions, even when GitHub's "latest" points to an older tag.
async fn preflight(
    client: &Client,
    api: &str,
    repo: &str,
    next: &Version,
    draft_id: Option<u64>,
) -> AppResult<()> {
    let info: Repository = request(client.get(api), StatusCode::OK, "检查更新仓库").await?;
    check_repo(&info, repo)?;
    for page in 1u32.. {
        let list = client.get(format!("{api}/releases?per_page=100&page={page}"));
        let releases: Vec<Release> = request(list, StatusCode::OK, "读取历史版本").await?;
        for release in &releases {
            check_version(release, next, draft_id)?;
        }
        if releases.len() < 100 {
            break;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: String,
}

fn checksum(bytes: &[u8]) -> String {
    format!("sha256:{}", super::hex(digest(&SHA256, bytes)))
}

async fn upload(client: &Client, repo: &str, id: u64, name: &str, data: Vec<u8>) -> AppResult<()> {
    // Construct this URL ourselves: never send credentials to an API-supplied upload_url.
    let url = format!("https://uploads.github.com/repos/{repo}/releases/{id}/assets?name={name}");
    let size = data.len() as u64;
    let hash = checksum(&data);
    let req = client
        .post(url)
        .timeout(Duration::from_secs(900))
        .header(
            header::CONTENT_TYPE,
            if name == MANIFEST {
                "application/json"
            } else {
                "application/octet-stream"
            },
        )
        .body(data);
    let asset: Asset = request(req, StatusCode::CREATED, &format!("上传 {name}")).await?;
    if asset.state != "uploaded" || asset.name != name || asset.size != size || asset.digest != hash
    {
        return Err(AppError::api(format!("{name} 的上传结果与本地文件不一致")));
    }
    Ok(())
}

pub(super) async fn publish(
    repo: &str,
    token: String,
    version: &str,
    notes: &str,
    exe: Vec<u8>,
    manifest: Vec<u8>,
) -> AppResult<String> {
    let client = publisher(token)?;
    let next = super::version(version)?;
    let api = format!("https://api.github.com/repos/{repo}");
    let tag = format!("v{version}");
    preflight(&client, &api, repo, &next, None).await?;
    let (exe, patches) = super::delta::generate(exe, &manifest, repo).await?;
    async {
        let create = client.post(format!("{api}/releases")).json(&json!({
            "tag_name": tag, "name": format!("XML {tag}"), "body": notes,
            "draft": true, "prerelease": false
        }));
        let draft: Release = request(create, StatusCode::CREATED, "创建发布草稿").await?;
        if !draft.draft || draft.tag_name != tag || draft.id == 0 {
            return Err(AppError::api("无法确认发布草稿"));
        }
        let id = draft.id;
        upload(&client, repo, id, EXE, exe).await?;
        for (name, data) in patches {
            upload(&client, repo, id, &name, data).await?;
        }
        upload(&client, repo, id, MANIFEST, manifest).await?;
        preflight(&client, &api, repo, &next, Some(id)).await?;
        let publish = client.patch(format!("{api}/releases/{id}")).json(&json!({
            "draft": false, "prerelease": false, "make_latest": "true"
        }));
        let result: Release = request(publish, StatusCode::OK, "公开新版本").await?;
        if result.draft || result.prerelease || result.tag_name != tag || result.id != id {
            return Err(AppError::api("无法确认版本已公开"));
        }
        Ok(format!("https://github.com/{repo}/releases/tag/{tag}"))
    }
    .await
    .map_err(|e: AppError| {
        AppError::api(format!(
            "{}。请在 GitHub Releases 核对 {tag}，若仍是草稿，可删除该草稿后重试。",
            e.msg
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn require_own_public_repository() {
        let mut info = Repository {
            full_name: "Mine/XML".into(),
            private: false,
            visibility: "public".into(),
        };
        assert!(check_repo(&info, "mine/xml").is_ok());
        assert!(check_repo(&info, "other/xml").is_err());
        info.private = true;
        assert!(check_repo(&info, "mine/xml").is_err());
        info.private = false;
        info.full_name = "Meloong-Git/PCL".into();
        assert!(check_repo(&info, "meloong-git/pcl").is_err());
    }

    #[test]
    fn reject_downgrade_duplicate_and_conflicting_draft() {
        let mut release = Release {
            id: 1,
            tag_name: "v0.10.0".into(),
            draft: false,
            prerelease: false,
        };
        let next = Version::new(0, 10, 0);
        assert!(check_version(&release, &Version::new(0, 9, 9), None).is_err());
        assert!(check_version(&release, &next, None).is_err());
        assert!(check_version(&release, &Version::new(0, 10, 1), None).is_ok());
        release.draft = true;
        assert!(check_version(&release, &next, Some(2)).is_err());
        assert!(check_version(&release, &next, Some(1)).is_ok());
    }

    #[test]
    fn asset_digest_format() {
        assert_eq!(
            checksum(b"abc"),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
