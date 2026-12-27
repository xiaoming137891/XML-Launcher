//! 游戏启动：CreateProcessW 拉起 java.exe，管道捕获日志
use crate::commands::java;
use crate::commands::version;
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::GameState;
use crate::util;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter,Manager};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, GetExitCodeProcess, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW,
    PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW,
};

const INFINITE_WAIT: u32 = 0xFFFF_FFFF;
const LAUNCHER_NAME: &str = "XML";

mod preferences;
mod window_title;
pub(crate) mod preparation;
use preparation::{Phase, Session};
pub(crate) use preparation::{is_cancelled, track_batch, track_files};

fn estimate_memory(game_dir: Option<&Path>) -> Option<preferences::MemoryEstimate> {
    let available = preferences::available_mb()?;
    let mods = game_dir.map_or(0, |dir| preferences::enabled_mods(&dir.join("mods")));
    Some(preferences::estimate(available, mods))
}

#[tauri::command]
pub async fn preview_launch_memory(version: String) -> ApiResp<preferences::MemoryEstimate> {
    if !version.is_empty() {
        if let Err(err) = version::check_name(&version) {
            return ApiResp::err(err.code, err.msg);
        }
    }
    let dir = (!version.is_empty()).then(|| super::profile::instance_game_dir(&version));
    match estimate_memory(dir.as_deref()) {
        Some(estimate) => ApiResp::ok(estimate),
        None => ApiResp::err(500, "无法读取 Windows 可用内存"),
    }
}

static GAME_STATE: Mutex<Option<GameState>> = Mutex::new(None);
static PROCESS_HANDLE: Mutex<Option<usize>> = Mutex::new(None);
static STOPPING: AtomicBool = AtomicBool::new(false);
/// 每次启动/强制终止都递增；旧进程的监听线程不能覆盖新一代进程的状态。
static RUN_GENERATION: AtomicU64 = AtomicU64::new(0);

fn state_snapshot() -> GameState {
    GAME_STATE
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_else(|| GameState {
            running: false,
            version: String::new(),
            pid: 0,
            started_at: String::new(),
            exit_code: None,
            crashed: false,
        })
}

/// 当前正在运行的游戏版本（未运行则为空）。
pub fn running_version() -> String {
    let st = state_snapshot();
    if st.running {
        st.version
    } else {
        String::new()
    }
}

/// 是否正在启动/校验游戏文件。此阶段禁止删除或重命名版本。
pub fn is_launching() -> bool {
    preparation::is_active()
}

#[tauri::command]
pub fn get_launch_progress() -> ApiResp<preparation::Progress> {
    preparation::snapshot().map_or_else(ApiResp::empty, ApiResp::ok)
}

#[tauri::command]
pub fn cancel_launch(id: String) -> ApiResp<()> {
    to_resp(preparation::cancel(&id))
}

fn set_state(s: GameState) {
    if let Ok(mut g) = GAME_STATE.lock() {
        *g = Some(s);
    }
}

#[tauri::command]
pub fn get_game_state() -> ApiResp<GameState> {
    ApiResp::ok(state_snapshot())
}

// ---------------- 参数拼装 ----------------

// Parse quoted paths without invoking a shell. Backslashes in Windows paths stay literal.
fn split_options(raw:&str)->AppResult<Vec<String>>{
    let mut result=Vec::new();
    let mut buf=String::new();
    let mut quoted=false;
    for c in raw.chars(){
        if c=='"' {quoted=!quoted;}
        else if c.is_whitespace()&&!quoted {
            if !buf.is_empty(){result.push(std::mem::take(&mut buf));}
        } else {buf.push(c);}
    }
    if quoted{return Err(AppError::param("启动参数中的双引号没有成对，请检查参数"));}
    if !buf.is_empty(){result.push(buf);}
    Ok(result)
}

fn substitute(s: &str, map: &HashMap<&str, String>) -> String {
    let mut out = s.to_string();
    for (k, v) in map {
        out = out.replace(&format!("${{{}}}", k), v);
    }
    out
}

