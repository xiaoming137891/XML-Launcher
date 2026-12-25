use super::{new_output, valid_id};
use crate::commands::version;
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::util;
use serde_json::json;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use walkdir::WalkDir;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

#[derive(serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExportOptions {
    name: String,
    revision: String,
    mods: bool,
    pub(super) disabled: bool,
    resources: bool,
    shaders: bool,
    pub(super) worlds: bool,
    screenshots: bool,
    schematics: bool,
    game_options: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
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
                && [".litematica", ".schematic", ".schem", ".nbt"]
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
    directory: String,
    config: bool,
    options: ExportOptions,
) -> AppResult<String> {
    let v = version::local_versions()?
        .into_iter()
        .find(|v| v.name == version_name && !v.installing)
        .ok_or_else(|| AppError::param("请选择已经安装完成的版本"))?;
    let dest = Path::new(&directory);
    if !dest.is_absolute() || !dest.is_dir() {
        return Err(AppError::param("请选择有效的目标目录"));
    }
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
    if options.worlds
        && (super::super::launch::running_version().eq_ignore_ascii_case(&version_name)
            || super::super::launch::is_launching())
    {
        return Err(AppError::param("请先退出游戏再导出存档"));
    }
    let path = dest.join(format!("{}.mrpack", name));
    let mut deps = json!({"minecraft":v.game_version});
    if !v.loader.is_empty() && v.loader != "vanilla" {
        let key = match v.loader.as_str() {
            "fabric" => "fabric-loader",
            "quilt" => "quilt-loader",
            "forge" => "forge",
            "neoforge" => "neoforge",
            _ => return Err(AppError::param("当前加载器无法导出为 Modrinth 整合包")),
        };
        if !valid_id(&v.loader_version.replace(['.', '+'], "-")) {
            return Err(AppError::param("未取得加载器版本，请检查版本配置后重试"));
        }
        deps[key] = json!(v.loader_version);
    }
    let manifest = json!({"formatVersion":1,"game":"minecraft","name":name,
        "versionId":revision,"files":[],"dependencies":deps});
    let root = util::version_dir(&v.name);
    let output = new_output(&path)?;
    let result = (|| -> AppResult<()> {
        let mut zip = ZipWriter::new(output);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("modrinth.index.json", opts)?;
        zip.write_all(manifest.to_string().as_bytes())?;
        if options.game_options {
            for filename in ["options.txt", "optionsof.txt", "optionsshaders.txt"] {
                let file = root.join(filename);
                if file.is_file() && !file.is_symlink() {
                    zip.start_file(format!("overrides/{filename}"), opts)?;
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
            if !sub.is_dir() || sub.is_symlink() {
                continue;
            }
            for entry in WalkDir::new(sub)
                .follow_links(false)
                .follow_root_links(false)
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
                if entry.path() == path || !allowed(&rel, config, &options) {
                    continue;
                }
                zip.start_file(
                    format!("overrides/{rel}"),
                    opts.compression_method(CompressionMethod::Stored),
                )?;
                std::io::copy(&mut File::open(entry.path())?, &mut zip)?;
            }
        }
        zip.finish()?.sync_all()?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&path);
        return Err(e);
    }
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn export_modpack(
    version: String,
    directory: String,
    include_config: bool,
    options: Option<ExportOptions>,
) -> ApiResp<String> {
    to_resp(
        tokio::task::spawn_blocking(move || {
            export(
                version,
                directory,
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
