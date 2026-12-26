//! Identify the archive before extracting files. A launcher bundle contributes
//! only its inner modpack. An installed game contributes data, never its runtime.
use super::export::{allowed, ExportOptions};
use super::manifest::{normal_path, version_id, Manifest, INDICES};
use crate::error::{AppError, AppResult};
use crate::util;
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;
use zip::ZipArchive;

const MAX_METADATA: u64 = 16 * 1024 * 1024;

struct Entry {
    index: usize,
    name: String,
    size: u64,
}

impl Entry {
    fn copy(&self, zip: &mut ZipArchive<File>, dest: &Path) -> AppResult<()> {
        if let Some(parent) = dest.parent() {
            util::ensure_dir(parent)?;
        }
        let mut out = File::create_new(dest)?;
        let mut entry = zip.by_index(self.index)?.take(self.size + 1);
        if std::io::copy(&mut entry, &mut out)? != self.size {
            return Err(AppError::param("整合包文件大小与目录记录不一致"));
        }
        Ok(())
    }

    // A client can be located under an extra archive directory, or directly at root.
    fn client(&self) -> Option<(&str, &str)> {
        let (dir, file) = self.name.rsplit_once('/')?;
        let (versions, id) = dir.rsplit_once('/')?;
        let prefix = versions.strip_suffix("versions")?;
        if (!prefix.is_empty() && !prefix.ends_with('/')) || file.strip_suffix(".json")? != id {
            return None;
        }
        Some((prefix, id))
    }

    fn json(&self, zip: &mut ZipArchive<File>) -> AppResult<Value> {
        if self.size > MAX_METADATA {
            return Err(AppError::param("版本信息超过 16 MiB，请检查整合包"));
        }
        let mut text = String::new();
        zip.by_index(self.index)?
            .take(self.size + 1)
            .read_to_string(&mut text)?;
        if text.len() as u64 != self.size {
            return Err(AppError::param("版本信息文件大小与目录记录不一致"));
        }
        serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|_| AppError::param("客户端版本 JSON 无法读取，请检查压缩包"))
    }
}

pub(super) fn unpack(path: &Path, root: &Path, metadata_only: bool) -> AppResult<Manifest> {
    let fallback = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("整合包");
    read_pack(
        path,
        root,
        metadata_only,
        fallback,
        200_000,
        16 << 30,
        false,
    )
}

fn read_pack(
    path: &Path,
    root: &Path,
    metadata_only: bool,
    fallback: &str,
    files_left: usize,
    mut bytes_left: u64,
    embedded: bool,
) -> AppResult<Manifest> {
    let mut zip = ZipArchive::new(File::open(path)?)?;
    let files_left = files_left
        .checked_sub(zip.len())
        .ok_or_else(|| AppError::param("整合包内文件数超过限制"))?;
    let mut entries = Vec::new();
    let mut has_manifest = false;
    let mut wrapper = None;
    // Read directory metadata only, including for entries that won't be extracted.
    for i in 0..zip.len() {
        let item = zip.by_index_raw(i)?;
        if item.is_symlink() || item.enclosed_name().is_none() {
            return Err(AppError::param("整合包包含不支持的文件路径或链接"));
        }
        if item.is_dir() {
            continue;
        }
        let name = normal_path(Path::new(""), item.name())?
            .to_string_lossy()
            .replace('\\', "/");
        bytes_left = bytes_left
            .checked_sub(item.size())
            .ok_or_else(|| AppError::param("整合包展开后超过 16 GiB，请检查文件"))?;
        if name.starts_with("__MACOSX/") {
            continue;
        }
        if name.matches('/').count() <= 1 {
            let base = name.rsplit('/').next().unwrap();
            has_manifest |= INDICES.contains(&base);
            if matches!(
                base.to_ascii_lowercase().as_str(),
                "modpack.zip" | "modpack.mrpack"
            ) {
                if wrapper.replace(entries.len()).is_some() {
                    return Err(AppError::param("压缩包中有多个整合包，请分别导入内层文件"));
                }
            }
        }
        entries.push(Entry {
            index: i,
            name,
            size: item.size(),
        });
    }
    if !has_manifest {
        if let Some(index) = wrapper {
            if embedded {
                return Err(AppError::param(
                    "整合包嵌套超过一层，请单独导入最内层的整合包",
                ));
            }
            let file = root.join("wrapped-pack");
            entries[index].copy(&mut zip, &file)?;
            return read_pack(
                &file,
                &root.join("inner"),
                metadata_only,
                fallback,
                files_left,
                bytes_left,
                true,
            );
        }
        return client_pack(&entries, &mut zip, root, metadata_only);
    }
    for entry in &entries {
        let file = entry.name.rsplit('/').next().unwrap();
        let metadata = (INDICES.contains(&file) || matches!(file, "instance.cfg" | "pack.json"))
            && entry.name.matches('/').count() <= 2;
        if metadata && entry.size > MAX_METADATA {
            return Err(AppError::param("整合包清单超过 16 MiB，请检查文件"));
        }
        if !metadata_only || metadata {
            entry.copy(&mut zip, &normal_path(root, &entry.name)?)?;
        }
    }
    Manifest::read(root, fallback)
}