fn push_rule_args(list: &[Value], map: &HashMap<&str, String>, out: &mut Vec<String>) {
    for item in list {
        if let Some(s) = item.as_str() {
            out.push(substitute(s, map));
            continue;
        }
        if !version::rules_allow(item.get("rules")) {
            continue;
        }
        match item.get("value") {
            Some(Value::String(s)) => out.push(substitute(s, map)),
            Some(Value::Array(a)) => {
                for v in a {
                    if let Some(s) = v.as_str() {
                        out.push(substitute(s, map));
                    }
                }
            }
            _ => {}
        }
    }
}

fn library_entries(merged: &Value) -> Vec<(String, PathBuf)> {
    let lib_root = util::game_dir().join("libraries");
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Some(libs) = merged.get("libraries").and_then(|l| l.as_array()) {
        for lib in libs {
            if !version::rules_allow(lib.get("rules")) {
                continue;
            }
            let path = lib
                .get("downloads")
                .and_then(|d| d.get("artifact"))
                .and_then(|a| a.get("path"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .or_else(|| {
                    lib.get("name")
                        .and_then(|v| v.as_str())
                        .and_then(crate::commands::version::maven_path)
                });
            if let Some(path) = path {
                let low = path.to_lowercase();
                // 原生库只用于解压，不放进 classpath
                if low.contains("-natives-") {
                    continue;
                }
                if seen.insert(path.clone()) {
                    out.push((
                        path.clone(),
                        lib_root.join(path.replace('/', std::path::MAIN_SEPARATOR_STR)),
                    ));
                }
            }
        }
    }
    out
}

pub struct LaunchPlan {
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    pub main_class: String,
    pub java_path: String,
    pub classpath: String,
    window_title: Option<Vec<u16>>,
}

fn set_game_dir(game: &mut Vec<String>, game_dir: &Path) {
    // The selected data directory must win over duplicates in version JSON or
    // advanced launch arguments, for both flag syntaxes.
    let mut skip_value = false;
    game.retain(|arg| {
        if std::mem::take(&mut skip_value) && !arg.starts_with("--") {
            return false;
        }
        if arg == "--gameDir" {
            skip_value = true;
            return false;
        }
        !arg.starts_with("--gameDir=")
    });
    game.extend(["--gameDir".to_owned(), game_dir.to_string_lossy().into_owned()]);
}

#[test]
fn launch_uses_one_managed_game_dir_without_discarding_other_options() {
    let mut args = [
        "--gameDir", "original", "--version", "1.20.1", "--gameDir=override",
        "--gameDir", "--fullscreen",
    ].map(str::to_owned).to_vec();
    set_game_dir(&mut args, Path::new(r"D:\游戏 根目录"));
    assert_eq!(args, ["--version", "1.20.1", "--fullscreen", "--gameDir", r"D:\游戏 根目录"]);
}

fn build_plan(
    merged: &Value,
    version: &str,
    settings: &crate::models::Settings,
    profile: &super::profile::Profile,
    game_dir: PathBuf,
) -> AppResult<LaunchPlan> {
    let mc_dir = util::game_dir();
    util::ensure_dir(&game_dir)?;
    let lib_root = mc_dir.join("libraries");
    let natives = mc_dir.join("natives").join(version);
    util::ensure_dir(&natives)?;
    let assets_root = mc_dir.join("assets");

    let asset_index_id = merged
        .get("assetIndex")
        .and_then(|a| a.get("id"))
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| merged.get("assets").and_then(|v| v.as_str()).unwrap_or("legacy"))
        .to_string();

    // 主类：必须读 version.json，禁止硬编码（加载器各自的主类都在 JSON 中）
    let main_class = merged
        .get("mainClass")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AppError::inner("version.json 缺少 mainClass"))?
        .to_string();

    // classpath：libraries + 原版 jar（加载器版本复用父版本 jar）
    let (_, client_jar) = version::client_jar_path(version, merged);
    if !client_jar.exists() {
        return Err(AppError::inner(format!(
            "缺少客户端 jar：{}",
            client_jar.to_string_lossy()
        )));
    }
    let mut cps: Vec<PathBuf> = library_entries(merged)
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    cps.push(client_jar);
    let classpath = cps
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join(";");

    // 账号：微软账号使用 msa，离线使用 legacy；无账号时也允许以 Player 离线启动
    let account = util::current_account();
    let (player, uuid, token, user_type) = match &account {
        Some(a) if a.kind == "microsoft" => (
            a.name.clone(),
            a.uuid.clone(),
            a.access_token.clone(),
            "msa".to_string(),
        ),
        Some(a) => (
            a.name.clone(),
            a.uuid.clone(),
            String::new(),
            "legacy".to_string(),
        ),
        None => (
            "Player".to_string(),
            util::offline_uuid("Player"),
            String::new(),
            "legacy".to_string(),
        ),
    };

    let mut map: HashMap<&str, String> = HashMap::new();
    map.insert("auth_player_name", player.clone());
    map.insert("version_name", version.to_string());
    map.insert("version_type", "release".to_string());
    map.insert("game_directory", game_dir.to_string_lossy().to_string());
    map.insert("assets_root", assets_root.to_string_lossy().to_string());
    map.insert(
        "game_assets",
        assets_root.join("virtual").join(&asset_index_id).to_string_lossy().to_string(),
    );
    map.insert("assets_index_name", asset_index_id.clone());
    map.insert("auth_uuid", uuid.clone());
    map.insert("auth_access_token", token.clone());
    map.insert("auth_session", format!("token:{}", token));
    map.insert("clientid", "pcc-launcher".to_string());
    map.insert("auth_xuid", "0".to_string());
    map.insert("user_type", user_type.clone());
    map.insert("natives_directory", natives.to_string_lossy().to_string());
    map.insert("launcher_name", LAUNCHER_NAME.to_string());
    map.insert("launcher_version", env!("CARGO_PKG_VERSION").to_string());
    map.insert("classpath", classpath.clone());
    map.insert("classpath_separator", ";".to_string());
    map.insert("library_directory", lib_root.to_string_lossy().to_string());
    map.insert("resolution_width", settings.window_width.to_string());
    map.insert("resolution_height", settings.window_height.to_string());
    map.insert("user_properties", "{}".to_string());

    // JVM 参数
    let mem = settings.memory_mb.max(512);
    let mut args: Vec<String> = Vec::new();
    if !settings.jvm_args.trim().is_empty() {
        for a in split_options(&settings.jvm_args)? {
            args.push(substitute(&a, &map));
        }
    }
    args.push(format!("-Xmx{}M", mem));
    args.push(format!("-Xms{}M", (mem / 2).max(256)));
    args.push("-Dfile.encoding=UTF-8".to_string());
    args.push(format!("-Djava.library.path={}", natives.to_string_lossy()));
    args.push(format!("-Dminecraft.launcher.brand={LAUNCHER_NAME}"));
    args.push(format!(
        "-Dminecraft.launcher.version={}",
        env!("CARGO_PKG_VERSION")
    ));

    if let Some(jvm) = merged.get("arguments").and_then(|a| a.get("jvm")).and_then(|j| j.as_array()) {
        let mut extra: Vec<String> = Vec::new();
        push_rule_args(jvm, &map, &mut extra);
        let mut skip_next = false;
        for a in extra {
            if skip_next {
                skip_next = false;
                continue;
            }
            if a == "-cp" || a == "-classpath" {
                skip_next = true;
                continue;
            }
            if a.starts_with("-Xmx") || a.starts_with("-Xms") {
                continue;
            }
            if a.starts_with("-Djava.library.path=") {
                continue;
            }
            args.push(a);
        }
    }

    preferences::apply_collector(&mut args, &settings.gc_preset);
    args.push("-cp".to_string());
    args.push(classpath.clone());
    args.push(main_class.clone());

    // 游戏参数
    let mut game: Vec<String> = Vec::new();
    if let Some(list) = merged.get("arguments").and_then(|a| a.get("game")).and_then(|g| g.as_array()) {
        push_rule_args(list, &map, &mut game);
    } else if let Some(s) = merged.get("minecraftArguments").and_then(|v| v.as_str()) {
        for a in s.split_whitespace() {
            game.push(substitute(a, &map));
        }
    }

    // 保证关键参数一定存在（部分加载器/旧版本 JSON 会省略）
    let ensure_flag = |game: &mut Vec<String>, flag: &str, value: &str| {
        if !game.iter().any(|a| a == flag) {
            game.push(flag.to_string());
            game.push(value.to_string());
        }
    };
    ensure_flag(&mut game, "--username", &player);
    ensure_flag(&mut game, "--uuid", &uuid);
    ensure_flag(&mut game, "--accessToken", &token);
    ensure_flag(&mut game, "--version", version);
    ensure_flag(&mut game, "--assetsDir", &assets_root.to_string_lossy());
    ensure_flag(&mut game, "--assetIndex", &asset_index_id);
    ensure_flag(&mut game, "--userType", &user_type);
    ensure_flag(&mut game, "--width", &settings.window_width.to_string());
    ensure_flag(&mut game, "--height", &settings.window_height.to_string());
    if settings.fullscreen && !game.iter().any(|a| a == "--fullscreen") {
        game.push("--fullscreen".to_string());
    }
    let supports_quick_play = merged.pointer("/arguments/game").and_then(Value::as_array)
        .is_some_and(|args| args.iter().any(|arg|arg.to_string().contains("--quickPlayMultiplayer")));
    profile.extra_args(&mut game, supports_quick_play);
    game.extend(split_options(&settings.game_args)?);
    set_game_dir(&mut game, &game_dir);
    args.extend(game);

    // Java 路径
    let configured = settings.java_path.trim();
    let java_path = if !configured.is_empty() && Path::new(configured).is_file() {
        configured.to_string()
    } else {
        java::pick_java(version)?.path
    };
    if !Path::new(&java_path).is_file() {
        return Err(AppError::inner(format!("Java 路径无效：{}", java_path)));
    }

    let window_title = if profile.window_title.trim().is_empty() {
        None
    } else {
        let base = version::base_game_version(version).unwrap_or_else(|_| version.to_owned());
        Some(window_title::render(&profile.window_title, version, &base, &player)?)
    };
    Ok(LaunchPlan {
        window_title,
        args,
        working_dir: game_dir,
        main_class,
        java_path,
        classpath,
    })
}

