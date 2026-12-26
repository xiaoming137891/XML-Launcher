//! Download original archives and install local or online packs through the same importer.
mod export;
mod import;
mod manifest;
pub use export::*;
use import::unpack;

use crate::commands::{download, version};
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::ProjectVersion;
use crate::util::{self, DlTask};
use futures_util::{stream, StreamExt, TryStreamExt};
use manifest::{normal_path, Manifest};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

// Preparation and extraction use fresh directories. Only discard directories
// created for this job. Never clean up by sweeping similarly named versions.
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> AppResult<Self> {
        let parent = util::launcher_dir().join("tmp");
        util::ensure_dir(&parent)?;
        let path = parent.join(format!("pack-{}", Uuid::new_v4()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn notify(app: &AppHandle, stage: &str, msg: &str) {
    let _ = app.emit("download-state", json!({"stage":stage,"msg":msg}));
}
fn complete(app: &AppHandle, result: AppResult<String>, action: &str) -> ApiResp<String> {
    match &result {
        Ok(_) => notify(app, "done", action),
        Err(e) => notify(app, "error", &e.msg),
    }
    to_resp(result)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() < 100
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn valid_sha1(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn pinned_cf(pid: &str, fid: &str) -> AppResult<ProjectVersion> {
    let file = download::cf_file_raw(pid, fid).await?;
    let pv = download::cf_file_to_version(&file);
    if pv.id != fid
        || file["modId"]
            .as_u64()
            .is_some_and(|id| id.to_string() != pid)
    {
        return Err(AppError::api(format!(
            "CurseForge 返回的文件与所选项目不符：{pid}/{fid}"
        )));
    }
    Ok(pv)
}

async fn archive(app: &AppHandle, source: &str, pid: &str, fid: &str) -> AppResult<PathBuf> {
    if !valid_id(pid) || !valid_id(fid) {
        return Err(AppError::param("请选择有效的整合包和文件"));
    }
    notify(app, "modpack", "正在读取整合包文件信息");
    let pv = match source {
        "curseforge" => pinned_cf(pid, fid).await?,
        "modrinth" => {
            let json =
                util::get_json_auto_with(&format!("{}/version/{}", download::MODRINTH, fid), 15)
                    .await?;
            if json["project_id"] != pid || json["id"] != fid {
                return Err(AppError::api(
                    "Modrinth 返回的项目或文件与选择不符，请刷新列表",
                ));
            }
            download::parse_project_version(&json)
                .ok_or_else(|| AppError::api("此整合包版本没有下载文件"))?
        }
        _ => return Err(AppError::param("无法识别整合包来源")),
    };
    let file = util::sanitize(&pv.filename);
    if !file.to_lowercase().ends_with(if source == "modrinth" {
        ".mrpack"
    } else {
        ".zip"
    }) || !pv.download_url.starts_with("https://")
    {
        return Err(AppError::api(
            "此文件不是可下载的客户端整合包，请换一个版本或从项目页下载后导入",
        ));
    }
    if !valid_sha1(&pv.sha1) {
        return Err(AppError::api(
            "整合包缺少完整性校验值，请从项目页下载后导入",
        ));
    }
    let dir = util::launcher_dir()
        .join("download_cache")
        .join(source)
        .join(fid);
    util::ensure_dir(&dir)?;
    let dest = normal_path(&dir, &file)?;
    let _guard = ARCHIVE_LOCK.lock().await;
    util::download_verified_zip(
        Some(app.clone()),
        "modpack",
        &pv.download_url,
        &dest,
        Some(&pv.sha1),
        &file,
        pv.file_size,
    )
    .await?;
    Ok(dest)
}

static ARCHIVE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn save_copy(source: &Path, directory: &Path) -> AppResult<String> {
    let name = source
        .file_name()
        .ok_or_else(|| AppError::param("文件名无效"))?;
    if !directory.is_dir() || !directory.is_absolute() {
        return Err(AppError::param("请选择可写的保存目录"));
    }
    let dest = directory.join(name);
    let mut input = File::open(source)?;
    let mut output = new_output(&dest)?;
    if let Err(e) = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all()) {
        drop(output);
        let _ = fs::remove_file(&dest);
        return Err(e.into());
    }
    Ok(dest.to_string_lossy().into_owned())
}

fn new_output(dest: &Path) -> AppResult<File> {
    File::create_new(dest).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            AppError::param(format!("已存在同名文件，请另选目录：{}", dest.display()))
        } else {
            e.into()
        }
    })
}

#[tauri::command]
pub async fn download_modpack(
    app: AppHandle,
    source: String,
    project_id: String,
    version_id: String,
    directory: String,
) -> ApiResp<String> {
    let result = async {
        let downloaded = archive(&app, &source, &project_id, &version_id).await?;
        tokio::task::spawn_blocking(move || save_copy(&downloaded, Path::new(&directory)))
            .await
            .map_err(|e| AppError::inner(e.to_string()))?
    }
    .await;
    complete(&app, result, "整合包原文件已保存")
}

#[tauri::command]
pub async fn install_modpack(
    app: AppHandle,
    project_id: String,
    version_id: String,
    pack_name: Option<String>,
    defer_assets: Option<bool>,
    optional: Option<Vec<String>>,
) -> ApiResp<String> {
    install_remote(
        app,
        "modrinth",
        project_id,
        version_id,
        pack_name,
        defer_assets.unwrap_or(false),
        optional,
    )
    .await
}

pub(super) async fn install_remote(
    app: AppHandle,
    source: &str,
    pid: String,
    fid: String,
    name: Option<String>,
    defer_assets: bool,
    optional: Option<Vec<String>>,
) -> ApiResp<String> {
    let result = async {
        let file = archive(&app, source, &pid, &fid).await?;
        install(&app, file, name, defer_assets, optional).await
    }
    .await;
    complete(&app, result, "整合包已安装")
}

#[tauri::command]
pub async fn install_local_modpack(
    app: AppHandle,
    path: String,
    defer_assets: Option<bool>,
    optional: Option<Vec<String>>,
    pack_name: Option<String>,
) -> ApiResp<String> {
    let file = PathBuf::from(path.trim());
    let ext = file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_lowercase();
    if !file.is_file() || !matches!(ext.as_str(), "zip" | "mrpack") {
        return ApiResp::err(400, "请选择 .mrpack 或 .zip 格式的整合包");
    }
    let result = install(
        &app,
        file,
        pack_name,
        defer_assets.unwrap_or(false),
        optional,
    )
    .await;
    complete(&app, result, "整合包已导入")
}

fn extract(path: &Path, root: &Path) -> AppResult<Manifest> {
    unpack(path, root, false)
}

fn optional_key(f: &Value, cf: bool) -> Option<String> {
    if cf {
        (f["required"] == false).then(|| format!("cf:{}:{}", f["projectID"], f["fileID"]))
    } else {
        (f["env"]["client"] == "optional")
            .then(|| format!("mr:{}", f["path"].as_str().unwrap_or("")))
    }
}

fn include_file(f: &Value, cf: bool, optional: &Option<HashSet<String>>) -> bool {
    optional_key(f, cf).is_none_or(|key| optional.as_ref().map_or(!cf, |set| set.contains(&key)))
}

#[tauri::command]
pub async fn inspect_modpack(
    app: AppHandle,
    path: Option<String>,
    source: Option<String>,
    project_id: Option<String>,
    version_id: Option<String>,
) -> ApiResp<Value> {
    let remote = path.is_none();
    let result=async {
        let file=match path {
            Some(local)=>{
                let p=PathBuf::from(local);
                if !p.is_file() || !matches!(p.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),"mrpack"|"zip"){
                    return Err(AppError::param("请选择 .mrpack 或 .zip 文件"));
                }
                p
            }
            None=>archive(&app,source.as_deref().unwrap_or(""),project_id.as_deref().unwrap_or(""),version_id.as_deref().unwrap_or("")).await?,
        };
        let pack=tokio::task::spawn_blocking(move || {
            let tmp=Scratch::new()?;
            unpack(&file,&tmp.0,true)
        }).await.map_err(|e|AppError::inner(e.to_string()))??;
        let mut optional=Vec::new();
        for f in &pack.mr {
            if let Some(key)=optional_key(f,false) {
                optional.push(json!({"key":key,"name":f["path"],"selected":true}));
            }
        }
        for f in &pack.cf {
            if let Some(key)=optional_key(f,true){
                let pid=cf_id(&f["projectID"])?;
                let fid=cf_id(&f["fileID"])?;
                optional.push(json!({"key":key,"name":format!("CurseForge {pid} · {fid}"),"selected":false}));
            }
        }
        Ok(json!({"name":pack.title,"minecraft":pack.mc,"loader":pack.loader,"loaderVersion":pack.version,"optional":optional}))
    }.await;
    if remote {
        match &result {
            Ok(_) => notify(&app, "done", "已读取整合包清单"),
            Err(e) => notify(&app, "error", &e.msg),
        }
    }
    to_resp(result)
}

