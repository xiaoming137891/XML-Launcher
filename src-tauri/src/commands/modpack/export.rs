use super::manifest::version_id;
use super::new_output;
use crate::commands::{launch, profile, version};
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::LocalVersion;
use serde_json::json;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

#[derive(serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExportOptions {
    format: ExportFormat,
    name: String,
    revision: String,
    mods: bool,
    pub(super) disabled: bool,
    resources: bool,
    shaders: bool,
    pub(super) worlds: bool,
    pub(super) screenshots: bool,
    pub(super) schematics: bool,
    game_options: bool,
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum ExportFormat {
    #[default]
    Modrinth,
    Prism,
    Client,
}

impl ExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Modrinth => "mrpack",
            Self::Prism | Self::Client => "zip",
        }
    }

    fn write_manifest(
        self,
        zip: &mut ZipWriter<File>,
        name: &str,
        revision: &str,
        version: &LocalVersion,
    ) -> AppResult<&'static str> {
        let mc = &version.game_version;
        let loader = match version.loader.as_str() {
            "" | "vanilla" => None,
            "fabric" => Some(("fabric-loader", "net.fabricmc.fabric-loader")),
            "quilt" => Some(("quilt-loader", "org.quiltmc.quilt-loader")),
            "forge" => Some(("forge", "net.minecraftforge")),
            "neoforge" => Some(("neoforge", "net.neoforged.neoforge")),
            _ => return Err(AppError::param("暂不支持导出当前加载器")),
        };
        let loader_version = &version.loader_version;
        if !version_id(mc) || loader.is_some() && !version_id(loader_version) {
            return Err(AppError::param("未取得游戏或加载器版本，请检查实例后重试"));
        }
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let (index, manifest, data_prefix) = match self {
            Self::Modrinth => {
                let mut deps = json!({"minecraft":mc});
                if let Some((key, _)) = loader {
                    deps[key] = json!(loader_version);
                }
                (
                    "modrinth.index.json",
                    json!({"formatVersion":1,"game":"minecraft","name":name,
                        "versionId":revision,"files":[],"dependencies":deps}),
                    "overrides",
                )
            }
            Self::Prism => {
                zip.start_file("instance.cfg", opts)?;
                write!(zip, "[General]\nInstanceType=OneSix\nname={name}\n")?;
                let mut components = vec![json!({"uid":"net.minecraft","version":mc,"important":true})];
                if let Some((_, uid)) = loader {
                    components.push(json!({"uid":uid,"version":loader_version}));
                }
                zip.add_directory(".minecraft/", opts)?;
                (
                    "mmc-pack.json",
                    json!({"formatVersion":1,"components":components, "name":name, "versionId":revision}),
                    ".minecraft",
                )
            }
            Self::Client => {
                let mut profile = json!({"id":"xml-client","clientVersion":mc,
                    "name":name,"versionId":revision});
                if loader.is_some() {
                    profile["loader"] = json!(version.loader);
                    profile["loaderVersion"] = json!(loader_version);
                }
                (
                    "versions/xml-client/xml-client.json",
                    profile,
                    "versions/xml-client",
                )
            }
        };
        zip.start_file(index, opts)?;
        zip.write_all(manifest.to_string().as_bytes())?;
        Ok(data_prefix)
    }
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::default(),
            name: String::new(),
            revision: "1.0.0".into(),
            mods: true,
            disabled: false,
            resources: true,
            shaders: true,
            worlds: false,
            screenshots: false,
            schematics: false,
            game_options: false,
        }
    }
}