fn client_pack(
    entries: &[Entry],
    zip: &mut ZipArchive<File>,
    root: &Path,
    metadata_only: bool,
) -> AppResult<Manifest> {
    let mut versions = entries
        .iter()
        .filter_map(|entry| Some((entry, entry.client()?)));
    let Some((file, (mut prefix, mut id))) = versions.next() else {
        return Err(AppError::param(
            "没有整合包清单或 versions/版本名/版本名.json，请选择客户端整合包",
        ));
    };
    let mut profile = file.json(zip)?;
    // An ordinary two-version client may include the single vanilla parent.
    // Independent instances must be split rather than choosing one silently.
    if let Some((other, (other_prefix, other_id))) = versions.next() {
        let ambiguous = || {
            AppError::param(
                "压缩包内有多个独立版本，请拆分后导入，每个包仅保留一个版本及其原版依赖",
            )
        };
        if versions.next().is_some() || prefix != other_prefix || id == other_id {
            return Err(ambiguous());
        }
        let alt = other.json(zip)?;
        match (
            profile["inheritsFrom"] == other_id,
            alt["inheritsFrom"] == id,
        ) {
            (true, false) => {}
            (false, true) => {
                profile = alt;
                id = other_id;
                prefix = other_prefix;
            }
            _ => return Err(ambiguous()),
        }
    }
    let mut pack = client_version(&profile, id)?;
    if metadata_only {
        return Ok(pack);
    }
    // Reuse export's data allowlist. Ignore launcher data, accounts, logs, Java,
    // runtime jars, command files, and any unrecognized root-level files.
    let instance = format!("{prefix}versions/{id}/");
    let mut choices = ExportOptions::default();
    choices.disabled = true;
    choices.worlds = true;
    choices.screenshots = true;
    choices.schematics = true;
    let permitted = |path: &str| {
        if matches!(path, "options.txt" | "optionsof.txt" | "optionsshaders.txt") {
            return true;
        }
        if !allowed(path, true, &choices) {
            return false;
        }
        let lower = path.to_ascii_lowercase();
        if !lower.starts_with("saves/") {
            return true;
        }
        // Preserve ordinary world data without accepting bundled OS commands.
        let extension = lower.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
        matches!(
            extension,
            "dat"
                | "dat_old"
                | "mca"
                | "mcr"
                | "mcc"
                | "nbt"
                | "png"
                | "json"
                | "json5"
                | "toml"
                | "snbt"
                | "zip"
                | "mcmeta"
                | "mcfunction"
        )
    };
    let isolated: HashSet<_> = entries
        .iter()
        .filter_map(|entry| entry.name.strip_prefix(&instance))
        .filter(|name| permitted(name))
        .filter_map(|name| name.split_once('/').map(|(folder, _)| folder))
        .collect();
    let data = root.join("client-data");
    for entry in entries {
        let relative = if let Some(name) = entry.name.strip_prefix(&instance) {
            name
        } else if let Some(name) = entry.name.strip_prefix(prefix) {
            // Never mix same-name worlds or mods from isolated and shared directories.
            if isolated.contains(name.split('/').next().unwrap()) {
                continue;
            }
            name
        } else {
            continue;
        };
        if permitted(relative) {
            entry.copy(zip, &normal_path(&data, relative)?)?;
        }
    }
    pack.folders.push(data);
    Ok(pack)
}