fn mr_task(f: &Value, dir: &Path) -> AppResult<Option<DlTask>> {
    if f["env"]["client"] == "unsupported" {
        return Ok(None);
    }
    let path = f["path"].as_str().unwrap_or_default();
    let dest = normal_path(dir, path)?;
    let mut urls = f["downloads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|s| s.starts_with("https://"));
    let first = urls
        .next()
        .ok_or_else(|| AppError::param(format!("整合包文件 {path} 缺少 HTTPS 下载地址")))?;
    let sha = f["hashes"]["sha1"].as_str().unwrap_or_default();
    if !valid_sha1(sha) {
        return Err(AppError::param(format!(
            "整合包文件 {path} 缺少 SHA-1 校验值"
        )));
    }
    let mut task = DlTask::new(first, dest, Some(sha.to_ascii_lowercase()), path)
        .with_size(f["fileSize"].as_u64().unwrap_or(0));
    for url in urls {
        task = task.with_alt(url);
    }
    Ok(Some(task))
}

fn cf_id(v: &Value) -> AppResult<String> {
    v.as_u64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| *n > 0)
        .map(|n| n.to_string())
        .ok_or_else(|| AppError::param("CurseForge 文件缺少项目 ID 或文件 ID"))
}

async fn cf_task(f: &Value, dir: &Path) -> AppResult<DlTask> {
    let pid = cf_id(&f["projectID"])?;
    let fid = cf_id(&f["fileID"])?;
    let pv = pinned_cf(&pid, &fid)
        .await
        .map_err(|e| AppError::api(format!("无法获取整合包依赖 {pid}/{fid}，请重试：{}", e.msg)))?;
    if pv.filename.is_empty() || !pv.download_url.starts_with("https://") || !valid_sha1(&pv.sha1) {
        return Err(AppError::api(format!(
            "依赖 {pid}/{fid} 缺少下载地址或校验值，请更换整合包版本"
        )));
    }
    let folder = if pv.filename.to_lowercase().ends_with(".jar") {
        "mods"
    } else {
        let p = download::cf_json(&format!("{}/mods/{}", download::CURSEFORGE_V1, pid)).await?;
        match p["data"]["classId"].as_u64() {
            Some(12) => "resourcepacks",
            Some(6552) => "shaderpacks",
            Some(6) => "mods",
            _ => {
                return Err(AppError::api(format!(
                    "无法识别依赖 {} 的安装位置",
                    pv.filename
                )))
            }
        }
    };
    let dest = normal_path(&dir.join(folder), &util::sanitize(&pv.filename))?;
    Ok(DlTask::new(pv.download_url, dest, Some(pv.sha1), pv.filename).with_size(pv.file_size))
}