// ---------------- 进程启动 ----------------

fn quote_arg(s: &str) -> String {
    if s.is_empty() || s.contains(' ') || s.contains('\t') {
        format!("\"{}\"", s.replace('"', "\\\""))
    } else {
        s.to_string()
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn spawn_reader(app: AppHandle, handle: HANDLE, level: &'static str) {
    // HANDLE 是裸指针，不实现 Send；转成整数后再进线程
    let raw = handle as isize;
    std::thread::spawn(move || {
        let file = unsafe { File::from_raw_handle(raw as *mut std::ffi::c_void) };
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    let text = line.trim_end_matches(['\r', '\n']).to_string();
                    if text.is_empty() {
                        continue;
                    }
                    util::append_log(level, &text);
                    let _ = app.emit("game-log", json!({ "level": level, "text": text }));
                }
                Err(_) => break,
            }
        }
    });
}

unsafe fn start_process(
    app: &AppHandle,
    plan: &LaunchPlan,
) -> AppResult<(HANDLE, u32)> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    let mut in_read: HANDLE = std::ptr::null_mut();
    let mut in_write: HANDLE = std::ptr::null_mut();
    let mut out_read: HANDLE = std::ptr::null_mut();
    let mut out_write: HANDLE = std::ptr::null_mut();
    let mut err_read: HANDLE = std::ptr::null_mut();
    let mut err_write: HANDLE = std::ptr::null_mut();

    if CreatePipe(&mut in_read, &mut in_write, &sa, 0) == 0 {
        return Err(AppError::inner("创建输入管道失败"));
    }
    if CreatePipe(&mut out_read, &mut out_write, &sa, 0) == 0 {
        CloseHandle(in_read);
        CloseHandle(in_write);
        return Err(AppError::inner("创建输出管道失败"));
    }
    if CreatePipe(&mut err_read, &mut err_write, &sa, 0) == 0 {
        CloseHandle(in_read);
        CloseHandle(in_write);
        CloseHandle(out_read);
        CloseHandle(out_write);
        return Err(AppError::inner("创建错误管道失败"));
    }

    let mut si: STARTUPINFOW = std::mem::zeroed();
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = out_write;
    si.hStdError = err_write;
    si.hStdInput = in_read;

    let mut pi: PROCESS_INFORMATION = std::mem::zeroed();

    let mut cmdline = String::new();
    cmdline.push_str(&quote_arg(&plan.java_path));
    for a in &plan.args {
        cmdline.push(' ');
        cmdline.push_str(&quote_arg(a));
    }
    let mut cmd_w = wide(&cmdline);
    let app_w = wide(&plan.java_path);
    let dir_w = wide(&plan.working_dir.to_string_lossy());

    let ok = CreateProcessW(
        app_w.as_ptr(),
        cmd_w.as_mut_ptr(),
        &sa,
        &sa,
        1,
        CREATE_NO_WINDOW | match util::load_settings().process_priority.as_str() {
            "lower" => windows_sys::Win32::System::Threading::BELOW_NORMAL_PRIORITY_CLASS,
            "higher" => windows_sys::Win32::System::Threading::ABOVE_NORMAL_PRIORITY_CLASS,
            _ => windows_sys::Win32::System::Threading::NORMAL_PRIORITY_CLASS,
        },
        std::ptr::null(),
        dir_w.as_ptr(),
        &si,
        &mut pi,
    );
    // 父进程关闭所有管道端；子进程从继承的读/写端使用
    CloseHandle(in_read);
    CloseHandle(in_write);
    CloseHandle(out_write);
    CloseHandle(err_write);

    if ok == 0 {
        let err = std::io::Error::last_os_error();
        CloseHandle(out_read);
        CloseHandle(err_read);
        util::append_log("ERROR", &format!("启动 java 失败: {}", err));
        return Err(AppError::inner(format!("启动 java 失败: {}（请检查 Java 路径）", err)));
    }

    spawn_reader(app.clone(), out_read, "INFO");
    spawn_reader(app.clone(), err_read, "WARN");

    CloseHandle(pi.hThread);
    Ok((pi.hProcess, pi.dwProcessId))
}