// Only read version numbers. Never merge archived launch arguments, runtime URLs,
// library lists or entry points into the rebuilt profile.
fn client_version(v: &Value, id: &str) -> AppResult<Manifest> {
    static MC: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(?:[0-9]+\.[0-9]+(?:\.[0-9]+)?(?:-(?:pre|rc|snapshot)-?[0-9]+)?|[0-9]{2}w[0-9]{2}[a-z]|[abc][0-9][0-9a-z._-]*|(?:rd|in|inf)-[0-9]+)$"
    ).unwrap()
    });
    static SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)^([0-9]+(?:\.[0-9]+){1,2})[-_ ]+(neoforge|forge|fabric|quilt)(?:-loader)?[-_ ]+([0-9][0-9.a-z+-]*)$"
    ).unwrap()
    });
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(fabric|quilt)-loader-([0-9][0-9.a-z+-]*)-([0-9]+(?:\.[0-9]+){1,2})$")
            .unwrap()
    });

    if !v.is_object()
        || (!v["id"].is_string()
            && !v["clientVersion"].is_string()
            && !v["inheritsFrom"].is_string())
    {
        return Err(AppError::param(
            "版本信息中找不到游戏版本标识，请检查客户端压缩包",
        ));
    }
    let field = |key: &str| v[key].as_str().unwrap_or("").trim();
    let args: Vec<_> = v["arguments"]["game"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let arg = |key: &str| {
        args.windows(2)
            .find(|pair| pair[0] == key)
            .map(|p| p[1])
            .unwrap_or("")
    };
    let mut mc = String::new();
    let mut loader = String::new();
    let mut version = String::new();
    let incompatible =
        || AppError::param("客户端版本或加载器信息冲突，请改用原始整合包或只打包一个可用版本");
    let set_mc = |mc: &mut String, s: &str| -> AppResult<()> {
        if !version_id(s) || !MC.is_match(s) {
            return Err(AppError::param(
                "无法识别此客户端的 Minecraft 版本，请改用原始整合包",
            ));
        }
        if !mc.is_empty() && mc.as_str() != s {
            return Err(incompatible());
        }
        *mc = s.to_owned();
        Ok(())
    };
    let set_loader =
        |loader: &mut String, version: &mut String, key: &str, number: &str| -> AppResult<()> {
            if !matches!(key, "forge" | "neoforge" | "fabric" | "quilt") {
                return Err(AppError::param(
                    "暂不支持此客户端的加载器，请选择原版、Forge、NeoForge、Fabric 或 Quilt",
                ));
            }
            if !loader.is_empty() && loader.as_str() != key {
                return Err(incompatible());
            }
            *loader = key.to_owned();
            if !number.is_empty() {
                if !version_id(number) || !number.as_bytes()[0].is_ascii_digit() {
                    return Err(AppError::param("客户端加载器版本号无效，请检查版本文件"));
                }
                if !version.is_empty() && version.as_str() != number {
                    return Err(incompatible());
                }
                *version = number.to_owned();
            }
            Ok(())
        };
    for value in [
        field("clientVersion"),
        field("inheritsFrom"),
        arg("--fml.mcVersion"),
    ] {
        if !value.is_empty() {
            set_mc(&mut mc, value)?;
        }
    }
    let declared = field("loader").to_ascii_lowercase();
    if !declared.is_empty() && declared != "vanilla" {
        let number = [field("loaderVersion"), field("loader_version")]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("");
        set_loader(&mut loader, &mut version, &declared, number)?;
    }
    let main = field("mainClass").to_ascii_lowercase();
    if main.contains("optifine") || main.contains("liteloader") {
        return Err(AppError::param(
            "此客户端需要 OptiFine 或 LiteLoader，暂不支持自动重建",
        ));
    }
    for lib in v["libraries"].as_array().into_iter().flatten() {
        let mut parts = lib["name"].as_str().unwrap_or("").split(':');
        let (Some(group), Some(artifact), Some(number)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        match (group, artifact) {
            ("net.fabricmc", "fabric-loader") => {
                set_loader(&mut loader, &mut version, "fabric", number)?
            }
            ("org.quiltmc", "quilt-loader") => {
                set_loader(&mut loader, &mut version, "quilt", number)?
            }
            ("net.fabricmc", "intermediary") if MC.is_match(number) => set_mc(&mut mc, number)?,
            ("net.neoforged", "neoforge") => {
                set_loader(&mut loader, &mut version, "neoforge", number)?
            }
            ("net.minecraftforge" | "net.neoforged", "forge" | "fmlloader") => {
                let (base, ver) = number
                    .split_once('-')
                    .filter(|(s, _)| MC.is_match(s))
                    .map_or(("", number), |(s, v)| (s, v));
                if !base.is_empty() {
                    set_mc(&mut mc, base)?;
                }
                set_loader(
                    &mut loader,
                    &mut version,
                    if group == "net.neoforged" {
                        "neoforge"
                    } else {
                        "forge"
                    },
                    ver,
                )?;
            }
            ("optifine" | "net.optifine", _) | (_, "liteloader") => {
                return Err(AppError::param(
                    "此客户端需要 OptiFine 或 LiteLoader，暂不支持自动重建",
                ));
            }
            _ => {}
        }
    }
    if !arg("--fml.neoForgeVersion").is_empty() {
        set_loader(
            &mut loader,
            &mut version,
            "neoforge",
            arg("--fml.neoForgeVersion"),
        )?;
    } else if !arg("--fml.forgeVersion").is_empty() && loader.is_empty() {
        set_loader(
            &mut loader,
            &mut version,
            "forge",
            arg("--fml.forgeVersion"),
        )?;
    }
    if mc.is_empty() || version.is_empty() {
        for label in [field("id"), id] {
            if let Some(parts) = SUFFIX.captures(label) {
                set_mc(&mut mc, &parts[1])?;
                set_loader(
                    &mut loader,
                    &mut version,
                    &parts[2].to_ascii_lowercase(),
                    &parts[3],
                )?;
                break;
            }
            if let Some(parts) = PREFIX.captures(label) {
                set_mc(&mut mc, &parts[3])?;
                set_loader(&mut loader, &mut version, &parts[1], &parts[2])?;
                break;
            }
        }
    }
    if mc.is_empty() {
        let value = [field("jar"), field("id"), id]
            .into_iter()
            .find(|s| MC.is_match(s))
            .unwrap_or("");
        set_mc(&mut mc, value)?;
    }
    if loader.is_empty() {
        if !matches!(
            main.as_str(),
            "" | "net.minecraft.client.main.main" | "net.minecraft.client.minecraft"
        ) || !field("loaderVersion").is_empty()
            || !field("loader_version").is_empty()
        {
            return Err(AppError::param(
                "无法确认客户端的加载器，请提供带完整加载器信息的客户端或整合包",
            ));
        }
        loader = "vanilla".into();
    } else if version.is_empty() || declared == "vanilla" {
        return Err(AppError::param(
            "客户端缺少明确的加载器版本，请改用原始整合包",
        ));
    }
    Ok(Manifest {
        title: [field("name"), id].into_iter().find(|s| !s.is_empty()).unwrap_or(id).to_owned(),
        mc,
        loader,
        version,
        folders: Vec::new(),
        mr: Vec::new(),
        cf: Vec::new(),
    })
}
