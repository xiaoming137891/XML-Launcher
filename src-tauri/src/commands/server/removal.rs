//! Delete only a revalidated inventory. Never recursively remove a user-provided path.
use super::*;
use archive::{normalized, overlap};
use ring::digest::{Context, SHA256};
use std::os::windows::fs::OpenOptionsExt;
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Export {
    path: PathBuf,
    hash: String,
}
fn checksum(path: &Path) -> AppResult<String> {
    let mut f = File::open(path)?;
    let mut h = Context::new(&SHA256);
    let mut buf = [0; 65536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:?}", h.finish()))
}
fn ordinary(path: &Path) -> AppResult<()> {
    absolute(path)?;
    require(
        path.ancestors().all(|p| !linked(p))
            && path.components().all(|part| match part {
                std::path::Component::Normal(n) => safe_name(&n.to_string_lossy()),
                _ => true,
            }),
        "不能操作目录链接或特殊路径",
    )
}
fn roots(s: &Server) -> Vec<PathBuf> {
    let mut list = vec![s.dir.clone(), s.data(), s.backups()];
    list.extend(s.backup_history.iter().cloned());
    list
}
pub(super) fn export_target(lib: &Library, s: &Server, p: &Value) -> AppResult<()> {
    let path = s
        .export
        .join(format!("{}.zip", text(p, "name").trim_end_matches(".zip")));
    ordinary(&path)?;
    require(
        !lib.servers
            .iter()
            .flat_map(roots)
            .any(|dir| overlap(&path, &dir)),
        "请选择服务器和备份目录以外的导出位置",
    )
}
pub(super) fn record(s: &mut Server, path: &Path) -> AppResult<()> {
    let hash = checksum(path)?;
    s.exports
        .retain(|e| normalized(&e.path) != normalized(path));
    s.exports.push(Export {
        path: path.into(),
        hash,
    });
    Ok(())
}
fn protect(lib: &Library, s: &Server, path: &Path) -> AppResult<()> {
    ordinary(path)?;
    let dir = normalized(path);
    let blocked = "此位置包含系统、启动器、游戏或其他服务器的数据，只能从列表移除";
    require(
        dir.parent().is_some() && path.file_name().is_some(),
        blocked,
    )?;
    for p in [
        Some(util::launcher_base_dir()),
        Some(util::exe_dir()),
        Some(util::launcher_dir()),
        Some(home()),
        dirs::home_dir(),
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
        dirs::data_dir(),
        dirs::data_local_dir(),
        dirs::picture_dir(),
        dirs::video_dir(),
        dirs::audio_dir(),
        Some(std::env::temp_dir()),
    ]
    .into_iter()
    .flatten()
    {
        require(!normalized(&p).starts_with(&dir), blocked)?;
    }
    for key in [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "PUBLIC",
    ] {
        if let Some(v) = std::env::var_os(key) {
            require(!overlap(path, Path::new(&v)), blocked)?;
        }
    }
    let settings = util::load_settings();
    for folder in settings
        .recent_game_dirs
        .iter()
        .chain(settings.named_game_dirs.values())
    {
        if Path::new(folder).is_absolute() {
            require(!overlap(path, Path::new(folder)), blocked)?;
        }
    }
    require(!overlap(path, &util::configured_game_dir()), blocked)?;
    if dir.starts_with(normalized(&util::launcher_dir())) && dir == normalized(&s.dir) {
        require(dir.starts_with(normalized(&home())), blocked)?;
    }
    for other in &lib.servers {
        if other.id != s.id {
            require(
                !roots(other).iter().any(|p| overlap(path, p))
                    && !other.exports.iter().any(|e| overlap(path, &e.path)),
                blocked,
            )?;
        }
    }
    Ok(())
}
struct Inventory {
    report: Value,
    items: Vec<(PathBuf, bool)>,
}
fn scan(lib: &Library, s: &Server) -> AppResult<Inventory> {
    require(
        Uuid::parse_str(&s.id).is_ok() && safe_name(&s.id),
        "服务器编号异常",
    )?;
    let mut targets = vec![];
    let mut items = vec![];
    let mut bytes = 0u64;
    let mut h = Context::new(&SHA256);
    h.update(&serde_json::to_vec(s)?);
    let mut seen = Vec::<PathBuf>::new();
    for (idx, dir) in roots(s).into_iter().enumerate() {
        if idx > 0 {
            require(dir.file_name() == Some(s.id.as_ref()), "备份目录归属不明")?;
        }
        protect(lib, s, &dir)?;
        if !dir.try_exists()? || seen.iter().any(|d| normalized(&dir).starts_with(d)) {
            continue;
        }
        require(
            dir.is_dir() && !seen.iter().any(|d| d.starts_with(normalized(&dir))),
            "服务器和备份目录重叠，请先检查路径",
        )?;
        if idx == 0 && fs::read_dir(&dir)?.next().is_some() {
            require(
                dir.join("server.properties").is_file() || !archive::entries(&dir)?.is_empty(),
                "未找到服务器入口，请检查目录或仅从列表移除",
            )?;
        }
        seen.push(normalized(&dir));
        let start = bytes;
        for file in WalkDir::new(&dir)
            .sort_by_file_name()
            .follow_links(false)
            .contents_first(true)
        {
            let f = file.map_err(err)?;
            let path = f.path();
            require(!linked(path), "检测到链接，请移除链接后重试")?;
            if f.file_name() == "session.lock" {
                File::options()
                    .read(true)
                    .share_mode(0)
                    .open(path)
                    .map_err(|_| param("世界仍在使用，请先关闭服务器"))?;
            }
            let meta = path.symlink_metadata()?;
            require(meta.is_dir() || meta.is_file(), "存在特殊文件")?;
            if meta.is_file() {
                bytes += meta.len();
            }
            h.update(&serde_json::to_vec(&(path, meta.len(), meta.modified()?))?);
            require(items.len() < 500000, "目录内文件过多，请检查服务器路径")?;
            items.push((path.to_owned(), meta.is_dir()));
        }
        targets.push(json!({"path":dir,"bytes":bytes-start}));
    }
    let mut exports = vec![];
    for e in &s.exports {
        ordinary(&e.path)?;
        if !e.path.try_exists()? {
            continue;
        }
        require(
            !seen.iter().any(|d| normalized(&e.path).starts_with(d)),
            "导出包位于待删除目录内，请先移到安全位置",
        )?;
        let valid = e.path.is_file()
            && e.path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("zip"))
            && checksum(&e.path)? == e.hash
            && protect(lib, s, &e.path).is_ok();
        exports.push(json!({"path":e.path,"bytes":e.path.metadata()?.len(),"valid":valid}));
    }
    h.update(&serde_json::to_vec(&exports)?);
    let report = json!({"targets":targets,"bytes":bytes,"exports":exports,"token":format!("{:?}",h.finish())});
    Ok(Inventory { report, items })
}
pub(super) fn preview(lib: &Library, s: &Server) -> AppResult<Value> {
    Ok(scan(lib, s)?.report)
}
pub(super) fn execute(lib: &Library, s: &Server, p: &Value) -> AppResult<()> {
    require(
        !s.name.trim().is_empty() && text(p, "name") == s.name,
        "服务器名称不匹配",
    )?;
    let Inventory { report, items } = scan(lib, s)?;
    require(p["token"] == report["token"], "删除范围已变化，请重新预览")?;
    let selected = strings(&p["exports"]);
    let exports = report["exports"].as_array().unwrap();
    for path in &selected {
        require(
            exports
                .iter()
                .any(|v| v["valid"] == true && text(v, "path") == path),
            "导出文件已变化，已取消删除",
        )?;
    }
    // Remove app-owned metadata last. If a backup is locked the server remains accessible.
    let mut items = items;
    items.sort_by_key(|(path, _)| {
        if path.starts_with(&s.dir) {
            1
        } else if path.starts_with(s.data()) {
            2
        } else {
            0
        }
    });
    for (path, is_dir) in selected
        .iter()
        .map(|p| (PathBuf::from(p), false))
        .chain(items)
    {
        ordinary(&path)?;
        let result = if is_dir {
            fs::remove_dir(&path)
        } else {
            fs::remove_file(&path)
        };
        result.map_err(|e| {
            err(format!(
                "删除未完成，已保留登记。请检查 {} 后重试。{e}",
                path.display()
            ))
        })?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_locations() {
        let s = Server::default();
        let l = Library::default();
        for path in [
            dirs::home_dir().unwrap(),
            util::launcher_dir(),
            util::configured_game_dir(),
            PathBuf::from(r"C:\"),
        ] {
            assert!(protect(&l, &s, &path).is_err())
        }
    }
    #[test]
    fn preview_is_bound_to_inventory() {
        let root = std::env::temp_dir().join(uid());
        let stage = archive::Stage::new(&root).unwrap();
        let dir = stage.0.join("copy");
        fs::create_dir(&dir).unwrap();
        let mut s = Server {
            id: uid(),
            dir: dir.clone(),
            name: "QA".into(),
            backup: stage.0.join("backups"),
            ..Server::default()
        };
        let lib = Library::default();
        fs::write(dir.join("server.jar"), b"fixture").unwrap();
        let keep = stage.0.join("keep.zip");
        let del = stage.0.join("delete.zip");
        for p in [&keep, &del] {
            fs::write(p, b"zip").unwrap();
            record(&mut s, p).unwrap()
        }
        let mut p = preview(&lib, &s).unwrap();
        p["name"] = json!("wrong");
        assert!(execute(&lib, &s, &p).is_err());
        p["name"] = json!("QA");
        fs::write(dir.join("new"), b"world").unwrap();
        assert!(execute(&lib, &s, &p).is_err());
        p = preview(&lib, &s).unwrap();
        p["name"] = json!("QA");
        p["exports"] = json!([keep.parent().unwrap()]);
        assert!(execute(&lib, &s, &p).is_err());
        p["exports"] = json!([del]);
        execute(&lib, &s, &p).unwrap();
        assert!(keep.exists() && !del.exists() && !dir.exists());
    }
}