// Only keep completed, verified files from an interrupted pack, never partial
// downloads. Restore into the staging tree so normal SHA-1 checks run again.
fn retry_files(cache: &Path, tasks: &[DlTask], save: bool) {
    if save && fs::create_dir_all(cache).is_err() {
        return;
    }
    if !cache.is_dir() {
        return;
    }
    for task in tasks {
        let Some(hash) = task.sha1.as_deref().filter(|h| valid_sha1(h)) else {
            continue;
        };
        let cached = cache.join(hash.to_ascii_lowercase());
        let (from, to) = if save {
            (&task.dest, &cached)
        } else {
            (&cached, &task.dest)
        };
        if !from.symlink_metadata().is_ok_and(|m| m.is_file())
            || !util::file_matches(from, Some(hash))
        {
            continue;
        }
        if let Some(parent) = to.parent() {
            if fs::create_dir_all(parent).is_err() {
                continue;
            }
        }
        if fs::rename(from, to).is_err() && fs::copy(from, to).is_ok() {
            let _ = fs::remove_file(from);
        }
    }
    if save {
        let mut entries: Vec<_> = fs::read_dir(cache)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| valid_sha1(&e.file_name().to_string_lossy()))
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                m.is_file()
                    .then_some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        entries.sort_unstable_by_key(|e| std::cmp::Reverse(e.0));
        let mut total = 0;
        for (modified, size, path) in entries {
            if total + size > 1024 * 1024 * 1024
                || modified.elapsed().is_ok_and(|t| t.as_secs() > 7 * 86400)
            {
                let _ = fs::remove_file(path);
            } else {
                total += size;
            }
        }
    }
}

