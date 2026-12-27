//! Stream only regular file bytes. No extraction tool receives a destination path.
use super::*;
use std::{
    collections::{BTreeSet, HashSet},
    io,
    time::{SystemTime, UNIX_EPOCH},
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};
mod native;
const MAX: u64 = 128 * 1024 * 1024 * 1024;
pub(super) fn normalized(p: &Path) -> PathBuf {
    if let Ok(c) = p.canonicalize() {
        return PathBuf::from(c.to_string_lossy().to_lowercase());
    }
    if let (Some(parent), Some(name)) = (p.parent(), p.file_name()) {
        return normalized(parent).join(name.to_string_lossy().to_lowercase());
    }
    p.to_owned()
}
pub(super) fn overlap(a: &Path, b: &Path) -> bool {
    let (x, y) = (normalized(a), normalized(b));
    x.starts_with(&y) || y.starts_with(&x)
}
pub(super) struct Stage(pub PathBuf);
impl Stage {
    pub fn new(dest: &Path) -> AppResult<Self> {
        absolute(dest)?;
        require(!linked(dest), "不能使用链接目录")?;
        let parent = dest
            .parent()
            .ok_or_else(|| param("请选择磁盘下的独立子目录"))?;
        require(
            !dest.exists() || fs::read_dir(dest)?.next().is_none(),
            "目标目录非空，请新建空文件夹",
        )?;
        fs::create_dir_all(parent)?;
        let tmp = parent.join(format!(".xml-server-{}", uid()));
        fs::create_dir(&tmp)?;
        Ok(Self(tmp))
    }
    pub fn commit(mut self, dest: &Path) -> AppResult<()> {
        let empty = dest.is_dir();
        if empty {
            fs::remove_dir(dest)?;
        }
        if let Err(e) = fs::rename(&self.0, dest) {
            if empty {
                let _ = fs::create_dir(dest);
            }
            return Err(e.into());
        }
        self.0.clear();
        Ok(())
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn lower(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}
pub(super) fn packed(p: &Path) -> bool {
    p.is_file()
        && [".zip", ".7z", ".rar"]
            .iter()
            .any(|x| lower(p).ends_with(x))
}
fn script(n: &str) -> bool {
    n.ends_with(".bat") || n.ends_with(".cmd")
}
fn entry(n: &str) -> bool {
    script(n) || n.ends_with(".jar") || n == "win_args.txt"
}
pub(super) fn entries(root: &Path) -> AppResult<Vec<String>> {
    let mut items = Vec::new();
    for f in fs::read_dir(root)? {
        let f = f?;
        if f.file_type()?.is_file() && entry(&lower(&f.path())) {
            items.push(f.file_name().to_string_lossy().to_string());
        }
    }
    let libs = child(root, "libraries")?;
    if libs.is_dir() {
        for f in WalkDir::new(libs)
            .max_depth(8)
            .into_iter()
            .filter_entry(|e| !linked(e.path()))
            .flatten()
        {
            if f.file_name() == "win_args.txt" {
                items.push(
                    f.path()
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    items.sort();
    Ok(items)
}
pub(super) fn source_dir(src: &Path, root: &str) -> AppResult<PathBuf> {
    absolute(src)?;
    require(!linked(src), "请选择实际目录或文件")?;
    let p = if src.is_dir() {
        src
    } else {
        require(
            src.is_file() && entry(&lower(src)),
            "请选择服务器文件夹、JAR、BAT、CMD、ZIP、7Z 或 RAR",
        )?;
        src.parent().unwrap()
    };
    if root.is_empty() {
        Ok(p.to_owned())
    } else {
        child(p, root)
    }
}
fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}
fn visit(root: &Path, mut cb: impl FnMut(&str, &Path, u64) -> AppResult<()>) -> AppResult<()> {
    for f in WalkDir::new(root) {
        check()?;
        let f = f.map_err(err)?;
        require(!linked(f.path()), "目录含链接，请移除链接再继续")?;
        if f.file_type().is_file() {
            cb(
                &relative(root, f.path()),
                f.path(),
                f.metadata().map_err(err)?.len(),
            )?;
        }
    }
    Ok(())
}
fn stream(r: &mut dyn Read, w: &mut dyn Write, size: u64) -> AppResult<()> {
    let mut buf = [0u8; 65536];
    let mut done = 0;
    loop {
        check()?;
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        done += n as u64;
        require(done <= size, "文件大小变化或解压超限")?;
        w.write_all(&buf[..n])?;
    }
    require(done == size, "文件不完整，请检查压缩包或原目录")
}
pub(super) fn copy_tree(src: &Path, dest: &Path) -> AppResult<()> {
    require(!overlap(src, dest), "请将副本保存在原目录之外")?;
    let mut total = 0;
    visit(src, |_, _, len| {
        total += len;
        Ok(())
    })?;
    let mut done = 0;
    visit(src, |name, p, size| {
        progress(&format!("复制并校验 {name}"), done, total);
        let to = child(dest, name)?;
        fs::create_dir_all(to.parent().unwrap())?;
        stream(&mut File::open(p)?, &mut File::create_new(&to)?, size)?;
        let h = util::sha1_file(p);
        require(
            h.is_some() && h == util::sha1_file(&to),
            "副本校验失败，未切换路径",
        )?;
        done += size;
        Ok(())
    })
}
type Visitor<'a> = dyn FnMut(String, u64, &mut dyn Read) -> AppResult<()> + 'a;
fn unpack(
    src: &Path,
    mut cb: impl FnMut(&str, u64, &mut dyn Read) -> AppResult<()>,
) -> AppResult<()> {
    let mut seen = HashSet::new();
    let mut total = 0u64;
    let mut consume = |name: String, size: u64, reader: &mut dyn Read| {
        check()?;
        let clean = name.replace('\\', "/");
        let n = clean.trim_start_matches("./");
        require(
            n.split('/').all(safe_name) && seen.insert(n.to_lowercase()),
            "压缩包中有非法路径或重复文件",
        )?;
        total = total.saturating_add(size);
        require(
            seen.len() <= 200000 && total <= MAX,
            "超出 20 万个文件或 128 GB 解压限制",
        )?;
        cb(n, size, reader)
    };
    if !lower(src).ends_with(".zip") {
        return native::read(src, &mut consume);
    }
    let mut zip = ZipArchive::new(File::open(src)?)?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        require(
            !f.is_symlink() && !f.encrypted(),
            "不支持压缩包内的链接和加密文件",
        )?;
        let n = if std::str::from_utf8(f.name_raw()).is_err() {
            encoding_rs::GBK.decode(f.name_raw()).0.to_string()
        } else {
            f.name().to_owned()
        };
        consume(n, f.size(), &mut f)?;
    }
    Ok(())
}
fn under<'a>(name: &'a str, root: &str) -> Option<&'a str> {
    if root.is_empty() {
        Some(name)
    } else {
        name.strip_prefix(root)?.strip_prefix('/')
    }
}
pub(super) fn inspect(src: &Path) -> AppResult<Value> {
    absolute(src)?;
    let archive = packed(src);
    let mut names = Vec::new();
    let mut scripts = serde_json::Map::new();
    let mut bytes = 0;
    let mut push = |n: &str, size: u64, r: &mut dyn Read| {
        require(names.len() < 200000, "文件过多，请选择更具体的目录")?;
        bytes += size;
        names.push(n.to_string());
        if script(&n.to_lowercase()) && size <= 256 * 1024 && scripts.len() < 32 {
            let mut raw = Vec::new();
            stream(r, &mut raw, size)?;
            scripts.insert(n.to_owned(), runtime::parse(&config::decode(&raw)?.0));
        }
        Ok(())
    };
    if archive {
        unpack(src, &mut push)?;
    } else {
        let source = source_dir(src, "")?;
        visit(&source, |n, p, size| {
            if script(&n.to_lowercase()) {
                push(n, size, &mut File::open(p)?)
            } else {
                push(n, size, &mut io::empty())
            }
        })?;
    }
    let mut roots = BTreeSet::new();
    for n in &names {
        let (dir, base) = n.rsplit_once('/').unwrap_or(("", n));
        let low = base.to_lowercase();
        if dir.to_lowercase().split('/').any(|c| {
            matches!(
                c,
                "mods"
                    | "plugins"
                    | "libraries"
                    | "versions"
                    | "cache"
                    | "backups"
                    | "config"
                    | ".fabric"
            )
        }) {
            continue;
        }
        if entry(&low) || low == "server.properties" {
            roots.insert(dir);
        }
    }
    require(
        !roots.is_empty() && roots.len() <= 100,
        "未定位服务器根目录，请选择含启动脚本或服务端 JAR 的文件夹",
    )?;
    let mut options = vec![];
    let pattern =
        regex::Regex::new(r"(?:^|[^0-9.])((?:1\.\d{2}|2[6-9]\.\d+)(?:\.\d+)?)(?:$|[^0-9])")
            .unwrap();
    for root in roots {
        let files: Vec<_> = names.iter().filter_map(|n| under(n, root)).collect();
        let mut entries: Vec<_> = files
            .iter()
            .copied()
            .filter(|n| {
                (!n.contains('/') && entry(&n.to_lowercase()))
                    || (n.starts_with("libraries/") && n.ends_with("/win_args.txt"))
            })
            .collect();
        entries.sort_by_key(|n| {
            if src.is_file() && !archive && lower(src) == n.to_lowercase() {
                0
            } else if script(&n.to_lowercase()) {
                1
            } else if n.ends_with("win_args.txt") {
                2
            } else {
                3
            }
        });
        let worlds: Vec<_> = files
            .iter()
            .filter_map(|n| n.strip_suffix("/level.dat"))
            .collect();
        let mods = files
            .iter()
            .filter(|n| n.starts_with("mods/") && n.ends_with(".jar"))
            .count();
        let env = ["neoforge", "forge", "fabric"]
            .into_iter()
            .find(|k| {
                files
                    .iter()
                    .any(|n| n.to_lowercase().contains(k) && !n.starts_with("mods/"))
            })
            .unwrap_or("vanilla");
        let mc = entries
            .iter()
            .find_map(|n| pattern.captures(n).map(|cap| cap[1].to_owned()))
            .unwrap_or_default();
        options.push(
            json!({"root":root,"entries":entries,"worlds":worlds,"mods":mods,"loader":env,"mc":mc}),
        );
    }
    Ok(
        json!({"archive":archive,"bytes":bytes,"options":options,"scripts":scripts,"folder":if archive {None}else{Some(source_dir(src,"")?)}}),
    )
}
pub(super) fn import(src: &Path, root: &str, dest: &Path) -> AppResult<()> {
    if !packed(src) {
        return copy_tree(&source_dir(src, root)?, dest);
    }
    let mut count = 0;
    let mut total = 0;
    unpack(src, |n, size, _| {
        if under(n, root).is_some() {
            total += size;
        }
        Ok(())
    })?;
    unpack(src, |n, size, r| {
        if let Some(path) = under(n, root) {
            let target = child(dest, path)?;
            fs::create_dir_all(target.parent().unwrap())?;
            progress(&format!("解压 {path}"), count, total);
            stream(r, &mut File::create_new(target)?, size)?;
            count += size;
        }
        Ok(())
    })?;
    require(count > 0, "选定的目录为空")
}
pub(super) fn modify_mod(s: &Server, p: &Value) -> AppResult<Value> {
    let mods = child(&s.dir, "mods")?;
    fs::create_dir_all(&mods)?;
    if let Some(src) = p["file"].as_str() {
        let path = Path::new(src);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        require(library::mod_file(&name), "请选择 Mod JAR")?;
        library::copy_new(path, &child(&mods, &name)?)?;
    } else {
        let name = text(p, "name");
        require(library::mod_file(name), "Mod 名称无效")?;
        let to = name
            .strip_suffix(".disabled")
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{name}.disabled"));
        let dest = child(&mods, &to)?;
        require(!dest.exists(), "存在同名文件，未覆盖")?;
        fs::rename(child(&mods, name)?, dest)?;
    }
    Ok(Value::Null)
}
fn stamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}
fn group(n: &str, world: &str) -> &'static str {
    let first = n.split('/').next().unwrap_or_default();
    if first == world
        || n.contains("/level.dat")
        || first == format!("{world}_nether")
        || first == format!("{world}_the_end")
    {
        if n.split('/')
            .any(|v| matches!(v, "playerdata" | "stats" | "advancements"))
        {
            return "players";
        }
        return "world";
    }
    match first {
        "mods" | "plugins" => "mods",
        "config" | "defaultconfigs" | "server.properties" => "config",
        "logs" | "crash-reports" => "logs",
        "backups" | "backup" => "backup",
        "usercache.json" | "usernamecache.json" => "players",
        "ops.json" | "banned-ips.json" | "banned-players.json" | "whitelist.json" => "admins",
        "cache" | ".cache" | "eula.txt" => "skip",
        _ if script(n) || n.ends_with(".sh") => "scripts",
        _ => "runtime",
    }
}
fn pack(
    root: &Path,
    dest: &Path,
    include: impl Fn(&str) -> bool,
    extra: Option<&Path>,
) -> AppResult<PathBuf> {
    require(!dest.exists(), "已有同名文件，请修改导出名称")?;
    let parent = dest.parent().unwrap();
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(".{}.part", uid()));
    let mut files = vec![];
    let mut total = 0;
    visit(root, |n, p, len| {
        if include(n) {
            files.push((n.to_owned(), p.to_owned(), len));
            total += len;
        }
        Ok(())
    })?;
    if let Some(dir) = extra.filter(|d| d.is_dir()) {
        visit(dir, |n, p, len| {
            if n.ends_with(".zip") {
                files.push((format!("backups/xml/{n}"), p.to_owned(), len));
                total += len;
            }
            Ok(())
        })?;
    }
    require(!files.is_empty(), "没有符合条件的文件")?;
    let result = (|| -> AppResult<()> {
        let mut zip = ZipWriter::new(File::create_new(&tmp)?);
        let mut done = 0;
        for (name, path, len) in files {
            progress(&format!("压缩 {name}"), done, total);
            zip.start_file(
                name,
                SimpleFileOptions::default()
                    .large_file(len >= u32::MAX as u64)
                    .compression_level(Some(3)),
            )?;
            stream(&mut File::open(path)?, &mut zip, len)?;
            done += len;
        }
        zip.finish()?.sync_all()?;
        check()?;
        require(!dest.exists(), "导出文件已存在")?;
        fs::hard_link(&tmp, dest).or_else(|_| library::copy_new(&tmp, dest))?;
        Ok(())
    })();
    let _ = fs::remove_file(tmp);
    result?;
    Ok(dest.to_owned())
}
pub(super) fn export(s: &Server, p: &Value) -> AppResult<PathBuf> {
    let name = text(p, "name").trim_end_matches(".zip");
    require(safe_name(name), "请输入有效的导出名称")?;
    require(
        !normalized(&s.export).starts_with(normalized(&s.dir)),
        "请导出到服务器目录以外",
    )?;
    let choices = strings(&p["groups"]);
    let world = s.world()?;
    let share = yes(p, "share");
    let backup = s.backups();
    pack(
        &s.dir,
        &s.export.join(format!("{name}.zip")),
        |n| {
            let key = group(n, &world);
            if share {
                return matches!(key, "mods" | "runtime")
                    && (n.ends_with(".jar") || n.ends_with("/win_args.txt"))
                    && (n.starts_with("mods/") || n.starts_with("libraries/") || !n.contains('/'));
            }
            key != "skip" && choices.iter().any(|x| x == key)
        },
        (!share && choices.iter().any(|x| x == "backup")).then_some(&backup),
    )
}
pub(super) fn backup(s: &Server) -> AppResult<PathBuf> {
    let name = s.world()?;
    let world = child(&s.dir, &name)?;
    require(
        world.join("level.dat").is_file(),
        "世界尚未生成或找不到 level.dat",
    )?;
    require(!overlap(&world, &s.backups()), "备份路径不能与世界目录重叠")?;
    pack(
        &world,
        &s.backups().join(format!("{name}-{}.zip", stamp())),
        |n| n != "session.lock",
        None,
    )
}
pub(super) fn restore(s: &Server, name: &str) -> AppResult<Value> {
    require(safe_name(name) && name.ends_with(".zip"), "备份名称无效")?;
    let src = child(&s.backups(), name)?;
    let world = child(&s.dir, &s.world()?)?;
    let stage = Stage::new(&s.dir.join(format!(".restore-{}", uid())))?;
    import(&src, "", &stage.0)?;
    require(stage.0.join("level.dat").is_file(), "此备份缺少 level.dat")?;
    if !world.exists() {
        stage.commit(&world)?;
        return Ok(Value::Null);
    }
    let snapshot = backup(s)?;
    let old = s.dir.join(format!(".xml-previous-{}", uid()));
    check()?;
    fs::rename(&world, &old)?;
    if let Err(e) = stage.commit(&world) {
        fs::rename(old, world)?;
        return Err(e);
    }
    // Previous tree was fully read and backed up before the swap.
    if fs::remove_dir_all(&old).is_err() {
        return Err(err(format!("已恢复，旧世界仍保存在 {}", old.display())));
    }
    Ok(json!(snapshot))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scratch() -> Stage {
        let p = std::env::temp_dir().join(format!("server-test-{}", uid()));
        fs::create_dir(&p).unwrap();
        Stage(p)
    }
    #[test]
    fn wrapped_server_copy_and_backup_have_no_side_effects() {
        let d = scratch();
        let dir = d.0.join("原目录");
        let world = dir.join("world");
        fs::create_dir_all(&world).unwrap();
        fs::write(world.join("level.dat"), b"before").unwrap();
        fs::write(dir.join("start.cmd"), b"java -jar server.jar").unwrap();
        fs::write(dir.join("server.jar"), b"test").unwrap();
        let s = Server {
            id: uid(),
            dir: dir.clone(),
            backup: d.0.join("backups"),
            export: d.0.join("exports"),
            ..Default::default()
        };
        let zip = export(&s, &json!({"name":"分享","share":true})).unwrap();
        let a = inspect(&zip).unwrap();
        assert_eq!(a["options"][0]["entries"], json!(["server.jar"]));
        assert!(export(&s, &json!({"name":"分享","share":true})).is_err());
        let snapshot = backup(&s).unwrap();
        fs::write(world.join("level.dat"), b"after").unwrap();
        restore(&s, snapshot.file_name().unwrap().to_str().unwrap()).unwrap();
        assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"before");
        assert_eq!(fs::read_dir(s.backups()).unwrap().count(), 2);
        let other = d.0.join("迁移");
        copy_tree(&s.dir, &other).unwrap();
        assert_eq!(fs::read(other.join("world/level.dat")).unwrap(), b"before");
        assert!(world.join("level.dat").is_file());
        assert!(Stage::new(&s.dir).is_err());
        assert!(overlap(&dir, &dir.join("child")));
    }
    #[test]
    fn zip_only_extract_selected_root() {
        let d = scratch();
        let zip = d.0.join("test.zip");
        let mut writer = ZipWriter::new(File::create(&zip).unwrap());
        for name in [
            "外层/甲/server.jar",
            "外层/甲/mods/test.jar",
            "外层/乙/start.bat",
        ] {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"test").unwrap();
        }
        writer.finish().unwrap();
        let a = inspect(&zip).unwrap();
        assert_eq!(a["options"].as_array().unwrap().len(), 2);
        let out = d.0.join("out");
        import(&zip, "外层/甲", &out).unwrap();
        assert!(out.join("server.jar").is_file());
        assert!(!out.join("start.bat").exists());
        for n in ["../file", "a:b", "CON.txt", "/root", "a/./b", "server. "] {
            assert!(child(&out, n).is_err());
        }
    }
}

