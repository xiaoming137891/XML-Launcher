//! Local dedicated servers. All persistent operations are serialized, while monitoring,
//! cancelling and stopping remain available throughout an import or installation.
mod archive;
mod config;
mod install;
mod mods;
mod removal;
mod runtime;
use crate::{
    commands::{java, library, profile, version},
    error::{to_resp, ApiResp, AppError, AppResult},
    util,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        LazyLock, Mutex,
    },
};
use tauri::AppHandle;
use uuid::Uuid;
use walkdir::WalkDir;
fn param(msg: impl Into<String>) -> AppError {
    AppError::param(msg)
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Server {
    id: String,
    name: String,
    dir: PathBuf,
    backup: PathBuf,
    export: PathBuf,
    public_address: String,
    mc: String,
    loader: String,
    loader_version: String,
    java: String,
    ram: u32,
    jvm: String,
    args: String,
    entry: String,
    script: String,
    original: bool,
    approved: String,
    instance: String,
    mods: Vec<String>,
    origin: String,
    exports: Vec<removal::Export>,
    backup_history: Vec<PathBuf>,
}
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Library {
    servers: Vec<Server>,
    last: PathBuf,
    backup: PathBuf,
    export: PathBuf,
}
fn home() -> PathBuf {
    util::launcher_dir().join("servers")
}
fn registry() -> PathBuf {
    util::launcher_dir().join("servers.json")
}
fn uid() -> String {
    Uuid::new_v4().to_string()
}
fn err(e: impl std::fmt::Display) -> AppError {
    AppError::inner(e.to_string())
}
fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_default()
}
fn yes(v: &Value, key: &str) -> bool {
    v[key] == true
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_owned))
        .collect()
}
fn require(test: bool, msg: &str) -> AppResult<()> {
    if test {
        Ok(())
    } else {
        Err(param(msg))
    }
}
fn safe_name(n: &str) -> bool {
    !n.is_empty()
        && !n.ends_with([' ', '.'])
        && !n.contains(['/', '\\', ':', '"', '*', '?', '<', '>', '|'])
        && !n.chars().any(char::is_control)
        && !matches!(
            n.split('.')
                .next()
                .unwrap_or("")
                .trim()
                .to_uppercase()
                .as_str(),
            "NUL"
                | "AUX"
                | "PRN"
                | "CON"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}
fn linked(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    path.symlink_metadata()
        .is_ok_and(|m| m.file_attributes() & 0x400 != 0)
}
fn child(root: &Path, relative: &str) -> AppResult<PathBuf> {
    let mut path = root.to_owned();
    for part in relative.split(['/', '\\']) {
        require(safe_name(part), "文件路径无效")?;
        path.push(part);
        require(!linked(&path), "不支持目录链接或重解析点")?;
    }
    Ok(path)
}
fn absolute(p: &Path) -> AppResult<()> {
    require(
        p.is_absolute()
            && p.components()
                .all(|c| !matches!(c, std::path::Component::ParentDir)),
        "请指定完整的绝对路径",
    )
}
fn write_atomic(p: &Path, data: &[u8]) -> AppResult<()> {
    let tmp = p.with_file_name(format!(".{}.tmp", uid()));
    let mut f = File::create_new(&tmp)?;
    let result = (|| {
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, p)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    Ok(result?)
}
fn load() -> AppResult<Library> {
    if registry().exists() {
        Ok(serde_json::from_slice(&fs::read(registry())?)?)
    } else {
        Ok(Library::default())
    }
}
fn save(lib: &Library) -> AppResult<()> {
    write_atomic(&registry(), &serde_json::to_vec_pretty(lib)?)
}
impl Server {
    fn validate(&self) -> AppResult<()> {
        require(
            !self.name.trim().is_empty() && self.name.len() <= 200,
            "请填写服务器名称",
        )?;
        for path in [&self.dir, &self.backup, &self.export] {
            absolute(path)?;
        }
        require(
            (512..=131072).contains(&self.ram),
            "内存范围为 512 至 131072 MB",
        )?;
        require(!self.script.is_empty() || !self.original, "请先选择原脚本")?;
        Ok(())
    }
    fn data(&self) -> PathBuf {
        util::launcher_dir().join("server-data").join(&self.id)
    }
    fn props(&self) -> AppResult<PathBuf> {
        child(&self.dir, "server.properties")
    }
    fn world(&self) -> AppResult<String> {
        let props = config::properties(&self.props()?)?;
        let w = props["level-name"].as_str().unwrap_or("world");
        require(safe_name(w), "世界名称无效，请检查 level-name")?;
        Ok(w.into())
    }
    fn backups(&self) -> PathBuf {
        self.backup.join(&self.id)
    }
}
static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static CANCEL: AtomicBool = AtomicBool::new(false);
static PROGRESS: LazyLock<Mutex<Value>> = LazyLock::new(|| Mutex::new(Value::Null));
fn progress(msg: &str, done: u64, total: u64) {
    *PROGRESS.lock().unwrap() = json!({"msg":msg,"done":done,"total":total});
}
fn check() -> AppResult<()> {
    require(!CANCEL.load(Ordering::Relaxed), "操作已取消，原文件已保留")
}
struct Task;
impl Drop for Task {
    fn drop(&mut self) {
        *PROGRESS.lock().unwrap() = Value::Null;
    }
}
pub fn busy() -> bool {
    LOCK.try_lock().is_err() || runtime::active().is_some() || !PROGRESS.lock().unwrap().is_null()
}
pub fn session(port: u16) -> Option<(String, Vec<u32>)> {
    runtime::session(port)
}

fn remember(lib: &mut Library, s: &Server) {
    lib.backup = s.backup.clone();
    lib.export = s.export.clone();
}
async fn create(app: &AppHandle, lib: &mut Library, p: &Value) -> AppResult<Value> {
    let mut s: Server = serde_json::from_value(p["server"].clone())?;
    s.id = uid();
    s.approved.clear();
    s.exports.clear();
    s.backup_history.clear();
    let src = text(p, "source");
    let attach = !src.is_empty() && yes(p, "attach");
    if s.dir.as_os_str().is_empty() {
        s.dir = home().join(&s.id);
    }
    if s.backup.as_os_str().is_empty() {
        s.backup = util::launcher_dir().join("server-backups");
    }
    if s.export.as_os_str().is_empty() {
        s.export = util::launcher_dir().join("server-exports");
    }
    s.origin = if attach {
        "attached"
    } else if src.is_empty() {
        "created"
    } else if archive::packed(Path::new(src)) {
        "archive"
    } else {
        "copy"
    }
    .into();
    if attach {
        s.dir = archive::source_dir(Path::new(src), text(p, "root"))?;
    }
    s.validate()?;
    require(
        !lib.servers.iter().any(|v| archive::overlap(&s.dir, &v.dir)),
        "此路径与已登记的服务器重叠",
    )?;
    if !attach {
        let stage = archive::Stage::new(&s.dir)?;
        if src.is_empty() {
            install::install(app, &mut s, &stage.0, p).await?;
            config::set_props(&stage.0.join("server.properties"), &p["properties"])?;
        } else {
            archive::import(Path::new(src), text(p, "root"), &stage.0)?;
        }
        check()?;
        stage.commit(&s.dir)?;
    }
    if !src.is_empty() && s.mc.is_empty() {
        s.mc = install::infer_version(&s).unwrap_or_default();
    }
    lib.last = s.dir.parent().unwrap_or(&s.dir).to_owned();
    remember(lib, &s);
    lib.servers.push(s.clone());
    save(lib)?;
    Ok(json!(s))
}
fn detail(s: &Server) -> AppResult<Value> {
    require(s.dir.is_dir(), "找不到服务器目录，请检查磁盘路径")?;
    let file = s.props()?;
    let (props, hash) = config::snapshot(&file)?;
    let entries = archive::entries(&s.dir)?;
    let list = |p: &Path, suffix: &str| {
        fs::read_dir(p)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.file_type().is_ok_and(|k| k.is_file()))
            .map(|f| f.file_name().to_string_lossy().to_string())
            .filter(|f| f.ends_with(suffix))
            .collect::<Vec<_>>()
    };
    let mut mods = list(&child(&s.dir, "mods")?, "");
    mods.retain(|f| library::mod_file(f));
    mods.sort();
    let mut backups = list(&s.backups(), ".zip");
    backups.sort();
    backups.reverse();
    let mut files = vec!["server.properties".to_string()];
    for folder in ["config", "defaultconfigs", "plugins"] {
        let root = child(&s.dir, folder)?;
        if !root.is_dir() {
            continue;
        }
        for f in WalkDir::new(root)
            .max_depth(12)
            .into_iter()
            .filter_entry(|e| !linked(e.path()))
            .flatten()
        {
            if f.file_type().is_file() && config::supported(f.path()) {
                files.push(
                    f.path()
                        .strip_prefix(&s.dir)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    let players = |file| {
        child(&s.dir, file)
            .ok()
            .filter(|path| path.metadata().is_ok_and(|m| m.len() < 4 * 1024 * 1024))
            .and_then(|p| util::read_json(&p))
            .and_then(|v| {
                v.as_array().map(|items| {
                    items
                        .iter()
                        .filter_map(|row| row["name"].as_str().map(|name| json!({"name":name})))
                        .collect::<Vec<_>>()
                })
            })
            .unwrap_or_default()
    };
    Ok(
        json!({"properties":props,"hash":hash,"entries":entries,"mods":mods,"files":files,"backups":backups,
        "ops":players("ops.json"),"bans":players("banned-players.json"),"whitelist":players("whitelist.json"),"eula":runtime::accepted(s),"history":runtime::history(s)}),
    )
}
async fn perform(app: AppHandle, op: &str, p: Value) -> AppResult<Value> {
    let id = text(&p, "id");
    match op {
        "status" => {
            return Ok(runtime::status(
                p["after"].as_u64().unwrap_or_default(),
                yes(&p, "sample"),
            ))
        }
        "cancel" => {
            CANCEL.store(true, Ordering::Relaxed);
            return Ok(Value::Null);
        }
        "send" | "stop" | "force" => return runtime::control(id, op, text(&p, "line")),
        "list" => {
            let lib = load()?;
            return Ok(
                json!({"items":lib.servers,"home":home(),"last":lib.last,"backup":lib.backup,"export":lib.export}),
            );
        }
        _ => {}
    }
    let _lock = LOCK
        .try_lock()
        .map_err(|_| param("请等待当前服务器操作完成"))?;
    CANCEL.store(false, Ordering::Relaxed);
    let _task = Task;
    if matches!(
        op,
        "inspect"
            | "create"
            | "migrate"
            | "backup"
            | "restore"
            | "export"
            | "start"
            | "instance"
            | "installMods"
            | "planMods"
    ) {
        progress("准备中", 0, 0);
    }
    let mut lib = load()?;
    match op {
        "inspect" => return archive::inspect(Path::new(text(&p, "source"))),
        "instance" => return install::instance(text(&p, "name")),
        "create" => return create(&app, &mut lib, &p).await,
        _ => {}
    }
    let i = lib
        .servers
        .iter()
        .position(|s| s.id == id)
        .ok_or_else(|| param("请先选择服务器"))?;
    let mut s = lib.servers[i].clone();
    if runtime::active().as_deref() == Some(id)
        && !matches!(
            op,
            "detail" | "read" | "validate" | "script" | "config" | "save" | "undo" | "icon"
        )
    {
        return Err(param("请先停止此服务器并等待存档完成"));
    }
    match op {
        "detail" => return detail(&s),
        "planMods" | "installMods" => return mods::manage(&s, &p, op == "installMods").await,
        "deletePreview" => return removal::preview(&lib, &s),
        "delete" => {
            removal::execute(&lib, &s, &p)?;
            lib.servers.remove(i);
            save(&lib)?;
            return Ok(Value::Null);
        }
        "forget" => {
            lib.servers.remove(i);
            save(&lib)?;
            return Ok(Value::Null);
        }
        "script" => return runtime::script(&s),
        "start" => {
            require(runtime::active().is_none(), "已有服务器在运行")?;
            runtime::start(app, &mut s, &p).await?;
        }
        "read" | "validate" | "config" | "undo" | "icon" => return config::edit(&s, op, &p),
        "save" => {
            let mut edited: Server = serde_json::from_value(p["server"].clone())?;
            edited.id = s.id.clone();
            edited.dir = s.dir.clone();
            edited.origin = s.origin.clone();
            edited.exports = s.exports.clone();
            edited.backup_history = s.backup_history.clone();
            if edited.backup != s.backup
                && s.backups().is_dir()
                && !edited.backup_history.contains(&s.backups())
            {
                edited.backup_history.push(s.backups());
            }
            edited.approved = if s.script == edited.script {
                s.approved.clone()
            } else {
                String::new()
            };
            edited.validate()?;
            if p["properties"].as_object().is_some_and(|o| !o.is_empty()) {
                config::save_props(&s, &p)?;
            }
            s = edited;
        }
        "mod" => return archive::modify_mod(&s, &p),
        "migrate" => {
            let dest = PathBuf::from(text(&p, "path"));
            absolute(&dest)?;
            require(
                !lib.servers.iter().any(|v| archive::overlap(&dest, &v.dir)),
                "迁移目录与既有服务器重叠",
            )?;
            let stage = archive::Stage::new(&dest)?;
            archive::copy_tree(&s.dir, &stage.0)?;
            stage.commit(&dest)?;
            s.dir = dest;
            s.origin = "copy".into();
            lib.last = s.dir.parent().unwrap().to_owned();
        }
        "backup" => return Ok(json!(archive::backup(&s)?)),
        "restore" => return archive::restore(&s, text(&p, "name")),
        "export" => {
            s.export = PathBuf::from(text(&p, "path"));
            absolute(&s.export)?;
            removal::export_target(&lib, &s, &p)?;
            let path = archive::export(&s, &p)?;
            removal::record(&mut s, &path)?;
            remember(&mut lib, &s);
            lib.servers[i] = s;
            save(&lib)?;
            return Ok(json!(path));
        }
        _ => return Err(param("未知服务器操作")),
    }
    remember(&mut lib, &s);
    lib.servers[i] = s.clone();
    save(&lib)?;
    Ok(json!(s))
}
#[tauri::command]
pub async fn server_action(app: AppHandle, op: String, p: Value) -> ApiResp<Value> {
    // Directory scans and compression stay off Tauri's window and async worker threads.
    let handle = tokio::runtime::Handle::current();
    to_resp(
        tokio::task::spawn_blocking(move || handle.block_on(perform(app, &op, p)))
            .await
            .unwrap_or_else(|e| Err(err(e))),
    )
}