async fn dependencies(
    app: &AppHandle,
    pack: &Manifest,
    dir: &Path,
    chosen: Option<Vec<String>>,
) -> AppResult<()> {
    let optional = chosen.map(|keys| keys.into_iter().collect::<HashSet<_>>());
    let mut tasks = Vec::new();
    for file in &pack.mr {
        if !include_file(file, false, &optional) {
            continue;
        }
        if let Some(task) = mr_task(file, dir)? {
            tasks.push(task);
        }
    }
    let files: Vec<_> = pack
        .cf
        .iter()
        .filter(|f| include_file(f, true, &optional))
        .collect();
    if !files.is_empty() {
        let total = files.len();
        let mut requests = Vec::with_capacity(total);
        for file in files {
            requests.push(cf_task(file, dir));
        }
        let mut metadata = stream::iter(requests).buffer_unordered(6);
        let mut done = 0;
        while let Some(task) = metadata.try_next().await? {
            tasks.push(task);
            done += 1;
            let _ = app.emit(
                "download-progress",
                json!({"stage":"pack-files","done":done,"total":total,"name":"获取整合包文件清单"}),
            );
        }
    }
    let mut names = HashSet::new();
    for task in &tasks {
        if !names.insert(task.dest.to_string_lossy().to_lowercase()) {
            return Err(AppError::param(format!(
                "整合包包含重复文件：{}",
                task.name
            )));
        }
    }
    let cache = util::launcher_dir()
        .join("download_cache")
        .join("pack-retry");
    retry_files(&cache, &tasks, false);
    let result = util::download_many(Some(app.clone()), "modpack", tasks.clone()).await;
    if result.is_err() {
        retry_files(&cache, &tasks, true);
    }
    result
}

// Publish only completed files. Never touch an existing game version, even if its
// name matches the pack's base game or loader. Actionable errors keep the original intact.
fn publish_libraries(from: &Path, to: &Path) -> AppResult<()> {
    if !from.is_dir() {
        return Ok(());
    }
    util::ensure_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let ty = entry.file_type()?;
        if ty.is_dir() {
            publish_libraries(&entry.path(), &target)?;
        } else if ty.is_file() && !target.exists() {
            fs::rename(entry.path(), target)?;
        }
    }
    Ok(())
}

async fn install(
    app: &AppHandle,
    path: PathBuf,
    requested: Option<String>,
    defer_assets: bool,
    optional: Option<Vec<String>>,
) -> AppResult<String> {
    notify(app, "modpack", "正在校验并读取整合包");
    let tmp = Scratch::new()?;
    let root = tmp.0.clone();
    let pack = tokio::task::spawn_blocking(move || extract(&path, &root))
        .await
        .map_err(|e| AppError::inner(e.to_string()))??;
    let _lock = version::INSTALL_LOCK.lock().await;
    install_prepared(app, pack, requested, defer_assets, optional).await
}

// Hold the same install lock across copying the local data and publishing the
// new runtime. The original directory is never used as a staging destination.
#[tauri::command]
pub async fn migrate_loader(
    app: AppHandle,
    version: String,
    loader: String,
    loader_version: String,
    name: String,
    mods: bool,
    worlds: bool,
) -> ApiResp<String> {
    let result = async {
        let _lock = version::INSTALL_LOCK.lock().await;
        if !matches!(
            loader.as_str(),
            "vanilla" | "fabric" | "forge" | "neoforge" | "quilt"
        ) || (loader != "vanilla" && !manifest::version_id(&loader_version))
        {
            return Err(AppError::param("请选择有效的加载器与版本"));
        }
        if name.is_empty() || version::clean_version_name(&name) != name {
            return Err(AppError::param("请为副本填写有效的版本名，最多 80 字"));
        }
        let dir = super::library::writable(&version)?;
        let original = version::local_versions()?
            .into_iter()
            .find(|v| v.name == version)
            .ok_or_else(|| AppError::param("找不到原版本，请刷新版本列表"))?;
        if !manifest::version_id(&original.game_version) {
            return Err(AppError::param("无法识别原版游戏版本"));
        }
        let shared = super::profile::read(&version).shared_game_dir;
        if shared && (mods || worlds) {
            return Err(AppError::param("共用目录中的 Mod 和存档不能随加载器副本复制"));
        }
        if mods && (loader != original.loader || loader == "vanilla") {
            return Err(AppError::param("跨加载器时请在新版本中重新选择兼容的 Mod"));
        }
        let tmp = Scratch::new()?;
        let folder = tmp.0.join("data");
        let dest = folder.clone();
        notify(&app, "modpack", "正在复制所选游戏内容");
        tokio::task::spawn_blocking(move || {
            if shared {
                util::ensure_dir(&dest)
            } else {
                copy_for_loader(&dir, &dest, mods, worlds)
            }
        })
            .await
            .map_err(|e| AppError::inner(e.to_string()))??;
        super::library::writable(&version)?;
        if super::profile::read(&version).shared_game_dir != shared {
            return Err(AppError::param("游戏目录已变更，请重新选择副本内容"));
        }
        let pack = Manifest {
            title: name,
            mc: original.game_version,
            version: if loader == "vanilla" {
                String::new()
            } else {
                loader_version
            },
            loader,
            folders: vec![folder],
            mr: vec![],
            cf: vec![],
        };
        install_prepared(&app, pack, None, true, None).await
    }
    .await;
    complete(&app, result, "已创建加载器副本")
}