pub(super) fn allowed(name: &str, config: bool, choices: &ExportOptions) -> bool {
    let n = name.to_ascii_lowercase();
    let Some((folder, file)) = n.split_once('/') else {
        return false;
    };
    if file.split('/').any(|s| s.starts_with('.') || s.is_empty()) {
        return false;
    }
    match folder {
        "mods" => {
            (choices.mods && file.ends_with(".jar"))
                || (choices.disabled && file.ends_with(".jar.disabled"))
        }
        "resourcepacks" => choices.resources && file.ends_with(".zip"),
        "shaderpacks" => choices.shaders && file.ends_with(".zip"),
        "saves" => {
            choices.worlds
                && file.contains('/')
                && !file.ends_with("session.lock")
                && !file.ends_with(".mrpack")
                && ![
                    ".exe", ".bat", ".cmd", ".msi", ".ps1", ".dll", ".lnk", ".vbs", ".jar", ".tmp",
                ]
                .iter()
                .any(|ext| file.ends_with(ext))
        }
        "screenshots" => choices.screenshots && (file.ends_with(".png") || file.ends_with(".jpg")),
        "schematics" => {
            choices.schematics
                && [".litematic", ".litematica", ".schematica", ".schematic", ".schem", ".nbt"]
                    .iter()
                    .any(|ext| file.ends_with(ext))
        }
        "config" if config => {
            ![
                "password",
                "account",
                "credential",
                "token",
                "secret",
                "auth",
                "session",
                "apikey",
                "api_key",
                "private",
                "server",
                "chat",
                "cookie",
                "login",
                "webhook",
            ]
            .iter()
            .any(|s| file.contains(s))
                && [
                    ".json",
                    ".toml",
                    ".cfg",
                    ".ini",
                    ".properties",
                    ".yaml",
                    ".yml",
                    ".json5",
                ]
                .iter()
                .any(|s| file.ends_with(s))
        }
        _ => false,
    }
}
fn export(
    version_name: String,
    directory: Option<String>,
    path: Option<String>,
    config: bool,
    options: ExportOptions,
) -> AppResult<String> {
    let v = version::local_versions()?
        .into_iter()
        .find(|v| v.name == version_name && !v.installing)
        .ok_or_else(|| AppError::param("请选择已经安装完成的版本"))?;
    let name = if options.name.trim().is_empty() {
        v.name.clone()
    } else {
        let clean = version::clean_version_name(&options.name);
        if clean.is_empty() || clean != options.name.trim() {
            return Err(AppError::param("请给整合包填写有效的文件名（最多 80 字）"));
        }
        clean
    };
    let revision = options.revision.trim();
    if revision.is_empty() || revision.len() > 128 || revision.chars().any(char::is_control) {
        return Err(AppError::param("请输入整合包版本号，例如 1.0.0"));
    }
    let extension = options.format.extension();
    let path = if let Some(path) = path {
        Path::new(&path).to_path_buf()
    } else {
        Path::new(directory.as_deref().unwrap_or_default()).join(format!("{name}.{extension}"))
    };
    let valid_path = path.is_absolute() && path.parent().is_some_and(Path::is_dir);
    let valid_extension = path.extension().and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(extension));
    let valid_name = path.file_stem().and_then(|stem| stem.to_str()).is_some_and(|stem| {
        !stem.is_empty() && version::clean_version_name(stem) == stem
    });
    if !valid_path || !valid_extension || !valid_name {
        return Err(AppError::param(format!("请选择有效的 .{extension} 文件路径")));
    }
    let root = profile::instance_game_dir(&v.name);
    if options.worlds {
        let running = launch::running_version();
        let uses_same_directory = !running.is_empty() && (
            running.eq_ignore_ascii_case(&version_name)
                || profile::instance_game_dir(&running) == root
        );
        if launch::is_launching() || uses_same_directory {
            return Err(AppError::param("请先退出正在使用此游戏目录的实例，再导出存档"));
        }
    }
    write_archive(&path, &root, &v, &name, revision, config, &options)?;
    Ok(path.to_string_lossy().into_owned())
}