fn latest_crash_report(game_dir: &Path) -> Option<String> {
    let dir = game_dir.join("crash-reports");
    let mut best: Option<(std::path::PathBuf, std::time::SystemTime)> = None;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("txt") {
                continue;
            }
            let mt = e
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().map(|(_, t)| mt > *t).unwrap_or(true) {
                best = Some((p, mt));
            }
        }
    }
    best.map(|(p, _)| p.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn launch_game(app: AppHandle, version: String) -> ApiResp<GameState> {
    let session = match Session::begin(app.clone(), &version) {
        Ok(session) => session,
        Err(e) => return ApiResp::err(e.code, e.msg),
    };
    let app2 = app.clone();
    let r = session.run(async {
        if state_snapshot().running {
            return Err(AppError::param("游戏已在运行中"));
        }
        version::check_name(&version)?;
        let root = util::game_dir();
        let version_dir = root.join("versions").join(&version);
        let profile = super::profile::read_from_version_dir(&version_dir);
        let game_dir = profile.game_dir(&root, &version_dir);
        let kind=util::current_account().map(|a|a.kind).unwrap_or_else(||"offline".into());
        if !profile.login_mode.is_empty() && profile.login_mode!=kind {
            return Err(AppError::param(if profile.login_mode=="microsoft" {"此版本仅允许正版登录，请先选择微软账号"}else{"此版本设置为离线登录，请先切换账号"}));
        }
        if version::is_installing(&version) {
            return Err(crate::error::AppError::param(
                "该版本正在下载/安装中，请等待安装完成后再启动",
            ));
        }
        // 启动前完整性校验（缺失文件自动补齐）
        session.advance(Phase::Files)?;
        let merged = version::ensure_runtime_files(&app2, &version).await?;
        let merged = if merged.get("mainClass").is_none() {
            version::resolve_version_json(&version)?
        } else {
            merged
        };
        // 按当前版本 JSON 的 javaVersion 自动选择 Java；缺失时自动下载
        session.advance(Phase::Java)?;
        let mut settings = util::load_settings();
        profile.apply(&mut settings)?;
        let runtime = if profile.java_path.is_empty() {
            java::ensure_java_for_version(Some(&app2), &version).await?
        } else {
            let java = java::detect_java(Path::new(&profile.java_path))
                .ok_or_else(||AppError::param("版本指定的 Java 不可用，请在版本设置中重新选择"))?;
            let required = java::required_major_for(&version);
            if java.major != required {
                return Err(AppError::param(format!("当前版本需要 Java {}，请在版本设置中修改 Java 或恢复自动选择",required)));
            }
            java
        };
        session.advance(Phase::Options)?;
        let memory = if settings.auto_memory && profile.memory_mb.is_none() {
            estimate_memory(Some(game_dir))
        } else {
            None
        };
        let size = if settings.follow_launcher_size && !settings.fullscreen {
            app2.get_webview_window("main")
                .and_then(|w| w.inner_size().ok())
                .map(|s| (s.width, s.height))
        } else {
            None
        };
        preferences::resolve(&mut settings, &profile, &runtime, memory, size);
        settings.java_path = runtime.path;
        let plan = build_plan(&merged, &version, &settings, &profile, game_dir.to_path_buf())?;
        // Only commit first-run preferences once cancellation can no longer win.
        session.advance(Phase::Starting)?;
        if settings.first_launch_chinese {
            let base = version::base_game_version(&version).unwrap_or_else(|_| version.clone());
            if let Err(e) = preferences::first_language(&plan.working_dir, &base, &merged) {
                util::append_log("WARN", &format!("无法设置首次启动语言：{e}"));
            }
        }
        STOPPING.store(false, Ordering::SeqCst);

        util::append_log(
            "INFO",
            &format!(
                "启动 {} | java={} | mainClass={}",
                version, plan.java_path, plan.main_class
            ),
        );
        // Game arguments may contain account tokens. Log only the argument count.
        util::append_log("INFO", &format!("启动参数数量：{}", plan.args.len()));

        let (handle, pid) = unsafe { start_process(&app2, &plan)? };
        let generation = RUN_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        if let Ok(mut h) = PROCESS_HANDLE.lock() {
            *h = Some(handle as usize);
        }
        let st = GameState {
            running: true,
            version: version.clone(),
            pid,
            started_at: util::now_string(),
            exit_code: None,
            crashed: false,
        };
        set_state(st.clone());

        let visibility = settings.launcher_visibility;
        if let Some(window)=app2.get_webview_window("main") {
            match visibility.as_str() {
                "minimize"=>{let _=window.minimize();},
                "hide" | "hide_exit"=>{let _=window.hide();},
                _=>{}
            }
        }
        // 退出监听线程
        let app3 = app2.clone();
        let hval = handle as usize;
        let game_dir_for_wait = plan.working_dir;
        let title = plan.window_title;
        std::thread::spawn(move || {
            unsafe {
                // Keep the original process handle alive while the game can refresh its caption.
                // With the default title there is no periodic wake-up or window enumeration.
                if let Some(title) = title {
                    while WaitForSingleObject(hval as HANDLE, 1000) == WAIT_TIMEOUT {
                        window_title::apply(pid, &title);
                    }
                } else {
                    WaitForSingleObject(hval as HANDLE, INFINITE_WAIT);
                }
                let mut code: u32 = 0;
                let known_exit = GetExitCodeProcess(hval as HANDLE, &mut code) != 0;
                CloseHandle(hval as HANDLE);

                // 强制终止后用户可能已经启动了新游戏；旧监听线程只负责
                // 关闭自己的句柄，绝不能修改新一代进程的状态或句柄。
                if RUN_GENERATION.load(Ordering::SeqCst) != generation {
                    util::append_log("INFO", "上一代游戏进程已退出，忽略过期状态更新");
                    return;
                }

                let code = code as i32;
                let stopped = STOPPING.swap(false, Ordering::SeqCst);
                let mut st = state_snapshot();
                st.running = false;
                st.exit_code = Some(code);
                st.crashed = code != 0 && !stopped;
                set_state(st.clone());
                if let Ok(mut h) = PROCESS_HANDLE.lock() {
                    if *h == Some(hval) {
                        *h = None;
                    }
                }
                let crash_report = if st.crashed {
                    latest_crash_report(&game_dir_for_wait)
                } else {
                    None
                };
                util::append_log(
                    if st.crashed { "ERROR" } else { "INFO" },
                    &format!(
                        "游戏进程退出，退出码 {}{}",
                        code,
                        crash_report
                            .as_ref()
                            .map(|p| format!("，崩溃报告 {}", p))
                            .unwrap_or_default()
                    ),
                );
                let _ = app3.emit(
                    "game-exit",
                    json!({
                        "code": code,
                        "crashed": st.crashed,
                        "version": st.version,
                        "crashReport": crash_report
                    }),
                );
                if matches!(visibility.as_str(), "hide" | "hide_exit")
                    && RUN_GENERATION.load(Ordering::SeqCst) == generation
                {
                    let busy = super::server::busy() || is_launching() || version::INSTALL_LOCK.try_lock().is_err();
                    if preferences::quit_after_game(&visibility, known_exit.then_some(code), stopped, busy) {
                        app3.exit(0);
                    } else if let Some(window) = app3.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.set_focus();
                    }
                }
            }
        });

        Ok::<GameState, AppError>(st)
    }).await;

    to_resp(r)
}

