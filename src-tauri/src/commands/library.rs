//! Instance files, local imports, and verified Modrinth updates.
use super::{download, launch, profile, version};
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::util;
use serde_json::{json, Value};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use uuid::Uuid;
use walkdir::WalkDir;

pub mod optifabric;

pub(super) fn leaf(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

pub(super) fn owned_version_dir(name: &str) -> AppResult<PathBuf> {
    version::check_name(name)?;
    let dir = util::version_dir(name);
    let parent = dir.parent().ok_or_else(|| AppError::param("版本目录无效"))?;
    let metadata = dir.join(format!("{name}.json"));
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir() && !linked(&m))
        || !metadata.symlink_metadata().is_ok_and(|m| m.is_file() && !linked(&m))
        || dir.canonicalize()?.parent() != Some(parent.canonicalize()?.as_path())
    {
        return Err(AppError::param("找不到对应的游戏版本，请刷新列表"));
    }
    Ok(dir)
}

pub(super) fn writable(name: &str) -> AppResult<PathBuf> {
    let dir = owned_version_dir(name)?;
    if launch::is_launching()
        || launch::running_version().eq_ignore_ascii_case(name)
        || version::is_installing(name)
    {
        return Err(AppError::param("该版本正在使用，请等安装或游戏结束后重试"));
    }
    Ok(dir)
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        return metadata.file_attributes() & 0x400 != 0;
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

fn direct_directory(root: &Path, child: &str) -> AppResult<PathBuf> {
    if !leaf(child) {
        return Err(AppError::param("目录名无效"));
    }
    let dir = root.join(child);
    match dir.symlink_metadata() {
        Ok(m) if !m.is_dir() || linked(&m) => {
            Err(AppError::param(format!("目录类型无效或是外部链接：{}", dir.display())))
        }
        Ok(_) => Ok(dir),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(dir),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn runtime_folder(name: &str, folder: &str) -> AppResult<PathBuf> {
    owned_version_dir(name)?;
    direct_directory(&profile::instance_game_dir(name), folder)
}

pub(super) fn writable_folder(name: &str, folder: &str) -> AppResult<PathBuf> {
    writable(name)?;
    let runtime = profile::instance_game_dir(name);
    let running = launch::running_version();
    if !running.is_empty() && profile::instance_game_dir(&running) == runtime {
        return Err(AppError::param("共用此游戏目录的版本正在运行，请先退出游戏"));
    }
    direct_directory(&runtime, folder)
}

pub(super) fn mod_file(file: &str) -> bool {
    let name = file.to_lowercase();
    leaf(file) && (name.ends_with(".jar") || name.ends_with(".jar.disabled"))
}

pub(super) fn copy_new(source: &Path, dest: &Path) -> AppResult<()> {
    let mut src = File::open(source)?;
    let mut dst = File::create_new(dest).map_err(|e| {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            AppError::param(format!("已有同名文件，未覆盖：{}", dest.display()))
        } else {
            e.into()
        }
    })?;
    if let Err(e) = std::io::copy(&mut src, &mut dst).and_then(|_| dst.sync_all()) {
        drop(dst);
        let _ = fs::remove_file(dest);
        return Err(e.into());
    }
    Ok(())
}

fn is_pack_entry(key: &str) -> bool {
    if key.split('/').any(|part| part == "__macosx") {
        return false;
    }
    let mut parts = key.rsplit('/');
    let name = parts.next().unwrap_or("");
    if matches!(
        name,
        "manifest.json"
            | "modrinth.index.json"
            | "mmc-pack.json"
            | "mcbbs.packmeta"
            | "modpack.json"
            | "modpack.zip"
            | "modpack.mrpack"
    ) {
        return parts.count() <= 1;
    }
    let Some(id) = name.strip_suffix(".json") else {
        return false;
    };
    !id.is_empty() && parts.next() == Some(id) && parts.next() == Some("versions")
}

#[test]
fn drag_and_drop_recognizes_nested_packs_and_clients() {
    for path in [
        "modpack.zip",
        "example/modpack.mrpack",
        "versions/1.18/1.18.json",
        "example/.minecraft/versions/test/test.json",
    ] {
        assert!(is_pack_entry(path), "{path}");
    }
    for path in [
        "assets/versions/game/other.json",
        "assets/extras/modpack.zip",
        "__macosx/manifest.json",
        "versions/game.json",
        "pack.mcmeta",
    ] {
        assert!(!is_pack_entry(path), "{path}");
    }
}

fn classify(source: &Path) -> AppResult<&'static str> {
    let name = source.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !source.is_file() || !leaf(name) {
        return Err(AppError::param("找不到要导入的文件"));
    }
    let mut archive = zip::ZipArchive::new(File::open(source)?)
        .map_err(|_| AppError::param("文件不是有效的 ZIP 或 JAR 压缩包"))?;
    if mod_file(name) {
        return Ok("mods");
    }
    if !name.to_lowercase().ends_with(".zip") {
        return Err(AppError::param("请选择 .zip 文件"));
    }
    let mut resources = false;
    let mut shaders = false;
    let mut data = false;
    for name in archive.file_names() {
        let key = name
            .trim_start_matches("./")
            .replace('\\', "/")
            .to_ascii_lowercase();
        if is_pack_entry(&key) {
            return Ok("modpack");
        }
        resources |= key.starts_with("assets/");
        shaders |= key.starts_with("shaders/");
        data |= key.starts_with("data/");
    }
    if shaders {
        return Ok("shaderpacks");
    }
    let meta = archive.by_name("pack.mcmeta").is_ok();
    if meta && resources {
        return Ok("resourcepacks");
    }
    if meta && data {
        return Ok("datapacks");
    }
    Err(AppError::param(
        "无法识别压缩包，请检查顶层清单、assets 或 shaders 文件夹",
    ))
}

#[tauri::command]
pub fn classify_archive(path: String) -> ApiResp<String> {
    to_resp(classify(Path::new(&path)).map(str::to_owned))
}

pub(super) fn import_file(version: &str, folder: &str, source: &Path) -> AppResult<String> {
    if !matches!(folder, "mods" | "resourcepacks" | "shaderpacks") || classify(source)? != folder {
        return Err(AppError::param(
            "文件与当前分类不符，请确认选择的是 Mod、资源包或光影包",
        ));
    }
    let dest = writable_folder(version, folder)?;
    util::ensure_dir(&dest)?;
    let name = source
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| AppError::param("文件名无效"))?;
    copy_new(source, &dest.join(name))?;
    Ok(name.to_owned())
}