fn copy_for_loader(root: &Path, dest: &Path, mods: bool, worlds: bool) -> AppResult<()> {
    let mut options = ExportOptions::default();
    options.disabled = mods;
    options.worlds = worlds;
    for dir in ["mods", "config", "resourcepacks", "shaderpacks", "saves"] {
        if (!mods && matches!(dir, "mods" | "config")) || (!worlds && dir == "saves") {
            continue;
        }
        let from = root.join(dir);
        if !from.is_dir() || from.is_symlink() {
            continue;
        }
        for entry in walkdir::WalkDir::new(from)
            .follow_root_links(false)
            .follow_links(false)
        {
            let file = entry.map_err(|e| AppError::inner(e.to_string()))?;
            if !file.file_type().is_file() {
                continue;
            }
            let rel = file
                .path()
                .strip_prefix(root)
                .map_err(|_| AppError::param("文件不在原版本内"))?
                .to_string_lossy()
                .replace('\\', "/");
            if !export::allowed(&rel, mods, &options) {
                continue;
            }
            let path = normal_path(dest, &rel)?;
            if let Some(parent) = path.parent() {
                util::ensure_dir(parent)?;
            }
            fs::copy(file.path(), path)?;
        }
    }
    Ok(())
}

async fn install_prepared(
    app: &AppHandle,
    pack: Manifest,
    requested: Option<String>,
    defer_assets: bool,
    optional: Option<Vec<String>>,
) -> AppResult<String> {
    let title = requested
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&pack.title);
    let msg = format!(
        "准备 {} · Minecraft {} / {} {}",
        title, pack.mc, pack.loader, pack.version
    );
    notify(app, "modpack", &msg);
    let game = util::game_dir();
    let name = version::unique_modpack_version_name(title);
    let pending = game.join(format!(".xml-install-{}", Uuid::new_v4()));
    fs::create_dir(&pending)?;
    let stage = Scratch(pending);
    let runtime = stage.0.join("runtime");
    let instance = stage.0.join("instance");
    fs::create_dir(&instance)?;
    let merged = util::STAGED_GAME
        .scope(runtime.clone(), async {
            let source = version::prepare_loader(
                app,
                pack.mc.clone(),
                pack.loader.clone(),
                pack.version.clone(),
            )
            .await?;
            notify(app, "modpack", "正在下载整合包依赖");
            dependencies(app, &pack, &instance, optional).await?;
            for folder in &pack.folders {
                if folder.is_dir() {
                    util::copy_dir_all(folder, &instance)?;
                }
            }
            if instance.join("xml-backups").exists() || instance.join(".installing").exists() {
                return Err(AppError::param(
                    "整合包包含启动器保留的备份或安装记录，请移除后重试",
                ));
            }
            version::write_standalone_modpack_version(
                &source,
                &name,
                &pack.mc,
                &pack.loader,
                &pack.version,
                &instance,
            )?;
            version::resolve_version_json(&source)
        })
        .await?;
    if game != util::game_dir() {
        return Err(AppError::param("游戏目录已更改，请在新目录重新安装"));
    }
    publish_libraries(&runtime.join("libraries"), &game.join("libraries"))?;
    if !defer_assets {
        notify(app, "asset", "正在补齐游戏资源");
        version::install_assets(Some(app), &merged).await?;
    }
    let versions = game.join("versions");
    util::ensure_dir(&versions)?;
    let target = versions.join(&name);
    if target.exists() {
        return Err(AppError::param("版本名称已占用，请重试"));
    }
    fs::rename(&instance, &target)?;
    util::append_log("INFO", &format!("整合包 {name} 安装完成"));
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{write::SimpleFileOptions, ZipWriter};

    fn work() -> Scratch {
        let dir = std::env::temp_dir().join(format!("xml-pack-test-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        Scratch(dir)
    }

    #[test]
    fn loader_copy_keeps_source_and_obeys_choices() {
        let root = work();
        let from = root.0.join("from");
        let to = root.0.join("to");
        for name in [
            "resourcepacks/a.zip",
            "mods/b.jar",
            "config/test.toml",
            "config/accounts.json",
            "saves/c/level.dat",
            "saves/c/session.lock",
        ] {
            let file = from.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, b"data").unwrap();
        }
        copy_for_loader(&from, &to, false, false).unwrap();
        assert!(to.join("resourcepacks/a.zip").is_file());
        assert!(
            !to.join("mods").exists() && !to.join("saves").exists() && !to.join("config").exists()
        );
        copy_for_loader(&from, &to, true, true).unwrap();
        assert!(to.join("saves/c/level.dat").is_file() && to.join("mods/b.jar").is_file());
        assert!(to.join("config/test.toml").is_file() && from.join("mods/b.jar").is_file());
        assert!(
            !to.join("config/accounts.json").exists() && !to.join("saves/c/session.lock").exists()
        );
    }

    #[test]
    fn retry_does_not_reuse_incomplete_files() {
        let tmp = work();
        let cache = tmp.0.join("cache");
        let file = tmp.0.join("mod.jar");
        let body = b"complete";
        let tasks = [DlTask::new(
            "",
            file.clone(),
            Some(util::sha1_bytes(body)),
            "mod.jar",
        )];
        fs::write(&file, b"partial").unwrap();
        retry_files(&cache, &tasks, true);
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 0);
        fs::write(&file, body).unwrap();
        retry_files(&cache, &tasks, true);
        assert!(!file.exists());
        retry_files(&cache, &tasks, false);
        assert_eq!(fs::read(&file).unwrap(), body);
        retry_files(&cache, &tasks, true);
        fs::write(cache.join(util::sha1_bytes(body)), b"changed").unwrap();
        retry_files(&cache, &tasks, false);
        assert!(!file.exists());
    }

    #[test]
    fn pack_formats_and_wrapped_directory() {
        let cases = [
            (
                "modrinth.index.json",
                json!({"dependencies":{"minecraft":"1.20.1","forge":"1.20.1-47.3.2"},"files":[]}),
                "forge",
                "47.3.2",
            ),
            (
                "manifest.json",
                json!({"minecraft":{"version":"1.20.1","modLoaders":[{"id":"forge-47.2.0"},{"id":"fabric-0.15.11","primary":true}]},"files":[],"overrides":"config-files"}),
                "fabric",
                "0.15.11",
            ),
            (
                "mmc-pack.json",
                json!({"components":[{"uid":"net.minecraft","version":"1.20.1"},{"uid":"net.fabricmc.intermediary"},{"uid":"net.fabricmc.fabric-loader","version":"0.16.0"}]}),
                "fabric",
                "0.16.0",
            ),
            (
                "mcbbs.packmeta",
                json!({"addons":[{"id":"game","version":"1.20.1"},{"id":"quilt","version":"0.24.0"}]}),
                "quilt",
                "0.24.0",
            ),
            (
                "modpack.json",
                json!({"gameVersion":"1.20.1"}),
                "vanilla",
                "",
            ),
        ];
        for (key, v, loader, ver) in cases {
            let tmp = work();
            let file = tmp.0.join("测试.zip");
            let mut w = ZipWriter::new(File::create(&file).unwrap());
            w.start_file(format!("示例/{key}"), SimpleFileOptions::default())
                .unwrap();
            w.write_all(v.to_string().as_bytes()).unwrap();
            w.finish().unwrap();
            let pack = extract(&file, &tmp.0.join("expanded")).unwrap();
            assert_eq!(pack.mc, "1.20.1");
            assert_eq!(pack.loader, loader);
            assert_eq!(pack.version, ver);
            if key == "manifest.json" {
                assert!(pack.folders[0].ends_with("config-files"));
            }
        }
    }

    #[test]
    fn required_files_fail_closed_and_mirrors_are_preserved() {
        let tmp = work();
        let mut f = json!({"path":"mods/a.jar","downloads":["https://cdn.modrinth.com/a","https://cdn.modrinth.com/b"],"hashes":{"sha1":"ab".repeat(20)}});
        let task = mr_task(&f, &tmp.0).unwrap().unwrap();
        assert_eq!(task.alt, vec!["https://cdn.modrinth.com/b"]);
        f["downloads"] = json!([]);
        assert!(mr_task(&f, &tmp.0).is_err());
        f["env"] = json!({"client":"unsupported"});
        assert!(mr_task(&f, &tmp.0).unwrap().is_none());
        for input in [
            "../bad",
            "..\\x",
            "C:\\bad",
            "/outside",
            "//server/share",
            "../",
            ".. /data",
            "a:ads",
        ] {
            assert!(normal_path(&tmp.0, input).is_err(), "{input}");
        }
        assert!(cf_id(&json!(null)).is_err());
        assert!(cf_id(&json!(-1)).is_err());
        assert_eq!(cf_id(&json!("120")).unwrap(), "120");
    }

    #[test]
    fn import_rejects_ambiguous_and_malformed_manifests() {
        let tmp = work();
        for data in [
            json!({"files":[]}),
            json!({"dependencies":{"minecraft":"../a"},"files":[]}),
            json!({"dependencies":{"minecraft":"1.20.1","fabric-loader":"../../b"},"files":[]}),
            json!({"dependencies":{"minecraft":"1.20.1","quilt-loader":"0.5","forge":"47.0"},"files":[]}),
            json!({"dependencies":{"minecraft":"1.20.1"},"files":{}}),
        ] {
            fs::write(tmp.0.join("modrinth.index.json"), data.to_string()).unwrap();
            assert!(Manifest::read(&tmp.0, "test").is_err());
        }
        let a = tmp.0.join("a");
        let b = tmp.0.join("b");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::rename(
            tmp.0.join("modrinth.index.json"),
            a.join("modrinth.index.json"),
        )
        .unwrap();
        fs::write(b.join("modpack.json"), r#"{"gameVersion":"1.20.1"}"#).unwrap();
        assert!(Manifest::read(&tmp.0, "test").is_err());
    }

    #[test]
    fn optional_choices_never_filter_required_dependencies() {
        let mr = json!({"env":{"client":"optional"},"path":"mods/extras.jar"});
        let cf = json!({"projectID":123,"fileID":456,"required":false});
        assert!(include_file(&mr, false, &None));
        assert!(!include_file(&cf, true, &None));
        let selected = Some(HashSet::from(["cf:123:456".to_string()]));
        assert!(!include_file(&mr, false, &selected));
        assert!(include_file(&cf, true, &selected));
        assert!(include_file(&json!({"required":true}), true, &selected));
        assert!(include_file(
            &json!({"env":{"client":"required"}}),
            false,
            &selected
        ));
    }

    #[test]
    fn saving_original_never_overwrites() {
        let tmp = work();
        let dest = tmp.0.join("保存");
        fs::create_dir(&dest).unwrap();
        let file = tmp.0.join("demo.mrpack");
        fs::write(&file, b"first").unwrap();
        save_copy(&file, &dest).unwrap();
        fs::write(&file, b"second").unwrap();
        assert!(save_copy(&file, &dest).is_err());
        assert_eq!(fs::read(dest.join("demo.mrpack")).unwrap(), b"first");
    }

    fn pack_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (filename, bytes) in files {
            writer
                .start_file(*filename, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn wrapped_archives_copy_only_the_inner_pack() {
        let data = pack_zip(&[
            ("modrinth.index.json", br#"{"name":"Sample","dependencies":{"minecraft":"1.20.1"},"files":[{"path":"mods/x.jar","env":{"client":"optional"}}]}"#),
            ("overrides/config/mod.cfg", b"game"),
        ]);
        for wrapped in ["modpack.zip", "client/modpack.mrpack"] {
            let tmp = work();
            let file = tmp.0.join("client.zip");
            let outer = pack_zip(&[
                (wrapped, &data),
                ("client/Launcher.exe", b"ignore"),
                ("launcher_accounts.json", b"ignore"),
            ]);
            fs::write(&file, &outer).unwrap();
            let preview = unpack(&file, &tmp.0.join("preview"), true).unwrap();
            assert_eq!(preview.title, "Sample");
            assert_eq!(preview.mr.len(), 1);
            assert!(!preview.folders[0].exists());
            let target = tmp.0.join("expanded");
            let pack = extract(&file, &target).unwrap();
            assert_eq!(
                fs::read(pack.folders[0].join("config/mod.cfg")).unwrap(),
                b"game"
            );
            assert!(!target.join("client").exists());
            assert!(!target.join("launcher_accounts.json").exists());
            fs::write(&file, pack_zip(&[("modpack.zip", &outer)])).unwrap();
            assert!(unpack(&file, &tmp.0.join("deep"), true).is_err());
            fs::write(
                &file,
                pack_zip(&[("modpack.zip", &data), ("modpack.mrpack", &data)]),
            )
            .unwrap();
            assert!(unpack(&file, &tmp.0.join("ambiguous"), true).is_err());
        }
    }

    #[test]
    fn ordinary_client_rebuilds_runtime_and_keeps_only_allowed_data() {
        let tmp = work();
        let file = tmp.0.join("游戏.zip");
        fs::write(&file, pack_zip(&[
            ("包/.minecraft/versions/1.20.1/1.20.1.json", br#"{"id":"1.20.1"}"#),
            ("包/.minecraft/versions/示例/示例.json", br#"{"id":"pack","inheritsFrom":"1.20.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.7"}],"arguments":{"jvm":["ignore"]}}"#),
            ("包/.minecraft/versions/示例/示例.jar", b"skip"),
            ("包/.minecraft/versions/示例/PCL/Setup.ini", b"skip"),
            ("包/.minecraft/launcher_accounts.json", b"skip"),
            ("包/.minecraft/versions/示例/config/account.json", b"skip"),
            ("包/.minecraft/versions/示例/config/render.json", b"{}"),
            ("包/.minecraft/versions/示例/mods/mod.jar", b"keep"),
            ("包/.minecraft/versions/示例/mods/start.cmd", b"skip"),
            ("包/.minecraft/versions/示例/mods/extra.jar.disabled", b"keep"),
            ("包/.minecraft/mods/other.jar", b"skip"),
            ("包/.minecraft/resourcepacks/test.zip", b"keep"),
            ("包/.minecraft/shaderpacks/example.zip", b"keep"),
            ("包/.minecraft/saves/世界/level.dat", b"keep"),
            ("包/.minecraft/saves/世界/bad.ps1", b"skip"),
        ])).unwrap();
        let preview = tmp.0.join("preview");
        let info = unpack(&file, &preview, true).unwrap();
        assert!(!preview.exists());
        assert_eq!(info.title, "示例");
        assert_eq!(info.mc, "1.20.1");
        assert_eq!(info.loader, "fabric");
        assert_eq!(info.version, "0.16.7");
        let expanded = tmp.0.join("expanded");
        let pack = extract(&file, &expanded).unwrap();
        assert_eq!(pack.title, info.title);
        assert!(!expanded.join("包").exists());
        let data = &pack.folders[0];
        assert_eq!(fs::read(data.join("config/render.json")).unwrap(), b"{}");
        for p in [
            "mods/mod.jar",
            "mods/extra.jar.disabled",
            "resourcepacks/test.zip",
            "shaderpacks/example.zip",
            "saves/世界/level.dat",
        ] {
            assert_eq!(fs::read(data.join(p)).unwrap(), b"keep");
        }
        for p in [
            "示例.json",
            "示例.jar",
            "PCL/Setup.ini",
            "launcher_accounts.json",
            "config/account.json",
            "mods/start.cmd",
            "mods/other.jar",
            "saves/世界/bad.ps1",
        ] {
            assert!(!data.join(p).exists(), "{p}");
        }
    }

    #[test]
    fn ordinary_client_detects_common_loaders_and_rejects_ambiguous_profiles() {
        let tmp = work();
        let file = tmp.0.join("client.zip");
        for (profile, mc, loader, version) in [
            (
                json!({"id":"1.21.1","mainClass":"net.minecraft.client.main.Main"}),
                "1.21.1",
                "vanilla",
                "",
            ),
            (
                json!({"id":"pack","clientVersion":"1.20.1","libraries":[{"name":"net.minecraftforge:forge:1.20.1-47.2.0:client"}]}),
                "1.20.1",
                "forge",
                "47.2.0",
            ),
            (
                json!({"id":"fabric-loader-0.17.2-1.21.4"}),
                "1.21.4",
                "fabric",
                "0.17.2",
            ),
            (
                json!({"id":"1.20.1-Forge_47.2.1"}),
                "1.20.1",
                "forge",
                "47.2.1",
            ),
            (
                json!({"id":"pack","inheritsFrom":"1.20.1","libraries":[{"name":"org.quiltmc:quilt-loader:0.26.0"}]}),
                "1.20.1",
                "quilt",
                "0.26.0",
            ),
            (
                json!({"id":"neo","arguments":{"game":["--fml.mcVersion","1.21.1","--fml.neoForgeVersion","21.1.22"]}}),
                "1.21.1",
                "neoforge",
                "21.1.22",
            ),
            (
                json!({"id":"neo","libraries":[{"name":"net.neoforged:forge:1.20.1-47.1.66"}]}),
                "1.20.1",
                "neoforge",
                "47.1.66",
            ),
        ] {
            fs::write(
                &file,
                pack_zip(&[("versions/a/a.json", profile.to_string().as_bytes())]),
            )
            .unwrap();
            let p = unpack(&file, &tmp.0, true).unwrap();
            assert_eq!(
                (p.mc.as_str(), p.loader.as_str(), p.version.as_str()),
                (mc, loader, version)
            );
        }
        for profile in [
            json!({"id":"unknown"}),
            json!({"id":"1.20.1","mainClass":"unsupported.loader"}),
            json!({"id":"1.20.1","loader":"fabric","loaderVersion":"../../bad"}),
            json!({"id":"1.20.1","loader":"liteloader"}),
            json!({"clientVersion":"1.21.1","inheritsFrom":"1.20.1"}),
            json!({"id":"1.20.1","libraries":[{"name":"net.fabricmc:fabric-loader:0.16.7"},{"name":"org.quiltmc:quilt-loader:0.24.0"}]}),
        ] {
            fs::write(
                &file,
                pack_zip(&[("versions/a/a.json", profile.to_string().as_bytes())]),
            )
            .unwrap();
            assert!(unpack(&file, &tmp.0, true).is_err());
        }
        let version = br#"{"id":"1.20.1"}"#;
        for extra in ["versions/b/b.json", "../bad", "mods/../../bad"] {
            fs::write(
                &file,
                pack_zip(&[("versions/a/a.json", version), (extra, version)]),
            )
            .unwrap();
            assert!(unpack(&file, &tmp.0, true).is_err());
        }
    }
}