#[tauri::command]
pub fn stop_game(app: AppHandle) -> ApiResp<()> {
    let handle = PROCESS_HANDLE.lock().ok().and_then(|h| *h);
    match handle {
        Some(h) => {
            STOPPING.store(true, Ordering::SeqCst);
            let ok = unsafe { TerminateProcess(h as HANDLE, 1) };
            if ok == 0 {
                STOPPING.store(false, Ordering::SeqCst);
                let err = std::io::Error::last_os_error();
                util::append_log("ERROR", &format!("终止游戏进程失败: {}", err));
                return ApiResp::err(500, format!("终止游戏进程失败：{}", err));
            }
            util::append_log("WARN", "用户强制终止游戏进程");
            // 使旧进程监听线程失效，避免它把随后启动的新游戏标记为已退出。
            RUN_GENERATION.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut hh) = PROCESS_HANDLE.lock() {
                *hh = None;
            }
            let mut st = state_snapshot();
            st.running = false;
            st.exit_code = Some(-1);
            st.crashed = false;
            set_state(st);
            STOPPING.store(false, Ordering::SeqCst);
            if let Some(window) = app.get_webview_window("main") {
                if matches!(window.is_visible(), Ok(false)) {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            ApiResp::ok(())
        }
        None => ApiResp::err(400, "当前没有运行中的游戏"),
    }
}