#[cfg(test)]
#[test]
fn windows_archive_bridge_reads_both_single_volume_formats() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    // Tiny, inert fixtures containing a text file named start.bat. Never execute it.
    for (ext,bytes,root) in [
        ("7z","N3q8ryccAAN4KpioHwAAAAAAAABqAAAAAAAAALjxCPoANRhLMpQjgwmq5PMbQ5EPKddHNduDivaTsf70F/8AAQQGAAEJHwAHCwEAASMDAQEFXQAAgAAMFgAICgHHPZoWAAAFAREVAHMAdABhAHIAdAAuAGIAYQB0AAAAFAoBAJZr9yWpld0BEgoBACEY9yWpld0BEwoBAJZr9yWpld0BFQYBACCA/4EAAA==",""),
        ("rar","UmFyIRoHAM+QcwAADQAAAAAAAAD4IHQAgDAAIQAAACEAAAACs4QUBwAAAAAUMBAAIAAAAHNlcnZlci9zdGFydC5iYXRAZWNobyBvZmYNCmphdmEgLWphciBzZXJ2ZXIuamFyDQrEPXsAQAcA","server")
    ]{
        let dest=std::env::temp_dir().join(format!("测试包-{}",uid()));let stage=Stage::new(&dest).unwrap();let src=stage.0.join(format!("测试文件.{ext}"));
        fs::write(&src,STANDARD.decode(bytes).unwrap()).unwrap();let info=inspect(&src).unwrap();assert_eq!(info["options"][0]["root"],root);
        let out=stage.0.join("已解压");import(&src,root,&out).unwrap();assert!(fs::read_to_string(out.join("start.bat")).unwrap().contains("server.jar"));
    }
}