fn write_archive(
    path: &Path,
    root: &Path,
    version: &LocalVersion,
    name: &str,
    revision: &str,
    config: bool,
    options: &ExportOptions,
) -> AppResult<()> {
    if path.symlink_metadata().is_ok() {
        return Err(AppError::param("目标已有同名文件，请换个文件名"));
    }
    // The file can be saved inside a packed folder like resourcepacks. Staging
    // with a hidden filename keeps it out of the archive regardless of path aliases.
    let staged = path.with_file_name(format!(".xml-export-{}.part", uuid::Uuid::new_v4()));
    let output = new_output(&staged)?;
    let result = (|| -> AppResult<()> {
        let mut zip = ZipWriter::new(output);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        let prefix = options.format.write_manifest(&mut zip, name, revision, version)?;
        if options.game_options {
            for filename in ["options.txt", "optionsof.txt", "optionsshaders.txt"] {
                let file = root.join(filename);
                if file.symlink_metadata().is_ok_and(|meta| meta.is_file() && !is_link(&meta)) {
                    zip.start_file(format!("{prefix}/{filename}"), opts)?;
                    std::io::copy(&mut File::open(file)?, &mut zip)?;
                }
            }
        }
        for (folder, enabled) in [
            ("mods", options.mods || options.disabled),
            ("resourcepacks", options.resources),
            ("shaderpacks", options.shaders),
            ("config", config),
            ("saves", options.worlds),
            ("screenshots", options.screenshots),
            ("schematics", options.schematics),
        ] {
            if !enabled {
                continue;
            }
            let sub = root.join(folder);
            if !sub.symlink_metadata().is_ok_and(|meta| meta.is_dir() && !is_link(&meta)) {
                continue;
            }
            for entry in WalkDir::new(sub)
                .follow_links(false)
                .follow_root_links(false)
                .into_iter()
                .filter_entry(|entry| {
                    // On Windows, directory junctions also need to be excluded.
                    !entry.file_type().is_dir()
                        || !entry.metadata().is_ok_and(|metadata| is_link(&metadata))
                })
            {
                let entry = entry.map_err(|e| AppError::inner(e.to_string()))?;
                if !entry.file_type().is_file() {
                    continue;
                }
                let rel = entry
                    .path()
                    .strip_prefix(&root)
                    .map_err(|_| AppError::param("文件不在版本目录内"))?
                    .to_string_lossy()
                    .replace('\\', "/");
                if !allowed(&rel, config, options) {
                    continue;
                }
                let meta = entry.metadata().map_err(|e| AppError::inner(e.to_string()))?;
                if is_link(&meta) {
                    continue;
                }
                let size = meta.len();
                let stored = opts.compression_method(CompressionMethod::Stored).large_file(size >= u32::MAX.into());
                zip.start_file(format!("{prefix}/{rel}"), stored)?;
                std::io::copy(&mut File::open(entry.path())?, &mut zip)?;
            }
        }
        zip.finish()?.sync_all()?;
        commit_archive(&staged, path)
    })();
    let _ = fs::remove_file(&staged);
    result
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

fn commit_archive(staged: &Path, path: &Path) -> AppResult<()> {
    // On file systems with hard links we can commit without copying the ZIP.
    // File::create_new also protects against a concurrent save during fallback.
    if fs::hard_link(staged, path).is_ok() {
        return Ok(());
    }
    let mut input = File::open(staged)?;
    let mut output = new_output(path)?;
    if let Err(error) = std::io::copy(&mut input, &mut output).and_then(|_| output.sync_all()) {
        drop(output);
        let _ = fs::remove_file(path);
        return Err(error.into());
    }
    Ok(())
}

#[tauri::command]
pub async fn export_modpack(
    version: String,
    directory: Option<String>,
    path: Option<String>,
    include_config: bool,
    options: Option<ExportOptions>,
) -> ApiResp<String> {
    to_resp(
        tokio::task::spawn_blocking(move || {
            export(
                version,
                directory,
                path,
                include_config,
                options.unwrap_or_default(),
            )
        })
        .await
        .unwrap_or_else(|e| Err(AppError::inner(e.to_string()))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_formats_are_importable() {
        let directory = std::env::temp_dir().join(format!("xml-export-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let work = super::super::Scratch(directory);
        let instance = work.0.join("shared-game");
        let version_directory = instance.join("versions").join("Source");
        for (file, content) in [
            ("mods/sample.jar", "mod"),
            ("resourcepacks/example.zip", "resources"),
            ("saves/example/level.dat", "world"),
            ("screenshots/view.png", "image"),
            ("schematics/build.litematic", "structure"),
            ("options.txt", "options"),
            ("logs/latest.log", "private"),
            ("libraries/global.jar", "runtime library"),
            ("assets/objects/sound.dat", "runtime asset"),
            ("versions/Source/mods/isolated.jar", "other runtime"),
            ("versions/Source/Source.json", "version metadata"),
        ] {
            let file = instance.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content).unwrap();
        }
        let version = LocalVersion {
            profile: profile::Profile { shared_game_dir: true, ..Default::default() },
            game_dir: instance.to_string_lossy().into_owned(),
            version_dir: version_directory.to_string_lossy().into_owned(),
            root_dir: instance.to_string_lossy().into_owned(),
            name: "Source".into(),
            id: "source".into(),
            game_version: "1.21.1".into(),
            main_class: String::new(),
            loader: "fabric".into(),
            loader_version: "0.16.10".into(),
            jar: String::new(),
            inherits_from: String::new(),
            kind: "release".into(),
            icon: String::new(),
            mods: 1,
            size: 0,
            has_jar: true,
            installing: false,
        };
        for (index, format) in [ExportFormat::Modrinth, ExportFormat::Prism, ExportFormat::Client]
            .into_iter().enumerate()
        {
            let output = instance.join("resourcepacks").join(format!("chosen.{0}", format.extension()));
            let options = ExportOptions {
                format,
                worlds: true,
                screenshots: true,
                schematics: true,
                game_options: true,
                ..Default::default()
            };
            let content = version.profile.game_dir(&instance, &version_directory);
            write_archive(&output, content, &version, "整合包名称", "1.0.0", false, &options).unwrap();
            assert!(write_archive(&output, &instance, &version, "同名文件", "1.0.0", false, &options).is_err());
            let unpacked = work.0.join(format!("unpacked-{index}"));
            let loaded = super::super::unpack(&output, &unpacked, false).unwrap();
            assert_eq!(loaded.title, "整合包名称");
            assert_eq!(loaded.mc, "1.21.1");
            assert_eq!(loaded.loader, "fabric");
            assert_eq!(loaded.version, "0.16.10");
            let data = &loaded.folders[0];
            assert!(data.join("mods/sample.jar").is_file());
            assert!(data.join("resourcepacks/example.zip").is_file());
            assert!(data.join("saves/example/level.dat").is_file());
            assert!(data.join("screenshots/view.png").is_file());
            assert!(data.join("schematics/build.litematic").is_file());
            assert!(data.join("options.txt").is_file());
            assert!(!data.join("logs/latest.log").exists());
            assert!(!data.join("libraries").exists());
            assert!(!data.join("assets").exists());
            assert!(!data.join("versions").exists());
            assert!(!data.join("mods/isolated.jar").exists());
            assert!(!data.join("resourcepacks").join(output.file_name().unwrap()).exists());
            fs::remove_file(output).unwrap();
        }
    }

    #[test]
    fn export_is_allowlisted() {
        let allowed = |path, config| super::allowed(path, config, &ExportOptions::default());
        for f in ["mods/a.jar", "shaderpacks/s.zip", "resourcepacks/r.zip"] {
            assert!(allowed(f, false));
        }
        for f in [
            "mods/a.jar.disabled",
            "config/uuid-token.json",
            "config/account.ini",
            "logs/latest.log",
            "saves/world/level.dat",
            "mods/.private/b.jar",
            "accounts.json",
            "screenshots/demo.png",
        ] {
            assert!(!allowed(f, true));
        }
        assert!(!allowed("config/render.toml", false));
        assert!(allowed("config/render.toml", true));
        let choices = ExportOptions {
            mods: false,
            disabled: true,
            worlds: true,
            screenshots: true,
            ..Default::default()
        };
        assert!(super::allowed("mods/a.jar.disabled", false, &choices));
        assert!(!super::allowed("mods/a.jar", false, &choices));
        assert!(super::allowed("saves/我的世界/level.dat", false, &choices));
        assert!(!super::allowed(
            "saves/我的世界/session.lock",
            false,
            &choices
        ));
        assert!(!super::allowed("saves/w/launch.cmd", false, &choices));
        assert!(super::allowed("screenshots/shot.png", false, &choices));
    }
}
