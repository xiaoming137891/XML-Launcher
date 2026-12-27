//! Server installs share catalogue and file verification with client downloads, never a client path.
use super::*;
use crate::{commands::download as dl, models::ProjectVersion};
use std::collections::{HashMap, HashSet, VecDeque};
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}
async fn resolve(
    s: &Server,
    cf: bool,
    id: &str,
    file: Option<&str>,
) -> AppResult<(ProjectVersion, bool)> {
    require(
        valid_id(id) && file.is_none_or(valid_id),
        "项目或文件编号无效",
    )?;
    let (v, unknown) = if cf {
        require(id.parse::<u64>().is_ok(), "CurseForge 项目编号无效")?;
        let raw = dl::cf_resolve_file(id, file, &s.mc, &s.loader).await?;
        require(
            raw["modId"].as_u64() == id.parse::<u64>().ok(),
            "文件归属与项目不符",
        )?;
        (dl::cf_file_to_version(&raw), true)
    } else {
        let project =
            util::get_json_auto_with(&format!("{}/project/{id}", dl::MODRINTH), 15).await?;
        require(
            project["project_type"] == "mod" && project["id"] == id,
            "未找到对应 Mod",
        )?;
        require(
            project["server_side"] != "unsupported",
            &format!("{} 仅支持客户端", text(&project, "title")),
        )?;
        let v = if let Some(f) = file {
            dl::mod_files::modrinth_file(id, f).await?
        } else {
            dl::fetch_versions(id, &s.mc, &s.loader)
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| param(format!("{} 没有匹配的前置版本", text(&project, "title"))))?
        };
        (
            v,
            !matches!(text(&project, "server_side"), "required" | "optional"),
        )
    };
    dl::mod_files::validate_compatibility(&v, &s.mc, &s.loader)?;
    require(
        safe_name(&v.filename)
            && util::sanitize(&v.filename) == v.filename
            && v.filename.to_ascii_lowercase().ends_with(".jar")
            && v.sha1.len() == 40
            && v.sha1.bytes().all(|b| b.is_ascii_hexdigit())
            && v.download_url.starts_with("https://")
            && (1..=1024 * 1024 * 1024).contains(&v.file_size),
        "文件缺少有效的 JAR、下载地址、大小或校验值",
    )?;
    Ok((v, unknown))
}
fn mod_ids(path: &Path) -> AppResult<Vec<String>> {
    let mut zip = zip::ZipArchive::new(File::open(path)?).map_err(|_| param("无效的 Mod 文件"))?;
    for name in [
        "fabric.mod.json",
        "META-INF/mods.toml",
        "META-INF/neoforge.mods.toml",
    ] {
        let Ok(f) = zip.by_name(name) else { continue };
        let mut raw = String::new();
        f.take(1024 * 1024).read_to_string(&mut raw)?;
        if name.ends_with("json") {
            let v: Value = serde_json::from_str(&raw)?;
            return Ok(v["id"].as_str().map(str::to_owned).into_iter().collect());
        }
        if let Ok(v) = raw.parse::<toml::Table>() {
            return Ok(v
                .get("mods")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v.get("modId")?.as_str().map(str::to_owned))
                .collect());
        }
    }
    Ok(vec![])
}
fn check_target(s: &Server) -> AppResult<PathBuf> {
    require(
        s.dir.is_dir()
            && !s.dir.ancestors().any(linked)
            && !archive::overlap(&s.dir, &util::configured_game_dir().join("versions")),
        "请选择独立的服务器目录",
    )?;
    let dir = child(&s.dir, "mods")?;
    require(!dir.exists() || dir.is_dir(), "mods 路径不是目录")?;
    Ok(dir)
}
pub(super) async fn manage(s: &Server, p: &Value, installing: bool) -> AppResult<Value> {
    require(
        matches!(&s.loader[..], "forge" | "neoforge" | "fabric")
            && valid_id(&s.mc.replace('.', "-")),
        "请先在可视化配置中确认游戏版本和加载器",
    )?;
    let dir = check_target(s)?;
    let source = text(p, "source");
    require(matches!(source, "modrinth" | "curseforge"), "未知下载源")?;
    let cf = source == "curseforge";
    let choices = strings(&p["optional"]);
    let mut optional = vec![];
    let mut conflicts = HashSet::new();
    let mut queue = VecDeque::from([(
        text(p, "project").to_owned(),
        Some(text(p, "file").to_owned()),
    )]);
    let mut seen = HashMap::<String, String>::new();
    let mut names = HashSet::new();
    let mut rows = vec![];
    let mut pending = vec![];
    while let Some((id, file)) = queue.pop_front() {
        check()?;
        if let Some(prev) = seen.get(&id) {
            require(
                file.as_ref().is_none_or(|f| f == prev),
                "存在互相冲突的前置版本",
            )?;
            continue;
        }
        require(seen.len() < 64, "依赖数量过多，请检查项目")?;
        progress(&format!("正在检查项目与前置 · {id}"), 0, 0);
        let (v, unknown) = resolve(s, cf, &id, file.as_deref()).await?;
        seen.insert(id.clone(), v.id.clone());
        require(
            names.insert(v.filename.to_lowercase()),
            "多个项目返回了同名文件",
        )?;
        let dest = child(&dir, &v.filename)?;
        let installed = dest.exists();
        require(
            !installed || util::file_matches(&dest, Some(&v.sha1)),
            &format!("{} 已存在且校验不同，未覆盖", v.filename),
        )?;
        require(
            !child(&dir, &format!("{}.disabled", v.filename))?.exists(),
            &format!("{} 已停用，请先启用", v.filename),
        )?;
        rows.push(json!({"id":id,"file":v.filename,"hash":v.sha1,"bytes":v.file_size,"installed":installed,"unknown":unknown}));
        for dep in &v.dependencies {
            let Some(pid) = dep.project_id.as_ref() else {
                require(dep.dependency_type != "required", "无法识别必需前置")?;
                continue;
            };
            require(
                valid_id(pid) && (!cf || pid.parse::<u64>().is_ok()),
                "前置项目编号无效",
            )?;
            let requested = dep.version_id.clone().filter(|v| v != "0" && !v.is_empty());
            match &dep.dependency_type[..] {
                "required" => queue.push_back((pid.clone(), requested)),
                "optional" => {
                    if optional.iter().any(|x: &Value| x["id"] == *pid) {
                        continue;
                    }
                    require(optional.len() < 64, "可选前置过多")?;
                    check()?;
                    let title = if cf {
                        dl::cf_mod_name(pid).await
                    } else {
                        util::get_json_auto_with(&format!("{}/project/{pid}", dl::MODRINTH), 8)
                            .await
                            .ok()
                            .and_then(|v| v["title"].as_str().map(str::to_owned))
                            .unwrap_or_else(|| pid.clone())
                    };
                    optional.push(json!({"id":pid,"title":title}));
                    if choices.contains(pid) {
                        queue.push_back((pid.clone(), requested))
                    }
                }
                "incompatible" => {
                    conflicts.insert(pid.clone());
                }
                _ => {}
            }
        }
        if !installed {
            pending.push(v)
        }
    }
    require(
        !conflicts.iter().any(|id| seen.contains_key(id)),
        "所选项目声明互不兼容",
    )?;
    let mut warnings = conflicts.into_iter().collect::<Vec<_>>();
    warnings.sort();
    let view = json!({"items":rows,"optional":optional,"conflicts":warnings,"dir":dir,"mc":s.mc,"loader":s.loader});
    if !installing {
        return Ok(view);
    }
    require(
        view == p["preview"],
        "文件、依赖或安装位置已变化，请重新预览",
    )?;
    let stage = archive::Stage::new(&s.dir.join(uid()))?;
    let total = pending.iter().map(|v| v.file_size).sum();
    let mut done = 0;
    let mut ids = HashSet::new();
    if dir.is_dir() {
        for item in fs::read_dir(&dir)? {
            let item = item?;
            if item.file_type()?.is_file() && library::mod_file(&item.file_name().to_string_lossy())
            {
                ids.extend(mod_ids(&item.path()).unwrap_or_default())
            }
        }
    }
    for v in &pending {
        check()?;
        progress(&format!("正在下载 {}", v.filename), done, total);
        let path = child(&stage.0, &v.filename)?;
        let task = util::DlTask::new(
            v.download_url.clone(),
            path.clone(),
            Some(v.sha1.clone()),
            v.filename.clone(),
        )
        .with_size(v.file_size);
        let download = util::download_many_quiet(None, "server-mod", vec![task], 1);
        tokio::pin!(download);
        loop {
            tokio::select! {r=&mut download=>{r?;break},_=tokio::time::sleep(std::time::Duration::from_millis(200))=>{check()?;let n=path.metadata().map_or(0,|m|m.len());progress(&format!("正在下载 {}",v.filename),done+n.min(v.file_size),total);}}
        }
        check()?;
        require(
            path.metadata()?.len() == v.file_size && util::file_matches(&path, Some(&v.sha1)),
            "下载内容校验失败",
        )?;
        require(
            install::side(&path) != "client",
            &format!("{} 仅支持客户端", v.filename),
        )?;
        for id in mod_ids(&path)? {
            require(
                ids.insert(id.clone()),
                &format!("已存在同一 Mod 的其他版本 · {id}"),
            )?
        }
        done += v.file_size;
    }
    check()?;
    require(
        check_target(s)? == dir && !runtime::active().is_some_and(|id| id == s.id),
        "服务器状态已变化",
    )?;
    fs::create_dir_all(&dir)?;
    let mut added = vec![];
    let commit = (|| -> AppResult<()> {
        for v in &pending {
            check()?;
            let dest = child(&dir, &v.filename)?;
            library::copy_new(&stage.0.join(&v.filename), &dest)?;
            added.push(dest);
        }
        Ok(())
    })();
    if let Err(e) = commit {
        for path in added {
            let _ = fs::remove_file(path);
        }
        return Err(e);
    }
    Ok(json!(pending.len()))
}
