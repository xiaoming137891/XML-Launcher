//! Keep the user's OptiFine installer intact. Only OptiFabric comes from CurseForge.
use super::{copy_new, download, mod_file, runtime_folder, version, writable_folder, Pending};
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::ProjectVersion;
use crate::util;
use std::fs::{self, File};
use std::path::Path;
use tauri::{AppHandle, Emitter};

fn validate_bridge(pv: &ProjectVersion, game: &str) -> AppResult<()> {
    let name = pv.filename.to_lowercase();
    if !pv.game_versions.iter().any(|v| v == game)
        || !pv.loaders.iter().any(|l| l == "fabric")
        || !mod_file(&name)
        || !name.starts_with("optifabric-")
        || !name.ends_with(".jar")
        || util::sanitize(&pv.filename) != pv.filename
        || !pv.download_url.starts_with("https://")
        || pv.sha1.len() != 40
        || !pv.sha1.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(AppError::param(
            "该 OptiFabric 文件与当前版本不匹配，或缺少下载校验信息",
        ));
    }
    Ok(())
}

fn fine_name(name: &str, game: &str) -> bool {
    let normal = name.strip_prefix("preview_").unwrap_or(name);
    mod_file(name)
        && normal.starts_with(&format!("OptiFine_{game}_"))
        && normal.ends_with(".jar")
        && util::sanitize(name) == name
}

// Both files have been checked in a temporary directory. Never overwrite an
// existing mod. Roll back only the new files created by this operation.
fn publish(stage: &Path, mods: &Path, names: &[String]) -> AppResult<()> {
    if mods.is_symlink() {
        return Err(AppError::param("Mod 目录是链接，请先核对游戏目录"));
    }
    util::ensure_dir(mods)?;
    for entry in fs::read_dir(mods)? {
        let name = entry?.file_name().to_string_lossy().to_string();
        let key = name.to_lowercase();
        if !key.ends_with(".jar") {
            continue;
        }
        let same_kind = names.iter().any(|f| {
            if f.to_lowercase().starts_with("optifabric-") {
                key.starts_with("optifabric-")
            } else {
                key.starts_with("optifine_") || key.starts_with("preview_optifine_")
            }
        });
        if same_kind {
            return Err(AppError::param(format!(
                "已存在 {name}，请先在 Mod 管理中禁用或移除旧文件"
            )));
        }
    }
    for (i, name) in names.iter().enumerate() {
        if let Err(e) = copy_new(&stage.join(name), &mods.join(name)) {
            for added in &names[..i] {
                let _ = fs::remove_file(mods.join(added));
            }
            return Err(e);
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn install_optifabric(
    app: AppHandle,
    version: String,
    file_id: String,
    optifine: Option<String>,
) -> ApiResp<Vec<String>> {
    let result = async {
        let _lock = version::INSTALL_LOCK.lock().await;
        let mods = writable_folder(&version, "mods")?;
        let current = version::local_versions()?
            .into_iter()
            .find(|v| v.name == version && v.loader == "fabric")
            .ok_or_else(|| AppError::param("请先安装 Fabric 加载器"))?;
        let game = &current.game_version;
        let _marker = version::InstallMarker::create(&version)?;
        let stage = Pending::new(&util::game_dir())?;
        let mut names = vec![];
        if let Some(local) = optifine.filter(|s| !s.is_empty()) {
            let source = Path::new(&local);
            let name = source.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if !fine_name(name, game) || !source.is_absolute() || !source.is_file() {
                return Err(AppError::param(format!(
                    "请选择官网原名的 OptiFine_{game}_*.jar"
                )));
            }
            let dest = stage.0.join(name);
            copy_new(source, &dest)?;
            let mut jar = zip::ZipArchive::new(File::open(dest)?)
                .map_err(|_| AppError::param("OptiFine 文件损坏，请重新下载"))?;
            if jar.by_name("optifine/Installer.class").is_err() {
                return Err(AppError::param("请选择未解压的 OptiFine 官方安装器 JAR"));
            }
            names.push(name.to_owned());
        }
        let raw = download::cf_file_raw("322385", &file_id).await?;
        let bridge = download::cf_file_to_version(&raw);
        validate_bridge(&bridge, game)?;
        let _ = app.emit(
            "download-state",
            serde_json::json!({
                "stage":"mod", "msg":format!("下载 {}", bridge.filename)
            }),
        );
        download::download_project_file(Some(&app), &bridge, &stage.0, false).await?;
        if !util::file_matches(&stage.0.join(&bridge.filename), Some(&bridge.sha1)) {
            return Err(AppError::api("OptiFabric 校验失败，请重试"));
        }
        names.push(bridge.filename);
        if runtime_folder(&version, "mods")? != mods {
            return Err(AppError::param("Mod 目录已变更，请重试"));
        }
        publish(&stage.0, &mods, &names)?;
        Ok(names)
    }
    .await;
    to_resp(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_exact_game_and_hash() {
        assert!(fine_name(
            "preview_OptiFine_1.20.1_HD_U_I6_pre1.jar",
            "1.20.1"
        ));
        assert!(!fine_name("OptiFine_1.20.1_HD_U_I6.jar", "1.20"));
        assert!(!fine_name("OptiFine_1.20_HD_U_I6.jar.disabled", "1.20"));
        let mut file = download::cf_file_to_version(&serde_json::json!({
            "fileName":"optifabric-1.14.3.jar","gameVersions":["Fabric","1.20.1"],
            "downloadUrl":"https://example.org/file.jar"
        }));
        assert!(validate_bridge(&file, "1.20.1").is_err());
        file.sha1 = "a".repeat(40);
        assert!(validate_bridge(&file, "1.20.1").is_ok());
        assert!(validate_bridge(&file, "1.20").is_err());
    }

    #[test]
    fn incomplete_pair_rolls_back_and_existing_mod_survives() {
        let stage = Pending::new(&std::env::temp_dir()).unwrap();
        let mods = stage.0.join("mods");
        let pair = [
            "OptiFine_1.20.1_test.jar".into(),
            "optifabric-test.jar".into(),
        ];
        fs::write(stage.0.join(&pair[0]), b"fine").unwrap();
        assert!(publish(&stage.0, &mods, &pair).is_err());
        assert!(!mods.join(&pair[0]).exists());
        fs::write(stage.0.join(&pair[1]), b"bridge").unwrap();
        fs::write(mods.join("optifabric-older.jar"), b"old").unwrap();
        assert!(publish(&stage.0, &mods, &pair).is_err());
        assert_eq!(fs::read(mods.join("optifabric-older.jar")).unwrap(), b"old");
        assert!(!mods.join(&pair[0]).exists());
    }
}