#[tauri::command]
pub async fn import_resource(version: String, folder: String, path: String) -> ApiResp<String> {
    to_resp(
        tokio::task::spawn_blocking(move || import_file(&version, &folder, Path::new(&path)))
            .await
            .unwrap_or_else(|e| Err(AppError::inner(e.to_string()))),
    )
}

struct Pending(PathBuf);
impl Pending {
    fn new(parent: &Path) -> AppResult<Self> {
        let path = parent.join(format!(".xml-pending-{}", Uuid::new_v4()));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_owned_files(src: &Path, dest: &Path, name: &str, dest_name: &str, shared: bool, saves: bool) -> AppResult<()> {
    let manifest_file = format!("{name}.json");
    let client_file = format!("{name}.jar");
    for item in WalkDir::new(src)
        .min_depth(1)
        .follow_links(false)
        .follow_root_links(false)
        .into_iter()
        .filter_entry(|e| {
            if e.path().symlink_metadata().is_ok_and(|m| linked(&m)) {
                return false;
            }
            if e.depth() != 1 {
                return true;
            }
            let file = e.file_name().to_string_lossy().to_lowercase();
            if shared {
                return e.file_name() == std::ffi::OsStr::new(&client_file);
            }
            !matches!(
                file.as_str(),
                "logs"
                    | "crash-reports"
                    | "screenshots"
                    | "xml-backups"
                    | ".installing"
                    | "natives"
            ) && (saves || file != "saves")
                && !file.starts_with(".xml-pending-")
        })
    {
        let item = item.map_err(|e| AppError::inner(e.to_string()))?;
        let relative = item
            .path()
            .strip_prefix(src)
            .map_err(|_| AppError::param("无法读取版本目录"))?;
        let path = dest.join(relative);
        if item.file_type().is_dir() {
            util::ensure_dir(&path)?;
            continue;
        }
        if !item.file_type().is_file() {
            continue;
        }
        if relative == Path::new(&manifest_file) {
            continue;
        }
        if relative == Path::new(&client_file) {
            copy_new(item.path(), &dest.join(format!("{dest_name}.jar")))?;
        } else {
            copy_new(item.path(), &path)?;
        }
    }
    Ok(())
}

fn copy_instance(name: &str, requested: &str, saves: bool) -> AppResult<String> {
    let src = writable(name)?;
    let mut local = profile::read(name);
    let shared = local.shared_game_dir;
    let dest_name = version::clean_version_name(requested);
    if dest_name.is_empty() {
        return Err(AppError::param("请填写新版本名"));
    }
    let dest = util::version_dir(&dest_name);
    if dest.symlink_metadata().is_ok() {
        return Err(AppError::param("同名版本已经存在，请换一个名称"));
    }
    let mut meta = util::read_json(&src.join(format!("{name}.json")))
        .filter(|j| j.is_object())
        .ok_or_else(|| AppError::param("版本清单无法读取"))?;
    let game = version::base_game_version(name)?;
    let pending = Pending::new(&util::game_dir())?;
    copy_owned_files(&src, &pending.0, name, &dest_name, shared, saves)?;
    version::preserve_loader(&mut meta,name);
    meta["id"] = json!(dest_name);
    meta["clientVersion"] = json!(game);
    if meta["jar"] == name {
        meta["jar"] = json!(dest_name);
    }
    let new_json = pending.0.join(format!("{dest_name}.json"));
    if new_json.exists() {
        return Err(AppError::param("新版本名与现有配置文件重名"));
    }
    util::write_json(&new_json, &meta)?;
    util::ensure_dir(&pending.0.join("saves"))?;
    if dest.symlink_metadata().is_ok() || writable(name)? != src || profile::read(name).shared_game_dir != shared {
        return Err(AppError::param("版本目录已变更，请刷新后重试"));
    }
    local.hidden = false;
    local.favorite = false;
    local.shared_game_dir = false;
    let config = profile::path(&dest_name);
    if config.exists() {
        return Err(AppError::param("该名称具有关联配置，请另选名称"));
    }
    if local != profile::Profile::default() {
        util::ensure_dir(config.parent().unwrap())?;
        util::write_json(&config, &json!(local))?;
    }
    if let Err(e) = fs::rename(&pending.0, &dest) {
        if local != profile::Profile::default() {
            let _ = fs::remove_file(&config);
        }
        return Err(e.into());
    }
    Ok(dest_name)
}

#[tauri::command]
pub async fn copy_version(
    version: String,
    new_name: String,
    include_saves: bool,
) -> ApiResp<String> {
    let _lock = version::INSTALL_LOCK.lock().await;
    to_resp(
        tokio::task::spawn_blocking(move || copy_instance(&version, &new_name, include_saves))
            .await
            .unwrap_or_else(|e| Err(AppError::inner(e.to_string()))),
    )
}

fn restore_target(version:&str, info:&serde_json::Value) -> AppResult<PathBuf> {
    let local=writable(version)?;
    let shared=info["shared"].as_bool().ok_or_else(||AppError::param("备份缺少原始路径记录，请检查 xml-backups"))?;
    let root=if shared { util::game_dir() } else {local};
    let running=launch::running_version();
    if !running.is_empty() && profile::instance_game_dir(&running)==root {return Err(AppError::param("原游戏目录正在使用"));}
    let mods=direct_directory(&root,"mods")?;
    util::ensure_dir(&mods)?;
    Ok(mods)
}

fn mod_locations(version: &str) -> AppResult<(PathBuf, PathBuf)> {
    let mods = writable_folder(version, "mods")?;
    let backups = direct_directory(&owned_version_dir(version)?, "xml-backups")?;
    Ok((mods, backups))
}

fn commit_mod(
    mods: &Path,
    backups: &Path,
    file: &str,
    new_name: &str,
    expected: &str,
    staged: &Path,
    new_hash: &str,
) -> AppResult<String> {
    let original = mods.join(file);
    let dest = mods.join(new_name);
    if !mod_file(file) || !mod_file(new_name) || !util::file_matches(&original, Some(expected)) {
        return Err(AppError::param("原 Mod 已变化，请重新检查更新"));
    }
    if !file.eq_ignore_ascii_case(new_name) && dest.exists() {
        return Err(AppError::param("目标 Mod 已存在，未覆盖"));
    }
    if !util::file_matches(staged, Some(new_hash)) {
        return Err(AppError::param("新文件校验失败，原 Mod 未改动"));
    }
    let id = Uuid::new_v4().to_string();
    let backup = backups.join(&id);
    util::ensure_dir(&backup)?;
    util::write_json(
        &backup.join("info.json"),
        &json!({"shared":mods==util::game_dir().join("mods"),"old":file,"hash":expected,"new":new_name,"newHash":new_hash}),
    )?;
    let old = backup.join(file);
    fs::rename(&original, &old)?;
    if let Err(e) = fs::rename(staged, &dest) {
        if fs::rename(&old, &original).is_err() {
            return Err(AppError::inner(format!(
                "更新中断，旧文件保存在 {}",
                old.display()
            )));
        }
        return Err(e.into());
    }
    Ok(id)
}

#[tauri::command]
pub async fn update_mod(
    app: AppHandle,
    version: String,
    file: String,
    version_id: String,
    expected: String,
) -> ApiResp<Value> {
    let result = async {
        if !mod_file(&file)
            || version_id.is_empty()
            || !version_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(AppError::param("Mod 或更新版本无效"));
        }
        let (mods, backups) = mod_locations(&version)?;
        if profile::read(&version).disable_mod_updates {
            return Err(AppError::param("此版本已关闭 Mod 更新"));
        }
        let source = mods.join(&file);
        let hash = util::sha1_file(&source)
            .filter(|s| s == &expected)
            .ok_or_else(|| AppError::param("文件已变化，请重新检查更新"))?;
        let current = version::local_versions()?
            .into_iter()
            .find(|v| v.name == version)
            .ok_or_else(|| AppError::param("未找到游戏版本"))?;
        let api = download::MODRINTH;
        let previous_url = format!("{api}/version_file/{hash}?algorithm=sha1");
        let latest_url = format!("{api}/version/{version_id}");
        let (old, next) = tokio::try_join!(
            util::get_json_auto_with(&previous_url, 20),
            util::get_json_auto_with(&latest_url, 20)
        )?;
        let pv = download::parse_project_version(&next)
            .ok_or_else(|| AppError::api("此版本没有下载文件"))?;
        if old["project_id"].as_str().is_none()
            || old["project_id"] != next["project_id"]
            || pv.id != version_id
            || !pv.game_versions.contains(&current.game_version)
            || !pv.loaders.contains(&current.loader)
            || !mod_file(&pv.filename)
            || !pv.filename.to_lowercase().ends_with(".jar")
            || !pv.download_url.starts_with("https://")
            || pv.sha1.len() != 40
            || !pv.sha1.bytes().all(|b| b.is_ascii_hexdigit())
            || pv.sha1 == hash
        {
            return Err(AppError::param(
                "新文件与原 Mod、游戏或加载器不匹配，请重新检查更新",
            ));
        }
        let pending = Pending::new(&owned_version_dir(&version)?)?;
        let dest = pending.0.join(&pv.filename);
        util::download_verified_zip(
            Some(app),
            "mod",
            &pv.download_url,
            &dest,
            Some(&pv.sha1),
            &pv.filename,
            pv.file_size,
        )
        .await?;
        if mod_locations(&version)? != (mods.clone(), backups.clone()) {
            return Err(AppError::param("版本目录已更改，请重试"));
        }
        let name = if file.to_lowercase().ends_with(".disabled") {
            format!("{}.disabled", pv.filename)
        } else {
            pv.filename
        };
        let backup = commit_mod(&mods, &backups, &file, &name, &hash, &dest, &pv.sha1)?;
        Ok(json!({"backup":backup,"filename":name}))
    }
    .await;
    to_resp(result)
}

#[tauri::command]
pub fn undo_mod_update(version: String, backup: String) -> ApiResp<()> {
    let r = (|| {
        let backups = direct_directory(&writable(&version)?, "xml-backups")?;
        let key = Uuid::parse_str(&backup).map_err(|_| AppError::param("备份编号无效"))?;
        let backup = direct_directory(&backups, &key.to_string())?;
        let info = util::read_json(&backup.join("info.json"))
            .ok_or_else(|| AppError::param("没有找到此备份"))?;
        let mods=restore_target(&version,&info)?;
        let field = |key: &str| {
            info[key]
                .as_str()
                .ok_or_else(|| AppError::param("备份信息不完整"))
        };
        let old = field("old")?;
        if !mod_file(old) {
            return Err(AppError::param("备份文件名无效"));
        }
        commit_mod(
            &mods,
            &backups,
            field("new")?,
            old,
            field("newHash")?,
            &backup.join(old),
            field("hash")?,
        )?;
        Ok(())
    })();
    to_resp(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn update_requires_unchanged_original_and_can_be_undone() {
        let d = Pending::new(&std::env::temp_dir()).unwrap();
        let mods = d.0.join("mods");
        let backups = d.0.join("xml-backups");
        fs::create_dir(&mods).unwrap();
        let original = mods.join("first.jar");
        let new = d.0.join("second.jar");
        fs::write(&original, b"v1").unwrap();
        fs::write(&new, b"v2").unwrap();
        let a = util::sha1_file(&original).unwrap();
        let b = util::sha1_file(&new).unwrap();
        assert!(commit_mod(&mods, &backups, "first.jar", "second.jar", &b, &new, &b).is_err());
        let id = commit_mod(&mods, &backups, "first.jar", "second.jar", &a, &new, &b).unwrap();
        let saved = backups.join(id).join("first.jar");
        assert_eq!(fs::read(&saved).unwrap(), b"v1");
        commit_mod(&mods, &backups, "second.jar", "first.jar", &b, &saved, &a).unwrap();
        assert_eq!(fs::read(&original).unwrap(), b"v1");
        assert!(!mods.join("second.jar").exists());
        assert!(!mod_file("../aa.jar"));
        assert!(!mod_file("bad:stream.jar"));
    }

    #[test]
    fn shared_instance_copy_uses_only_the_owned_client() {
        let stage = Pending::new(&std::env::temp_dir()).unwrap();
        let source = stage.0.join("source");
        let shared = stage.0.join("shared");
        let isolated = stage.0.join("isolated");
        fs::create_dir_all(source.join("saves").join("sandbox")).unwrap();
        fs::create_dir(&shared).unwrap();
        fs::create_dir(&isolated).unwrap();
        fs::write(source.join("Original.jar"), b"client").unwrap();
        fs::write(source.join("Original.json"), b"{}").unwrap();
        fs::write(source.join("saves/sandbox/level.dat"), b"world").unwrap();

        copy_owned_files(&source, &shared, "Original", "Copy", true, true).unwrap();
        assert_eq!(fs::read(shared.join("Copy.jar")).unwrap(), b"client");
        assert_eq!(fs::read_dir(&shared).unwrap().count(), 1);
        assert!(source.join("saves/sandbox/level.dat").is_file());

        copy_owned_files(&source, &isolated, "Original", "Copy", false, true).unwrap();
        assert!(isolated.join("saves/sandbox/level.dat").is_file());
        assert!(!isolated.join("Original.json").exists());
    }
}

fn world_dir(version: &str, world: &str) -> AppResult<PathBuf> {
    let root = writable_folder(version, "saves")?;
    let dir = direct_directory(&root, world)?;
    if !dir.join("level.dat").is_file() {
        return Err(AppError::param("请选择已有的游戏存档"));
    }
    direct_directory(&dir, "datapacks")
}

#[tauri::command]
pub fn list_worlds(version: String) -> ApiResp<Vec<String>> {
    let root = match runtime_folder(&version, "saves") {
        Ok(root) => root,
        Err(e) => return to_resp(Err(e)),
    };
    let mut worlds = Vec::new();
    if let Ok(items) = fs::read_dir(root) {
        for item in items.flatten() {
            if item.path().symlink_metadata().is_ok_and(|m| m.is_dir() && !linked(&m))
                && item.path().join("level.dat").is_file()
            {
                worlds.push(item.file_name().to_string_lossy().to_string());
            }
        }
    }
    worlds.sort();
    ApiResp::ok(worlds)
}

#[tauri::command]
pub fn import_data_pack(version: String, world: String, path: String) -> ApiResp<String> {
    let r = (|| {
        let source = Path::new(&path);
        if classify(source)? != "datapacks" {
            return Err(AppError::param(
                "请选择含 pack.mcmeta 和 data 文件夹的数据包 ZIP",
            ));
        }
        let dest = world_dir(&version, &world)?;
        util::ensure_dir(&dest)?;
        let name = source
            .file_name()
            .ok_or_else(|| AppError::param("文件名无效"))?;
        copy_new(source, &dest.join(name))?;
        Ok(name.to_string_lossy().to_string())
    })();
    to_resp(r)
}

#[tauri::command]
pub async fn download_data_pack(
    app: AppHandle,
    version: String,
    world: String,
    version_id: String,
) -> ApiResp<String> {
    let r = async {
        let dest = world_dir(&version, &world)?;
        if version_id.is_empty()
            || !version_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(AppError::param("请选择可用的数据包版本"));
        }
        let pv = download::fetch_version_public(&version_id).await?;
        if !pv.filename.to_lowercase().ends_with(".zip")
            || !leaf(&pv.filename)
            || !pv.download_url.starts_with("https://")
            || pv.sha1.len() != 40
            || !pv.sha1.bytes().all(|b| b.is_ascii_hexdigit())
            || !pv
                .game_versions
                .contains(&version::base_game_version(&version)?)
        {
            return Err(AppError::param(
                "数据包与当前游戏版本不匹配，或文件缺少校验值",
            ));
        }
        let pending = Pending::new(&writable(&version)?)?;
        let file = pending.0.join(&pv.filename);
        util::download_verified_zip(
            Some(app),
            "datapack",
            &pv.download_url,
            &file,
            Some(&pv.sha1),
            &pv.filename,
            pv.file_size,
        )
        .await?;
        if dest != world_dir(&version, &world)? || classify(&file)? != "datapacks" {
            return Err(AppError::param("存档发生变化或下载内容不是数据包"));
        }
        util::ensure_dir(&dest)?;
        copy_new(&file, &dest.join(&pv.filename))?;
        Ok(pv.filename)
    }
    .await;
    to_resp(r)
}

#[tauri::command]
pub fn move_mods_to_backup(version: String, files: Vec<String>) -> ApiResp<String> {
    let r = (|| {
        let (mods, backups) = mod_locations(&version)?;
        let key = Uuid::new_v4().to_string();
        let backup = backups.join(&key);
        util::ensure_dir(&backup)?;
        let marker=backups.join(format!("{key}.json"));
        util::write_json(&marker,&json!({"shared":mods==util::game_dir().join("mods")}))?;
        let result = move_group(&mods, &backup, &files);
        if result.is_err(){let _=fs::remove_file(marker);}
        if result.is_err() {
            let _ = fs::remove_dir(&backup);
        }
        result?;
        Ok(key)
    })();
    to_resp(r)
}

fn move_group(from: &Path, to: &Path, files: &[String]) -> AppResult<()> {
    let mut set = std::collections::HashSet::new();
    if files.is_empty()
        || !files.iter().all(|f| {
            mod_file(f)
                && set.insert(f.to_lowercase())
                && from.join(f).is_file()
                && !to.join(f).exists()
        })
    {
        return Err(AppError::param("文件已变化或存在同名 Mod，未移动任何文件"));
    }
    for (index, file) in files.iter().enumerate() {
        if let Err(e) = fs::rename(from.join(file), to.join(file)) {
            for old in &files[..index] {
                let _ = fs::rename(to.join(old), from.join(old));
            }
            return Err(e.into());
        }
    }
    Ok(())
}

#[tauri::command]
pub fn restore_mods(version: String, backup: String) -> ApiResp<()> {
    let r = (|| {
        let backups = direct_directory(&writable(&version)?, "xml-backups")?;
        let key = Uuid::parse_str(&backup).map_err(|_| AppError::param("备份编号无效"))?;
        let path = direct_directory(&backups, &key.to_string())?;
        let marker=backups.join(format!("{key}.json"));
        let mods=restore_target(&version,&util::read_json(&marker).unwrap_or_default())?;
        let files = fs::read_dir(&path)?
            .map(|f| f.map(|e| e.file_name().to_string_lossy().to_string()))
            .collect::<Result<Vec<_>, _>>()?;
        move_group(&path, &mods, &files)?;
        let _=fs::remove_file(marker);
        let _ = fs::remove_dir(path);
        Ok(())
    })();
    to_resp(r)
}
