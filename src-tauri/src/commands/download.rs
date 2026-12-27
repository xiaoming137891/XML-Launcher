//! Modrinth 搜索 / Mod 下载 / 依赖处理 / 本地 Mod 管理
pub(super) mod mod_files;
pub use mod_files::*;
use crate::commands::modpack;
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::{Dependency, DependencyChoice, FolderEntry, LocalMod, ProjectVersion};
use crate::util::{self, DlTask};
use serde_json::Value;
use std::fs;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

pub const MODRINTH: &str = "https://api.modrinth.com/v2";
pub const MODRINTH_TIMEOUT: u64 = 8;
/// MCIM 提供的 CurseForge API 镜像，免 API Key，接口与官方 v1 兼容。
pub const CURSEFORGE_V1: &str = "https://mod.mcimirror.top/curseforge/v1";
const CF_GAME_ID: u32 = 432;

fn project_url(path: &str) -> String {
    format!("{}{}", MODRINTH, path)
}

fn enc(s: &str) -> String {
    urlencoding::encode(s).to_string()
}

fn cf_class_id(project_type: &str) -> u32 {
    match project_type {
        "modpack" => 4471,
        "resourcepack" => 12,
        "shader" => 6552,
        _ => 6,
    }
}

fn cf_loader_type(loader: &str) -> Option<u32> {
    match loader.to_lowercase().as_str() {
        "forge" => Some(1),
        "fabric" => Some(4),
        "quilt" => Some(5),
        "neoforge" => Some(6),
        _ => None,
    }
}

pub(super) async fn cf_json(url: &str) -> AppResult<Value> {
    // MCIM 的 CurseForge 搜索响应较大，首次同步可能要十几秒。
    static CLIENT: OnceLock<AppResult<reqwest::Client>> = OnceLock::new();
    let client = CLIENT.get_or_init(|| util::http(30)).as_ref().map_err(Clone::clone)?;
    util::get_json_retry(client, url, 2).await
}

fn cf_download_url(file: &Value) -> String {
    if let Some(url) = file.get("downloadUrl").and_then(|v| v.as_str()) {
        if !url.is_empty() {
            return url.to_string();
        }
    }
    let id = file.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let name = file.get("fileName").and_then(|v| v.as_str()).unwrap_or("");
    if id > 0 && !name.is_empty() {
        format!("https://edge.forgecdn.net/files/{}/{}/{}", id / 1000, id % 1000, name)
    } else {
        String::new()
    }
}

fn cf_sha1(file: &Value) -> String {
    file.get("hashes")
        .and_then(|h| h.as_array())
        .and_then(|arr| {
            arr.iter().find_map(|h| {
                if h.get("algo").and_then(|a| a.as_i64()) == Some(1) {
                    h.get("value").and_then(|v| v.as_str()).map(|s| s.to_string())
                } else {
                    None
                }
            })
        })
        .unwrap_or_default()
}

fn cf_dependency_type(relation: i64) -> &'static str {
    match relation {
        2 => "optional",
        3 => "required",
        5 => "incompatible",
        1 => "embedded",
        _ => "optional",
    }
}

/// CurseForge 的 gameVersions 数组会把加载器和正式游戏版本混在一起，
/// 版本列表/分组只保留真正的 Minecraft 版本号。
fn is_game_version_like(value: &str) -> bool {
    let value = value.trim();
    let bytes = value.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_digit)
        || matches!(bytes, [b'a' | b'b' | b'c', digit, ..] if digit.is_ascii_digit())
        || ["rd-", "in-", "inf-"].iter().any(|prefix| value.starts_with(prefix))
}

fn cf_release_type(file: &Value) -> &'static str {
    match file.get("releaseType").and_then(|v| v.as_i64()).unwrap_or(1) {
        2 => "beta",
        3 => "alpha",
        _ => "release",
    }
}

