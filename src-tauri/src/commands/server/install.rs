use super::*;
use std::{
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::Duration,
};
// Imported JARs may not include a version in their filename. Read only metadata.
pub(super) fn infer_version(s: &Server) -> Option<String> {
    for name in [&s.entry[..], "server.jar"] {
        if !name.ends_with(".jar") {
            continue;
        }
        let Some(mut jar) = child(&s.dir, name)
            .ok()
            .and_then(|p| File::open(p).ok())
            .and_then(|f| zip::ZipArchive::new(f).ok())
        else {
            continue;
        };
        if let Ok(file) = jar.by_name("version.json") {
            if let Ok(v) = serde_json::from_reader::<_, Value>(file.take(1024 * 1024)) {
                if supported(text(&v, "id")) {
                    return Some(text(&v, "id").to_owned());
                }
            }
        }
        if let Ok(file) = jar.by_name("META-INF/versions.list") {
            let mut buf = String::new();
            let _ = file.take(16384).read_to_string(&mut buf);
            if let Some(id) = buf.split_whitespace().nth(1).filter(|id| supported(id)) {
                return Some(id.to_owned());
            }
        };
    }
    None
}
pub(super) fn side(path: &Path) -> &'static str {
    let read = || -> Option<Value> {
        let mut jar = zip::ZipArchive::new(File::open(path).ok()?).ok()?;
        let file = jar.by_name("fabric.mod.json").ok()?;
        serde_json::from_reader(file.take(1024 * 1024)).ok()
    };
    match read().as_ref().and_then(|m| m["environment"].as_str()) {
        Some("client") => "client",
        Some("*" | "server") => "server",
        _ => "unknown",
    }
}
fn local(name: &str) -> AppResult<PathBuf> {
    library::owned_version_dir(name)?;
    Ok(profile::instance_game_dir(name))
}
pub(super) fn instance(name: &str) -> AppResult<Value> {
    let path = local(name)?;
    let mut mods = Vec::new();
    let mut worlds = Vec::new();
    let dir = child(&path, "mods")?;
    if dir.is_dir() {
        for f in fs::read_dir(dir)? {
            check()?;
            let f = f?;
            let n = f.file_name().to_string_lossy().to_string();
            if f.file_type()?.is_file() && n.to_lowercase().ends_with(".jar") {
                mods.push(json!({"name":n,"side":side(&f.path())}));
            }
        }
    }
    let saves = child(&path, "saves")?;
    if saves.is_dir() {
        for f in fs::read_dir(saves)? {
            let f = f?;
            if f.file_type()?.is_dir() && f.path().join("level.dat").is_file() {
                worlds.push(f.file_name().to_string_lossy().to_string());
            }
        }
    }
    Ok(json!({"mods":mods,"worlds":worlds}))
}
fn from_instance(s: &Server, dir: &Path, p: &Value) -> AppResult<()> {
    let src = local(&s.instance)?;
    let running = super::super::launch::running_version();
    require(
        running.is_empty() || profile::instance_game_dir(&running) != src,
        "请先退出使用该实例的游戏",
    )?;
    fs::create_dir_all(dir.join("mods"))?;
    for name in &s.mods {
        check()?;
        require(library::mod_file(name), "无效的 Mod 文件名")?;
        let file = child(&src, &format!("mods/{name}"))?;
        if side(&file) != "client" {
            library::copy_new(&file, &dir.join("mods").join(name))?;
        }
    }
    if yes(p, "copyConfig") {
        for folder in ["config", "defaultconfigs", "kubejs", "scripts"] {
            let from = child(&src, folder)?;
            if from.is_dir() {
                archive::copy_tree(&from, &dir.join(folder))?;
            }
        }
    }
    let world = text(p, "world");
    if !world.is_empty() {
        let name = text(&p["properties"], "level-name");
        require(safe_name(world) && safe_name(name), "世界名称无效")?;
        let from = child(&src, &format!("saves/{world}"))?;
        require(from.join("level.dat").is_file(), "未找到原存档")?;
        archive::copy_tree(&from, &dir.join(name))?;
    }
    Ok(())
}
fn supported(mc: &str) -> bool {
    semver::Version::parse(mc)
        .or_else(|_| semver::Version::parse(&format!("{mc}.0")))
        .is_ok_and(|v| v >= semver::Version::new(1, 18, 2))
}
async fn download(
    client: &reqwest::Client,
    url: &str,
    path: &Path,
    sha: &str,
    total: u64,
    what: &str,
) -> AppResult<()> {
    let mut res = client.get(url).send().await?.error_for_status()?;
    let size = if total == 0 {
        res.content_length().unwrap_or_default()
    } else {
        total
    };
    let mut done = 0;
    let mut file = File::create_new(path)?;
    while let Some(chunk) = res.chunk().await? {
        check()?;
        done += chunk.len() as u64;
        require(done <= 512 * 1024 * 1024, "服务端下载文件过大")?;
        file.write_all(&chunk)?;
        progress(what, done, size);
    }
    drop(file);
    require(
        done > 0
            && (size == 0 || done == size)
            && (sha.is_empty() || util::sha1_file(path).as_deref() == Some(sha)),
        "服务端下载校验失败",
    )?;
    let mut jar = zip::ZipArchive::new(File::open(path)?)?;
    jar.by_name("META-INF/MANIFEST.MF")?;
    Ok(())
}
fn maven_install(exe: &str, dir: &Path) -> AppResult<String> {
    let log = File::create_new(dir.join("xml-installer.log"))?;
    let mut proc = Command::new(exe)
        .current_dir(dir)
        .args(["-jar", "installer.jar", "--installServer"])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    let _job = runtime::job(&proc).inspect_err(|_| {
        let _ = proc.kill();
    })?;
    let start = std::time::Instant::now();
    loop {
        check()?;
        require(
            start.elapsed() < Duration::from_secs(900),
            "安装依赖超时，请检查网络",
        )?;
        if let Some(status) = proc.try_wait()? {
            if !status.success() {
                let data = fs::read_to_string(dir.join("xml-installer.log")).unwrap_or_default();
                return Err(err(format!(
                    "服务端安装器失败：{}",
                    data.lines().rev().take(4).collect::<Vec<_>>().join(" ")
                )));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(180));
    }
    fs::remove_file(dir.join("installer.jar"))?;
    archive::entries(dir)?
        .into_iter()
        .find(|v| v.ends_with("/win_args.txt"))
        .ok_or_else(|| param("安装器未生成 Windows 启动参数"))
}
pub(super) async fn install(
    app: &AppHandle,
    s: &mut Server,
    dir: &Path,
    p: &Value,
) -> AppResult<()> {
    require(supported(&s.mc), "新建支持 1.18.2 起的正式版")?;
    progress("读取 Minecraft 官方服务端清单", 0, 0);
    let client = util::http(300)?;
    let manifest = util::get_json(&client, version::MANIFEST_URL).await?;
    let info = manifest["versions"]
        .as_array()
        .and_then(|a| a.iter().find(|m| m["id"] == s.mc && m["type"] == "release"))
        .ok_or_else(|| param("该版本未列入正式版清单"))?;
    let metadata = client
        .get(text(info, "url"))
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;
    require(
        util::sha1_bytes(&metadata) == text(info, "sha1"),
        "版本元数据校验失败",
    )?;
    let meta: Value = serde_json::from_slice(&metadata)?;
    let server = &meta["downloads"]["server"];
    require(
        !text(server, "url").is_empty() && text(server, "sha1").len() == 40,
        "此版本没有官方服务端",
    )?;
    let major = meta["javaVersion"]["majorVersion"].as_i64().unwrap_or(17) as i32;
    let component = text(&meta["javaVersion"], "component");
    require(safe_name(component), "Java 组件信息不完整")?;
    check()?;
    progress(&format!("检查 Java {major}，缺少时自动下载"), 0, 0);
    if s.java.is_empty() {
        s.java = java::ensure_component(Some(app), major, component.into())
            .await?
            .path;
    } else {
        require(
            Path::new(&s.java).is_absolute()
                && Path::new(&s.java).file_name().is_some_and(|f| {
                    f.eq_ignore_ascii_case("java.exe") || f.eq_ignore_ascii_case("javaw.exe")
                })
                && java::detect_java(Path::new(&s.java)).is_some_and(|j| j.major == major),
            &format!("请选择 Java {major}"),
        )?;
    }
    check()?;
    let mc = &s.mc;
    let lv = &s.loader_version;
    s.original = false;
    s.script.clear();
    if s.loader != "vanilla" {
        require(
            safe_name(lv)
                && lv
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_-+.".contains(c)),
            "请选择加载器版本",
        )?;
    }
    match s.loader.as_str() {
        "vanilla" => {
            s.entry = "server.jar".into();
            download(
                &client,
                text(server, "url"),
                &dir.join(&s.entry),
                text(server, "sha1"),
                server["size"].as_u64().unwrap_or(0),
                "下载原版服务端",
            )
            .await?;
        }
        "fabric" => {
            let installers = util::get_json(
                &client,
                &format!("{}/versions/installer", version::FABRIC_META),
            )
            .await?;
            let ver = installers
                .as_array()
                .and_then(|rows| rows.iter().find(|v| v["stable"] == true))
                .and_then(|v| v["version"].as_str())
                .ok_or_else(|| err("未找到稳定版 Fabric 安装器"))?;
            s.entry = "fabric-server-launch.jar".into();
            let url = format!(
                "{}/versions/loader/{mc}/{lv}/{ver}/server/jar",
                version::FABRIC_META
            );
            download(
                &client,
                &url,
                &dir.join(&s.entry),
                "",
                0,
                "下载 Fabric 启动核心",
            )
            .await?;
            download(
                &client,
                text(server, "url"),
                &dir.join("server.jar"),
                text(server, "sha1"),
                server["size"].as_u64().unwrap_or(0),
                "下载原版服务端",
            )
            .await?;
        }
        "forge" | "neoforge" => {
            let url = if s.loader == "forge" {
                format!(
                    "{}/net/minecraftforge/forge/{mc}-{lv}/forge-{mc}-{lv}-installer.jar",
                    version::FORGE_MAVEN
                )
            } else {
                format!(
                    "{}{}",
                    version::NEOFORGE_MAVEN,
                    version::neoforge_installer_info(mc, lv).0
                )
            };
            progress("读取安装器校验信息", 0, 0);
            let checksum = format!("{url}.sha1");
            let hash = match util::get_text_auto(&checksum).await {
                Ok(value) => value,
                Err(first) => {
                    check()?;
                    util::get_text(&util::http(30)?, &checksum)
                        .await
                        .map_err(|_| {
                            AppError::api(format!(
                                "无法取得安装器校验信息，请稍后重试。{}",
                                first.msg
                            ))
                        })?
                }
            };
            let expected = hash
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            require(
                expected.len() == 40 && expected.chars().all(|c| c.is_ascii_hexdigit()),
                "安装器缺少校验信息",
            )?;
            check()?;
            progress("下载并校验服务端安装器", 0, 0);
            let installer = dir.join("installer.jar");
            let task = util::DlTask::new(
                url,
                installer.clone(),
                Some(expected.clone()),
                "installer.jar",
            );
            util::download_many_quiet(None, "server", vec![task], 1).await?;
            check()?;
            require(
                util::sha1_file(&installer).as_deref() == Some(expected.as_str()),
                "安装器校验未通过",
            )?;
            progress("安装服务端依赖，首次安装可能需要几分钟", 0, 0);
            s.entry = maven_install(&s.java, dir)?;
        }
        _ => return Err(param("请选择原版、Fabric、Forge 或 NeoForge")),
    }
    if !s.instance.is_empty() {
        from_instance(s, dir, p)?;
    }
    Ok(())
}