pub(super) fn cf_file_to_version(file: &Value) -> ProjectVersion {
    let deps = file
        .get("dependencies")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .map(|d| Dependency {
                    version_id: d
                        .get("fileId")
                        .and_then(|v| v.as_i64())
                        .map(|v| v.to_string()),
                    project_id: d
                        .get("modId")
                        .and_then(|v| v.as_i64())
                        .map(|v| v.to_string()),
                    dependency_type: cf_dependency_type(
                        d.get("relationType").and_then(|v| v.as_i64()).unwrap_or(2),
                    )
                    .to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    let loaders = file
        .get("gameVersions")
        .and_then(|g| g.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .filter(|s| {
                    matches!(
                        s.to_lowercase().as_str(),
                        "forge" | "fabric" | "quilt" | "neoforge"
                    )
                })
                .map(|s| s.to_lowercase())
                .collect()
        })
        .unwrap_or_default();
    let display = file
        .get("displayName")
        .and_then(|v| v.as_str())
        .or_else(|| file.get("fileName").and_then(|v| v.as_str()))
        .unwrap_or("file");
    ProjectVersion {
        id: file
            .get("id")
            .and_then(|v| v.as_i64())
            .map(|v| v.to_string())
            .unwrap_or_default(),
        name: display.to_string(),
        version_number: display.to_string(),
        game_versions: str_array(file.get("gameVersions"))
            .into_iter()
            .filter(|v| is_game_version_like(v))
            .collect(),
        loaders,
        date_published: file
            .get("fileDate")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        download_url: cf_download_url(file),
        filename: file
            .get("fileName")
            .and_then(|v| v.as_str())
            .unwrap_or("file.jar")
            .to_string(),
        sha1: cf_sha1(file),
        file_size: file.get("fileLength").and_then(|v| v.as_u64()).unwrap_or(0),
        downloads: file
            .get("downloadCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        version_type: cf_release_type(file).to_string(),
        dependencies: deps,
    }
}

fn cf_hit_to_json(project: &Value, project_type: &str) -> Value {
    let authors = project
        .get("authors")
        .and_then(|a| a.as_array())
        .and_then(|a| a.first())
        .and_then(|a| a.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let icon = project
        .get("logo")
        .and_then(|l| l.get("thumbnailUrl"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let categories: Vec<String> = project
        .get("categories")
        .and_then(|c| c.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| c.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let versions: Vec<String> = project
        .get("latestFilesIndexes")
        .and_then(|l| l.as_array())
        .map(|arr| {
            let mut seen = Vec::new();
            for item in arr {
                if let Some(gv) = item.get("gameVersion").and_then(|v| v.as_str()) {
                    if !seen.iter().any(|x: &String| x == gv) {
                        seen.push(gv.to_string());
                    }
                }
            }
            seen
        })
        .unwrap_or_default();
    serde_json::json!({
        "project_id": project.get("id").and_then(|v| v.as_i64()).map(|v| v.to_string()).unwrap_or_default(),
        "slug": project.get("slug").and_then(|v| v.as_str()).unwrap_or(""),
        "title": project.get("name").and_then(|v| v.as_str()).unwrap_or(""),
        "description": project.get("summary").and_then(|v| v.as_str()).unwrap_or(""),
        "icon_url": icon,
        "downloads": project.get("downloadCount").and_then(|v| v.as_u64()).unwrap_or(0),
        "follows": project.get("thumbsUpCount").and_then(|v| v.as_u64()).unwrap_or(0),
        "author": authors,
        "categories": categories,
        "versions": versions,
        "project_type": project_type,
        "source": "curseforge"
    })
}

// ---------------- 搜索 ----------------

#[tauri::command]
pub async fn search_modrinth(
    query: String,
    project_type: String,
    game_version: String,
    loader: String,
    offset: u32,
    limit: u32,
    category: Option<String>,
    order: Option<String>,
) -> ApiResp<Value> {
    to_resp(do_search(&query,&project_type,&game_version,&loader,offset,limit,category.as_deref().unwrap_or(""),order.as_deref().unwrap_or("")).await)
}

async fn do_search(
    query: &str,
    project_type: &str,
    game_version: &str,
    loader: &str,
    offset: u32,
    limit: u32,
    category: &str,
    order: &str,
) -> AppResult<Value> {
    // 去掉首尾空白和多余空格；空关键词用于“按热度浏览”
    let q: String = query.split_whitespace().collect::<Vec<_>>().join(" ");
    let browsing = q.is_empty();
    let ptype = if project_type.trim().is_empty() {
        "mod"
    } else {
        project_type.trim()
    };
    let limit = limit.clamp(1, 50);

    let mut facets: Vec<String> = vec![format!("[\"project_type:{}\"]", ptype)];
    if !game_version.trim().is_empty() && game_version.trim() != "all" {
        facets.push(format!("[\"versions:{}\"]", game_version.trim()));
    }
    if !loader.trim().is_empty() && loader.trim() != "all" && matches!(ptype,"mod"|"modpack") {
        facets.push(format!("[\"categories:{}\"]", loader.trim()));
    }
    if !category.is_empty() && category.bytes().all(|b|b.is_ascii_alphanumeric()||b"-+".contains(&b)) {
        facets.push(serde_json::json!([format!("categories:{category}")]).to_string());
    }
    let facets_str = format!("[{}]", facets.join(","));

    let url = format!(
        "{}?query={}&limit={}&offset={}&facets={}&index={}",
        project_url("/search"),
        enc(&q),
        limit,
        offset,
        enc(&facets_str),
        match order { "newest" | "updated" | "downloads" | "follows"=>order, _ if browsing=>"downloads",_=>"relevance" }
    );
    util::get_json_auto_with(&url, MODRINTH_TIMEOUT).await
}

#[tauri::command]
pub async fn get_project(project_id: String) -> ApiResp<Value> {
    let url = project_url(&format!("/project/{}", project_id.trim()));
    to_resp(util::get_json_auto_with(&url, MODRINTH_TIMEOUT).await)
}

// ---------------- CurseForge（经 MCIM 镜像，免 API Key） ----------------

#[tauri::command]
pub async fn resource_categories(source:String,project_type:String)->ApiResp<Vec<Value>>{
    let r=async{
        let mut out=Vec::new();
        if source=="curseforge" {
            let data=cf_json(&format!("{CURSEFORGE_V1}/categories?gameId={CF_GAME_ID}")).await?;
            for c in data["data"].as_array().into_iter().flatten() {
                if c["classId"]!=cf_class_id(&project_type){continue;}
                if let Some(id)=c["id"].as_u64() {
                    out.push(serde_json::json!({"id":id.to_string(),"name":c["name"],"slug":c["slug"]}));
                }
            }
        }else{
            let data=util::get_json_auto_with(&format!("{MODRINTH}/tag/category"),12).await?;
            for c in data.as_array().into_iter().flatten() {
                if c["project_type"]==project_type{
                    out.push(serde_json::json!({"id":c["name"],"name":c["name"],"slug":c["name"]}));
                }
            }
        }
        Ok::<_,AppError>(out)
    }.await;
    to_resp(r)
}

#[tauri::command]
pub async fn search_curseforge(
    query: String,
    project_type: String,
    game_version: String,
    loader: String,
    offset: u32,
    limit: u32,
    category: Option<String>,
    order: Option<String>,
) -> ApiResp<Value> {
    let r = async {
        let ptype = if project_type.trim().is_empty() {
            "mod"
        } else {
            project_type.trim()
        };
        let q = query.trim();
        let limit = limit.clamp(1, 50);
        let mut url = format!(
            "{}/mods/search?gameId={}&classId={}&index={}&pageSize={}&sortField={}&sortOrder=desc",
            CURSEFORGE_V1,
            CF_GAME_ID,
            cf_class_id(ptype),
            offset,
            limit,
            match order.as_deref(){Some("newest")=>11,Some("updated")=>3,Some("downloads")=>6,_ if q.is_empty()=>6,_=>2}
        );
        if let Some(id)=category.and_then(|s|s.parse::<u32>().ok()).filter(|n| *n>0) {
            url.push_str(&format!("&categoryId={id}"));
        }
        if !q.is_empty() {
            url.push_str(&format!("&searchFilter={}", enc(q)));
        }
        if !game_version.trim().is_empty() && game_version.trim() != "all" {
            url.push_str(&format!("&gameVersion={}", enc(game_version.trim())));
        }
        if let Some(loader_type) = cf_loader_type(loader.trim()) {
            if ptype == "mod" || ptype == "modpack" {
                url.push_str(&format!("&modLoaderType={}", loader_type));
            }
        }
        util::append_log("INFO", &format!("CurseForge 搜索: {}", url));
        let v = cf_json(&url).await?;
        let arr = v
            .get("data")
            .and_then(|d| d.as_array())
            .ok_or_else(|| AppError::api("CurseForge 返回格式异常"))?;
        let hits: Vec<Value> = arr.iter().map(|p| cf_hit_to_json(p, ptype)).collect();
        let total = v
            .get("pagination")
            .and_then(|p| p.get("totalCount"))
            .and_then(|v| v.as_u64())
            .unwrap_or(hits.len() as u64);
        Ok::<Value, AppError>(serde_json::json!({ "hits": hits, "total_hits": total }))
    }
    .await;
    to_resp(r)
}

async fn cf_project_files_raw(
    project_id: &str,
    game_version: &str,
    loader: &str,
) -> AppResult<Vec<Value>> {
    let mut url = format!(
        "{}/mods/{}/files?pageSize=50&index=0",
        CURSEFORGE_V1,
        project_id.trim()
    );
    if !game_version.trim().is_empty() && game_version.trim() != "all" {
        url.push_str(&format!("&gameVersion={}", enc(game_version.trim())));
    }
    if let Some(loader_type) = cf_loader_type(loader.trim()) {
        url.push_str(&format!("&modLoaderType={}", loader_type));
    }
    let v = cf_json(&url).await?;
    Ok(v.get("data")
        .and_then(|d| d.as_array())
        .cloned()
        .unwrap_or_default())
}

#[tauri::command]
pub async fn get_curseforge_versions(
    project_id: String,
    game_version: String,
    loader: String,
) -> ApiResp<Vec<ProjectVersion>> {
    let r = async {
        let files = cf_project_files_raw(&project_id, &game_version, &loader).await?;
        Ok::<Vec<ProjectVersion>, AppError>(
            files.iter().map(cf_file_to_version).collect(),
        )
    }
    .await;
    to_resp(r)
}

pub(super) async fn cf_file_raw(project_id: &str, file_id: &str) -> AppResult<Value> {
    type Cache = std::collections::HashMap<(u64, u64), (Instant, Value)>;
    static FILES: OnceLock<Mutex<Cache>> = OnceLock::new();
    let parse = |id: &str| id.trim().parse::<u64>().ok().filter(|n| *n > 0)
        .ok_or_else(|| AppError::param("无效的 CurseForge 项目或文件编号"));
    let key = (parse(project_id)?, parse(file_id)?);
    let cache = FILES.get_or_init(Default::default);
    if let Ok(files) = cache.lock() {
        if let Some((time, file)) = files.get(&key) {
            if time.elapsed() < Duration::from_secs(600) { return Ok(file.clone()); }
        }
    }
    let url = format!("{CURSEFORGE_V1}/mods/{}/files/{}", key.0, key.1);
    let mut result = cf_json(&url).await?;
    let file = result["data"].take();
    if file["modId"].as_u64() != Some(key.0) || file["id"].as_u64() != Some(key.1) {
        return Err(AppError::api("CurseForge 返回的项目或文件与选择不符"));
    }
    if let Ok(mut files) = cache.lock() {
        if files.len() >= 1024 { files.clear(); }
        files.insert(key, (Instant::now(), file.clone()));
    }
    Ok(file)
}

async fn cf_latest_file(project_id: &str, game_version: &str, loader: &str) -> AppResult<Value> {
    let files = cf_project_files_raw(project_id, game_version, loader).await?;
    files
        .into_iter()
        .next()
        .ok_or_else(|| AppError::api(format!("项目 {} 没有匹配版本的文件", project_id)))
}

pub(super) async fn cf_resolve_file(
    project_id: &str,
    file_id: Option<&str>,
    game_version: &str,
    loader: &str,
) -> AppResult<Value> {
    match file_id.filter(|s| !s.trim().is_empty()) {
        // 明确选择了文件时必须使用该文件。旧实现会在文件被删除/接口失败时
        // 静默改为最新文件，导致用户安装的版本与选择不一致。
        Some(id) => cf_file_raw(project_id, id).await,
        None => cf_latest_file(project_id, game_version, loader).await,
    }
}

pub(super) async fn cf_mod_name(project_id: &str) -> String {
    let url = format!("{}/mods/{}", CURSEFORGE_V1, project_id);
    cf_json(&url)
        .await
        .ok()
        .and_then(|v| {
            v.get("data")
                .and_then(|d| d.get("name"))
                .and_then(|n| n.as_str())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| project_id.to_string())
}

#[tauri::command]
pub async fn resolve_curseforge_dependencies(
    project_id: String,
    file_id: String,
    game_version: String,
    loader: String,
) -> ApiResp<Vec<DependencyChoice>> {
    let r = async {
        let file = cf_resolve_file(&project_id, Some(&file_id), &game_version, &loader).await?;
        let pv = cf_file_to_version(&file);
        let mut out = Vec::new();
        for dep in pv.dependencies {
            if dep.dependency_type == "embedded" {
                continue;
            }
            let Some(pid) = dep.project_id else { continue };
            let title = cf_mod_name(&pid).await;
            let chosen = match dep.version_id {
                Some(v) if !v.is_empty() => v,
                _ => cf_latest_file(&pid, &game_version, &loader)
                    .await
                    .ok()
                    .and_then(|f| f.get("id").and_then(|v| v.as_i64()))
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
            };
            out.push(DependencyChoice {
                project_id: pid,
                title,
                version_id: chosen,
                dependency_type: dep.dependency_type,
            });
        }
        Ok::<Vec<DependencyChoice>, AppError>(out)
    }
    .await;
    to_resp(r)
}

// ---------------- 版本列表 ----------------

pub fn parse_project_version(v: &Value) -> Option<ProjectVersion> {
    let files = v.get("files").and_then(|f| f.as_array())?;
    let primary = files
        .iter()
        .find(|f| f.get("primary").and_then(|p| p.as_bool()).unwrap_or(false))
        .or_else(|| files.first())?;
    let deps = v
        .get("dependencies")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .map(|d| crate::models::Dependency {
                    version_id: d.get("version_id").and_then(|x| x.as_str()).map(|s| s.to_string()),
                    project_id: d.get("project_id").and_then(|x| x.as_str()).map(|s| s.to_string()),
                    dependency_type: d
                        .get("dependency_type")
                        .and_then(|x| x.as_str())
                        .unwrap_or("required")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default();

    Some(ProjectVersion {
        id: v.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        name: v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
        version_number: v
            .get("version_number")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        game_versions: str_array(v.get("game_versions")),
        loaders: str_array(v.get("loaders")),
        date_published: v
            .get("date_published")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        download_url: primary
            .get("url")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        filename: primary
            .get("filename")
            .and_then(|x| x.as_str())
            .unwrap_or("mod.jar")
            .to_string(),
        sha1: primary
            .get("hashes")
            .and_then(|h| h.get("sha1"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
        file_size: primary
            .get("size")
            .and_then(|x| x.as_u64())
            .unwrap_or(0),
        downloads: v.get("downloads").and_then(|x| x.as_u64()).unwrap_or(0),
        version_type: v
            .get("version_type")
            .and_then(|x| x.as_str())
            .unwrap_or("release")
            .to_string(),
        dependencies: deps,
    })
}

fn str_array(v: Option<&Value>) -> Vec<String> {
    v.and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(|x| x.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

pub(super) async fn fetch_versions(project_id: &str, mc: &str, loader: &str) -> AppResult<Vec<ProjectVersion>> {
    let mut url = format!("{}/project/{}/version", MODRINTH, project_id);
    let mut params: Vec<String> = Vec::new();
    if !mc.trim().is_empty() {
        params.push(format!("game_versions={}", enc(&format!("[\"{}\"]", mc.trim()))));
    }
    if !loader.trim().is_empty() {
        params.push(format!("loaders={}", enc(&format!("[\"{}\"]", loader.trim()))));
    }
    if !params.is_empty() {
        url = format!("{}?{}", url, params.join("&"));
    }
    // 大型整合包的文件列表可能超过单次搜索的 8 秒预算。
    let client = util::http(25)?;
    let mirror = util::mirror_url(&url);
    let mode = util::source_mode();
    let (first, second) = if mode == "mirror" { (&mirror, &url) } else { (&url, &mirror) };
    let v = match util::get_json_retry(&client, first, 1).await {
        Ok(v) => v,
        Err(e) if mode == "official" || first == second => return Err(e),
        Err(e) => util::get_json_retry(&client, second, 1).await
            .map_err(|other| AppError::api(format!("{} | 备用源失败: {}", e.msg, other.msg)))?,
    };
    let arr = v.as_array().ok_or_else(|| AppError::api("版本列表格式异常"))?;
    Ok(arr.iter().filter_map(parse_project_version).collect())
}

#[tauri::command]
pub async fn get_project_versions(
    project_id: String,
    game_version: String,
    loader: String,
) -> ApiResp<Vec<ProjectVersion>> {
    to_resp(fetch_versions(&project_id, &game_version, &loader).await)
}

/// 供 modpack / 其他模块复用
pub async fn fetch_version_public(version_id: &str) -> AppResult<ProjectVersion> {
    let url = format!("{}/version/{}", MODRINTH, version_id);
    let v = util::get_json_auto_with(&url, MODRINTH_TIMEOUT).await?;
    parse_project_version(&v).ok_or_else(|| AppError::api("版本详情缺失文件"))
}

// ---------------- 安装 ----------------

fn target_dir(version: &str, project_type: &str) -> AppResult<PathBuf> {
    let folder = match project_type {
        "resourcepack" => "resourcepacks",
        "shader" => "shaderpacks",
        "datapack" => "saves",
        _ => "mods",
    };
    super::library::writable_folder(version, folder)
}

pub struct InstallOutcome {
    pub installed: Vec<String>,
    pub warnings: Vec<String>,
}

pub(super) async fn download_project_file(
    app: Option<&AppHandle>,
    pv: &ProjectVersion,
    dir: &Path,
    force: bool,
) -> AppResult<String> {
    if pv.download_url.is_empty() {
        return Err(AppError::api(format!("{} 没有可用下载文件", pv.name)));
    }
    util::ensure_dir(dir)?;
    let dest = dir.join(util::sanitize(&pv.filename));
    let name = pv.filename.clone();
    let expected = if pv.sha1.is_empty() {
        None
    } else {
        Some(pv.sha1.as_str())
    };
    if dest.exists() && !force {
        if let Some(h) = expected {
            if !util::file_matches(&dest, Some(h)) {
                return Err(AppError::param(format!(
                    "同名文件已存在且 SHA1 不一致：{}，请确认覆盖",
                    name
                )));
            }
        }
    }
    if force && dest.exists() {
        let _ = fs::remove_file(&dest);
    }
    util::download_many(
        app.cloned(),
        "mod",
        vec![
            DlTask::new(
                pv.download_url.clone(),
                dest,
                expected.map(|s| s.to_string()),
                name.clone(),
            )
            .with_size(pv.file_size)
            .with_aria2(),
        ],
    )
    .await?;
    Ok(name)
}

/// 安装 project（含 required 依赖递归），project 可为 id 或 slug
pub async fn install_project_full(
    app: Option<&AppHandle>,
    project: &str,
    version_id: Option<String>,
    target_version: &str,
    mc: &str,
    loader: &str,
    project_type: &str,
    with_required: bool,
    with_optional: bool,
    force: bool,
) -> AppResult<InstallOutcome> {
    if target_version.trim().is_empty() {
        return Err(AppError::param("请先选择要安装到的游戏版本"));
    }
    let instance = if project_type == "mod" && version_id.is_some() {
        Some(mod_files::installed_instance(target_version)?)
    } else { None };
    let (mc, loader) = instance.as_ref().map_or((mc, loader), |v| (v.game_version.as_str(), v.loader.as_str()));
    let dir = target_dir(target_version, project_type)?;
    let mut queue: Vec<(String, Option<String>, u32)> = vec![(project.to_string(), version_id, 0)];
    let mut visited: Vec<String> = Vec::new();
    let mut installed: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    while let Some((pid, vid, depth)) = queue.pop() {
        if depth > 6 {
            warnings.push(format!("依赖层级过深，已跳过 {}", pid));
            continue;
        }
        if visited.contains(&pid) {
            continue;
        }
        visited.push(pid.clone());

        let pv = match vid {
            Some(id) if !id.is_empty() => {
                if depth == 0 && instance.is_some() {
                    mod_files::modrinth_file(&pid, &id).await?
                } else {
                    fetch_version_public(&id).await?
                }
            }
            _ => {
                let list = fetch_versions(&pid, mc, loader).await?;
                match list.first() {
                    Some(v) => v.clone(),
                    None => {
                        let msg = format!("{} 没有匹配 {} / {} 的文件", pid, mc, loader);
                        if depth == 0 {
                            return Err(AppError::api(msg));
                        }
                        warnings.push(msg);
                        continue;
                    }
                }
            }
        };
        if depth == 0 && instance.is_some() {
            mod_files::validate_compatibility(&pv, mc, loader)?;
        }
        if target_dir(target_version, project_type)? != dir {
            return Err(AppError::param("此实例的游戏目录已更改，请重新选择安装目标"));
        }

        if let Some(h) = app {
            let _ = h.emit(
                "download-state",
                serde_json::json!({ "stage": "mod", "msg": format!("下载 {}", pv.name) }),
            );
        }
        match download_project_file(app, &pv, &dir, force).await {
            Ok(f) => installed.push(f),
            Err(e) => {
                // 同名文件冲突需要让前端弹窗确认，直接向上传递
                if e.code == 400 && e.msg.contains("同名文件") {
                    return Err(e);
                }
                // 根项目失败不能伪装成“安装成功，安装了 0 个文件”；
                // 只有依赖失败才允许记录警告后继续。
                if depth == 0 {
                    return Err(e);
                }
                warnings.push(format!("{} 下载失败: {}", pv.name, e.msg));
                continue;
            }
        }

        for d in &pv.dependencies {
            match d.dependency_type.as_str() {
                "required" if with_required => {
                    if let Some(pid) = &d.project_id {
                        queue.push((pid.clone(), d.version_id.clone(), depth + 1));
                    }
                }
                "optional" if with_optional => {
                    if let Some(pid) = &d.project_id {
                        queue.push((pid.clone(), d.version_id.clone(), depth + 1));
                    }
                }
                "optional" => {
                    warnings.push(format!(
                        "可选依赖 {}（未自动下载，可手动安装）",
                        d.project_id.clone().unwrap_or_default()
                    ));
                }
                "incompatible" => {
                    warnings.push(format!(
                        "不兼容依赖 {}（请勿同时安装）",
                        d.project_id.clone().unwrap_or_default()
                    ));
                }
                _ => {}
            }
        }
    }

    Ok(InstallOutcome {
        installed,
        warnings,
    })
}

#[tauri::command]
pub async fn install_mod(
    app: AppHandle,
    project_id: String,
    version_id: String,
    target_version: String,
    game_version: String,
    loader: String,
    project_type: String,
    with_required: bool,
    with_optional: bool,
    force: bool,
) -> ApiResp<Value> {
    let ptype = if project_type.trim().is_empty() {
        "mod"
    } else {
        project_type.as_str()
    };
    let vid = if version_id.trim().is_empty() {
        None
    } else {
        Some(version_id.clone())
    };
    let r = install_project_full(
        Some(&app),
        &project_id,
        vid,
        &target_version,
        &game_version,
        &loader,
        ptype,
        with_required,
        with_optional,
        force,
    )
    .await;
    to_resp(r.map(|o| {
        serde_json::json!({
            "installed": o.installed,
            "warnings": o.warnings
        })
    }))
}

// ---------------- CurseForge 安装 ----------------

async fn install_curseforge_project_full(
    app: Option<&AppHandle>,
    project_id: &str,
    file_id: Option<String>,
    target_version: &str,
    mc: &str,
    loader: &str,
    project_type: &str,
    with_required: bool,
    with_optional: bool,
    force: bool,
) -> AppResult<InstallOutcome> {
    if target_version.trim().is_empty() {
        return Err(AppError::param("请先选择要安装到的游戏版本"));
    }
    let instance = if project_type == "mod" && file_id.is_some() {
        Some(mod_files::installed_instance(target_version)?)
    } else { None };
    let (mc, loader) = instance.as_ref().map_or((mc, loader), |v| (v.game_version.as_str(), v.loader.as_str()));
    let root_dir = target_dir(target_version, project_type)?;
    let mut queue: Vec<(String, Option<String>, u32, String)> =
        vec![(project_id.to_string(), file_id, 0, project_type.to_string())];
    let mut visited: Vec<String> = Vec::new();
    let mut installed = Vec::new();
    let mut warnings = Vec::new();

    while let Some((pid, fid, depth, ptype)) = queue.pop() {
        if depth > 6 {
            warnings.push(format!("依赖层级过深，已跳过 {}", pid));
            continue;
        }
        if visited.contains(&pid) {
            continue;
        }
        visited.push(pid.clone());

        let file = match cf_resolve_file(&pid, fid.as_deref(), mc, loader).await {
            Ok(f) => f,
            Err(e) => {
                if depth == 0 {
                    return Err(e);
                }
                warnings.push(format!("{}: {}", pid, e.msg));
                continue;
            }
        };
        let pv = cf_file_to_version(&file);
        if depth == 0 && instance.is_some() {
            mod_files::validate_compatibility(&pv, mc, loader)?;
        }
        if pv.download_url.is_empty() {
            let msg = format!("{} 没有可用下载地址", pv.name);
            if depth == 0 {
                return Err(AppError::api(msg));
            }
            warnings.push(msg);
            continue;
        }
        let dir = target_dir(target_version, &ptype)?;
        if dir.parent() != root_dir.parent() {
            return Err(AppError::param("此实例的游戏目录已更改，请重新选择安装目标"));
        }
        if let Some(h) = app {
            let _ = h.emit(
                "download-state",
                serde_json::json!({ "stage": "mod", "msg": format!("下载 {}", pv.name) }),
            );
        }
        match download_project_file(app, &pv, &dir, force).await {
            Ok(f) => installed.push(f),
            Err(e) if e.code == 400 && e.msg.contains("同名文件") => return Err(e),
            Err(e) => {
                if depth == 0 {
                    return Err(e);
                }
                warnings.push(format!("{} 下载失败: {}", pv.name, e.msg));
                continue;
            }
        }

        for dep in &pv.dependencies {
            match dep.dependency_type.as_str() {
                "required" if with_required => {
                    if let Some(pid) = &dep.project_id {
                        queue.push((pid.clone(), dep.version_id.clone(), depth + 1, "mod".into()));
                    }
                }
                "optional" if with_optional => {
                    if let Some(pid) = &dep.project_id {
                        queue.push((pid.clone(), dep.version_id.clone(), depth + 1, "mod".into()));
                    }
                }
                "optional" => warnings.push(format!(
                    "可选依赖 {}（未自动下载）",
                    dep.project_id.clone().unwrap_or_default()
                )),
                "incompatible" => warnings.push(format!(
                    "不兼容依赖 {}（请勿同时安装）",
                    dep.project_id.clone().unwrap_or_default()
                )),
                _ => {}
            }
        }
    }
    Ok(InstallOutcome {
        installed,
        warnings,
    })
}

#[tauri::command]
pub async fn install_curseforge(
    app: AppHandle,
    project_id: String,
    file_id: String,
    target_version: String,
    game_version: String,
    loader: String,
    project_type: String,
    with_required: bool,
    with_optional: bool,
    force: bool,
) -> ApiResp<Value> {
    let ptype = if project_type.trim().is_empty() {
        "mod"
    } else {
        project_type.trim()
    };
    let fid = if file_id.trim().is_empty() {
        None
    } else {
        Some(file_id)
    };
    let r = install_curseforge_project_full(
        Some(&app),
        &project_id,
        fid,
        &target_version,
        &game_version,
        &loader,
        ptype,
        with_required,
        with_optional,
        force,
    )
    .await;
    to_resp(r.map(|o| serde_json::json!({ "installed": o.installed, "warnings": o.warnings })))
}

/// CurseForge 与本地 ZIP 共用清单解析、文件校验和独立版本提交。
#[tauri::command]
pub async fn install_curseforge_modpack(
    app: AppHandle,
    project_id: String,
    file_id: String,
    pack_name: Option<String>,
    defer_assets: Option<bool>,
    optional: Option<Vec<String>>,
) -> ApiResp<String> {
    modpack::install_remote(app, "curseforge", project_id, file_id, pack_name, defer_assets.unwrap_or(false), optional).await
}

/// 按 slug 安装（Fabric API 自动安装使用）
pub async fn install_mod_by_slug(
    app: &AppHandle,
    slug: &str,
    target_version: &str,
    mc: &str,
    loader: &str,
) -> AppResult<Vec<String>> {
    let outcome = install_project_full(
        Some(app),
        slug,
        None,
        target_version,
        mc,
        loader,
        "mod",
        true,
        false,
        false,
    )
    .await?;
    if outcome.installed.is_empty() {
        return Err(AppError::api(format!(
            "未找到 {} 的可用文件: {}",
            slug,
            outcome.warnings.join("; ")
        )));
    }
    Ok(outcome.installed)
}

/// 解析依赖，供前端在安装前弹窗展示“可选依赖 / 不兼容项”
#[tauri::command]
pub async fn resolve_dependencies(
    project_id: String,
    version_id: String,
    game_version: String,
    loader: String,
) -> ApiResp<Vec<DependencyChoice>> {
    let r = async {
        let pv = if version_id.trim().is_empty() {
            let list = fetch_versions(&project_id, &game_version, &loader).await?;
            list.into_iter()
                .next()
                .ok_or_else(|| AppError::api("没有匹配当前加载器的文件"))?
        } else {
            fetch_version_public(&version_id).await?
        };
        let mut out = Vec::new();
        for d in &pv.dependencies {
            if d.dependency_type == "embedded" {
                continue;
            }
            let Some(pid) = d.project_id.clone() else {
                continue;
            };
            let url = format!("{}/project/{}", MODRINTH, pid);
            let title = util::get_json_auto_with(&url, MODRINTH_TIMEOUT)
                .await
                .ok()
                .and_then(|v| v.get("title").and_then(|x| x.as_str()).map(|s| s.to_string()))
                .unwrap_or_else(|| pid.clone());
            let chosen = match d.version_id.clone() {
                Some(v) if !v.is_empty() => v,
                _ => fetch_versions(&pid, &game_version, &loader)
                    .await
                    .ok()
                    .and_then(|list| list.first().map(|v| v.id.clone()))
                    .unwrap_or_default(),
            };
            out.push(DependencyChoice {
                project_id: pid,
                title,
                version_id: chosen,
                dependency_type: d.dependency_type.clone(),
            });
        }
        Ok::<Vec<DependencyChoice>, AppError>(out)
    }
    .await;
    to_resp(r)
}

// ---------------- 本地 Mod 管理 ----------------

fn is_broken_jar(p: &Path) -> bool {
    let f = match fs::File::open(p) {
        Ok(f) => f,
        Err(_) => return true,
    };
    zip::ZipArchive::new(f).is_err()
}

#[tauri::command]
pub fn list_mods(version: String) -> ApiResp<Vec<LocalMod>> {
    let dir = match super::library::runtime_folder(&version, "mods") {
        Ok(dir) => dir,
        Err(e) => return to_resp(Err(e)),
    };
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            if !e.file_type().is_ok_and(|m| m.is_file()) {
                continue;
            }
            let file = e.file_name().to_string_lossy().to_string();
            let lower = file.to_lowercase();
            if !lower.ends_with(".jar") && !lower.ends_with(".jar.disabled") {
                continue;
            }
            let enabled = lower.ends_with(".jar");
            let path = e.path();
            let name = file
                .trim_end_matches(".disabled")
                .trim_end_matches(".jar")
                .to_string();
            out.push(LocalMod {
                file,
                name,
                size: e.metadata().map(|m| m.len()).unwrap_or(0),
                enabled,
                broken: is_broken_jar(&path),
            });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    ApiResp::ok(out)
}

#[tauri::command]
pub fn toggle_mod(version: String, file: String, enable: bool) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let dir = super::library::writable_folder(&version, "mods")?;
        if !super::library::mod_file(&file) {return Err(AppError::param("Mod 文件名无效"));}
        let src = dir.join(&file);
        if !src.exists() {
            return Err(AppError::param("Mod 文件不存在"));
        }
        let disabled = file.to_lowercase().ends_with(".disabled");
        if enable != disabled { return Ok(()); }
        let new_name = if enable { file[..file.len()-9].to_owned() } else { format!("{}.disabled",file) };
        let dst = dir.join(new_name);
        if dst.exists() && dst != src {
            return Err(AppError::param("目标文件已存在"));
        }
        fs::rename(&src, &dst)?;
        Ok(())
    })();
    to_resp(r)
}

#[tauri::command]
pub fn delete_mod(version: String, file: String) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        if !super::library::mod_file(&file) {return Err(AppError::param("Mod 文件名无效"));}
        let p = super::library::writable_folder(&version, "mods")?.join(&file);
        if !p.exists() {
            return Err(AppError::param("Mod 文件不存在"));
        }
        fs::remove_file(p)?;
        Ok(())
    })();
    to_resp(r)
}

/// 版本目录下指定文件夹的文件列表（材质/光影/投影/存档等）
#[tauri::command]
pub fn list_folder_files(version: String, folder: String) -> ApiResp<Vec<FolderEntry>> {
    let allowed = ["mods", "resourcepacks", "shaderpacks", "schematics", "saves", "screenshots"];
    if !allowed.contains(&folder.as_str()) {
        return ApiResp::err(400, "不支持的目录类型");
    }
    let dir = match super::library::runtime_folder(&version, &folder) {
        Ok(dir) => dir,
        Err(e) => return to_resp(Err(e)),
    };
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            if !e.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            let file = e.file_name().to_string_lossy().to_string();
            let path = e.path();
            let lower = file.to_lowercase();
            let broken = lower.ends_with(".jar") && is_broken_jar(&path);
            let name = file
                .trim_end_matches(".disabled")
                .trim_end_matches(".jar")
                .to_string();
            out.push(FolderEntry {
                file,
                name,
                size: e.metadata().map(|m| m.len()).unwrap_or(0),
                broken,
            });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    ApiResp::ok(out)
}

async fn post_json(
    client: &reqwest::Client,
    url: &str,
    body: &Value,
) -> AppResult<Value> {
    let resp = client.post(url).json(body).send().await?;
    if !resp.status().is_success() {
        return Err(AppError::api(format!("HTTP {} @ {}", resp.status(), url)));
    }
    Ok(resp.json::<Value>().await?)
}

/// 通过 Modrinth 指纹检测 Mod 更新
#[tauri::command]
pub async fn check_mod_updates(
    version: String,
    game_version: String,
    loader: String,
) -> ApiResp<Value> {
    let r = async {
        if super::profile::read(&version).disable_mod_updates {return Err(AppError::param("此版本已关闭 Mod 更新"));}
        let dir = super::library::runtime_folder(&version, "mods")?;
        let mut hashes: Vec<String> = Vec::new();
        let mut files: Vec<(String, String)> = Vec::new();
        if let Ok(rd) = fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if !super::library::mod_file(&name) || !e.file_type().is_ok_and(|ty|ty.is_file()) {
                    continue;
                }
                if let Some(h) = util::sha1_file(&e.path()) {
                    hashes.push(h.clone());
                    files.push((h, name));
                }
            }
        }
        if hashes.is_empty() {
            return Ok::<Value, AppError>(serde_json::json!({ "updates": [] }));
        }
        let body = serde_json::json!({
            "hashes": hashes,
            "algorithm": "sha1",
            "loaders": if loader.is_empty() { Vec::<String>::new() } else { vec![loader] },
            "game_versions": if game_version.is_empty() { Vec::<String>::new() } else { vec![game_version] }
        });
        let client = util::http(MODRINTH_TIMEOUT)?;
        let map = match post_json(&client, &format!("{}/version_files/update", MODRINTH), &body).await {
            Ok(v) => v,
            Err(e) => {
                let mirror = format!("{}/version_files/update", util::mirror_url(MODRINTH));
                post_json(&client, &mirror, &body)
                    .await
                    .map_err(|e2| AppError::api(format!("{} | 镜像失败: {}", e.msg, e2.msg)))?
            }
        };
        let mut updates = Vec::new();
        if let Some(obj) = map.as_object() {
            for (hash, v) in obj {
                let Some((_, file)) = files.iter().find(|(h, _)| h == hash) else {
                    continue;
                };
                let primary = v
                    .get("files")
                    .and_then(|f| f.as_array())
                    .and_then(|a| a.iter().find(|f| f.get("primary").and_then(|p| p.as_bool()).unwrap_or(false)))
                    .or_else(|| v.get("files").and_then(|f| f.as_array()).and_then(|a| a.first()));
                let Some(release) = parse_project_version(v) else {continue};
                if release.sha1.is_empty() || release.sha1.eq_ignore_ascii_case(hash) ||
                    !release.filename.to_lowercase().ends_with(".jar") ||
                    v["files"].as_array().is_some_and(|fs|fs.iter().any(|f|f["hashes"]["sha1"]==*hash)) {continue;}
                updates.push(serde_json::json!({
                    "file": file,
                    "version_id": release.id,
                    "channel": release.version_type,
                    "expected": hash,
                    "version_number": v.get("version_number").and_then(|x| x.as_str()).unwrap_or(""),
                    "download_url": primary.and_then(|f| f.get("url")).and_then(|x| x.as_str()).unwrap_or(""),
                    "filename": primary.and_then(|f| f.get("filename")).and_then(|x| x.as_str()).unwrap_or("")
                }));
            }
        }
        Ok::<Value, AppError>(serde_json::json!({ "updates": updates, "checked": files.len(), "identified":map.as_object().map(|m| m.len()).unwrap_or(0) }))
    }
    .await;
    to_resp(r)
}

/// 删除版本目录下指定文件夹中的文件（危险操作，前端必须二次确认）
#[tauri::command]
pub fn delete_folder_file(version: String, folder: String, file: String) -> ApiResp<()> {
    let allowed = ["mods", "resourcepacks", "shaderpacks", "schematics", "saves", "screenshots"];
    if !allowed.contains(&folder.as_str()) {
        return ApiResp::err(400, "不支持的目录类型");
    }
    let r = (|| -> AppResult<()> {
        let dir = super::library::writable_folder(&version, &folder)?;
        if !super::library::leaf(&file) {
            return Err(AppError::param("非法文件名"));
        }
        let target = dir.join(file);
        if !target.is_file() {
            return Err(AppError::param("文件不存在"));
        }
        fs::remove_file(target)?;
        Ok(())
    })();
    to_resp(r)
}

/// 拖拽导入 jar 到指定版本的 mods
#[tauri::command]
pub fn import_jar(path: String, target_version: String) -> ApiResp<String> {
    to_resp(super::library::import_file(&target_version, "mods", Path::new(path.trim())))
}
