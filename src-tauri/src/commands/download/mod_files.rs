use super::{cf_file_raw, cf_file_to_version, cf_json, parse_project_version, CURSEFORGE_V1, MODRINTH};
use crate::commands::version;
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::{LocalVersion, ProjectVersion};
use crate::util::{self, DlTask};
use serde_json::Value;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const CURSEFORGE_PAGE_SIZE: u32 = 50;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurseforgeFilePage {
    items: Vec<ProjectVersion>,
    next_index: Option<u32>,
}

fn file_page(mut response: Value, index: u32) -> AppResult<CurseforgeFilePage> {
    let data = response["data"]
        .take()
        .as_array_mut()
        .map(std::mem::take)
        .ok_or_else(|| AppError::api("CurseForge 未返回有效的文件列表"))?;
    let total_count = response["pagination"]["totalCount"].as_u64();
    let end = index.checked_add(u32::try_from(data.len()).unwrap_or(u32::MAX))
        .ok_or_else(|| AppError::api("CurseForge 文件列表超出分页限制"))?;
    let has_more = total_count.map_or(data.len() == CURSEFORGE_PAGE_SIZE as usize, |total| u64::from(end) < total);
    if has_more && end == index {
        return Err(AppError::api("CurseForge 文件列表提前结束，请重试"));
    }
    Ok(CurseforgeFilePage {
        items: data.iter().map(cf_file_to_version).collect(),
        next_index: has_more.then_some(end),
    })
}

#[tauri::command]
pub async fn get_curseforge_file_page(project_id: String, index: u32) -> ApiResp<CurseforgeFilePage> {
    to_resp(async {
        let id = project_id.parse::<u64>().ok().filter(|id| *id > 0)
            .ok_or_else(|| AppError::param("无效的 CurseForge 项目编号"))?;
        let url = format!("{CURSEFORGE_V1}/mods/{id}/files?pageSize={CURSEFORGE_PAGE_SIZE}&index={index}");
        file_page(cf_json(&url).await?, index)
    }.await)
}

pub(super) fn installed_instance(target: &str) -> AppResult<LocalVersion> {
    version::local_versions()?.into_iter().find(|v| v.name == target && !v.installing)
        .ok_or_else(|| AppError::param("请选择已安装完成的游戏实例"))
}

pub(super) fn validate_compatibility(file: &ProjectVersion, mc: &str, loader: &str) -> AppResult<()> {
    if !mc.is_empty() && !loader.is_empty() && loader != "vanilla"
        && file.game_versions.iter().any(|gv| gv.eq_ignore_ascii_case(mc))
        && file.loaders.iter().any(|item| item.eq_ignore_ascii_case(loader))
    {
        Ok(())
    } else {
        Err(AppError::param(format!("此文件未声明支持 Minecraft {mc} / {loader}。请选择兼容实例，或单独下载文件。")))
    }
}

pub(super) async fn modrinth_file(project: &str, file: &str) -> AppResult<ProjectVersion> {
    let valid = |id: &str| !id.is_empty() && id.len() <= 100
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    if !valid(project) || !valid(file) {
        return Err(AppError::param("请选择有效的 Mod 项目和文件"));
    }
    let v = util::get_json_auto_with(&format!("{MODRINTH}/version/{file}"), 15).await?;
    if v["project_id"] != project || v["id"] != file {
        return Err(AppError::api("Modrinth 返回的项目或文件与选择不符，请刷新列表"));
    }
    parse_project_version(&v).ok_or_else(|| AppError::api("该版本没有可下载的文件"))
}

#[tauri::command]
pub fn get_mod_save_directory(target: Option<String>) -> ApiResp<String> {
    to_resp((|| {
        let dir = if let Some(name) = target {
            let instance = installed_instance(&name)?;
            crate::commands::library::runtime_folder(&instance.name, "mods")?
        } else {
            dirs::download_dir().ok_or_else(|| AppError::param("找不到系统下载目录"))?
        };
        util::ensure_dir(&dir)?;
        Ok(dir.to_string_lossy().into_owned())
    })())
}

struct DownloadScratch(PathBuf);

impl DownloadScratch {
    fn create() -> AppResult<Self> {
        let parent = util::launcher_dir().join("tmp");
        util::ensure_dir(&parent)?;
        let dir = parent.join(format!("mod-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for DownloadScratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn jar_path(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("jar"))
}

fn save_new_file(source: &Path, dest: &Path) -> AppResult<()> {
    let mut input = File::open(source)?;
    let mut output = File::create_new(dest).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            AppError::param("保存位置已有同名文件，请更换文件名或目录")
        } else { error.into() }
    })?;
    let result = io::copy(&mut input, &mut output).and_then(|_| output.sync_all());
    if let Err(error) = result {
        drop(output);
        let _ = fs::remove_file(dest);
        return Err(error.into());
    }
    Ok(())
}

#[tauri::command]
pub async fn save_mod_file(app: AppHandle, source: String, project_id: String, file_id: String, path: String) -> ApiResp<String> {
    to_resp(async {
        let dest = PathBuf::from(path);
        if !dest.is_absolute() || !dest.parent().is_some_and(Path::is_dir) || !jar_path(&dest)
            || dest.file_stem().and_then(|stem| stem.to_str())
                .is_none_or(|stem| stem.is_empty() || version::clean_version_name(stem) != stem)
        {
            return Err(AppError::param("请选择有效的 .jar 文件保存位置"));
        }
        if dest.symlink_metadata().is_ok() {
            return Err(AppError::param("保存位置已有同名文件，请更换文件名或目录"));
        }
        let file = match source.as_str() {
            "modrinth" => modrinth_file(&project_id, &file_id).await?,
            "curseforge" => cf_file_to_version(&cf_file_raw(&project_id, &file_id).await?),
            _ => return Err(AppError::param("无法识别 Mod 下载来源")),
        };
        if !jar_path(Path::new(&file.filename)) || !file.download_url.starts_with("https://") {
            return Err(AppError::api("没有可用的 .jar 下载文件"));
        }
        let temporary = DownloadScratch::create()?;
        let staged = temporary.0.join("mod.jar");
        let hash = if file.sha1.is_empty() { None } else { Some(file.sha1) };
        util::download_many(Some(app), "mod", vec![DlTask::new(file.download_url, staged.clone(), hash, file.filename)
            .with_size(file.file_size).with_aria2()]).await?;
        tokio::task::spawn_blocking(move || {
            let _keep_temporary = temporary;
            save_new_file(&staged, &dest)?;
            Ok::<String, AppError>(dest.to_string_lossy().into_owned())
        }).await.map_err(|error| AppError::inner(error.to_string()))?
    }.await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curseforge_file_pagination_reads_past_fifty() {
        let data = vec![serde_json::json!({"id":1}); 50];
        let first = file_page(serde_json::json!({"data":data, "pagination":{"totalCount":51}}), 0).unwrap();
        assert_eq!(first.next_index, Some(50));
        let payload = serde_json::json!({"data":[{"id":51}], "pagination":{"totalCount":51}});
        let second = file_page(payload, 50).unwrap();
        assert_eq!(second.next_index, None);
        assert_eq!(second.items[0].id, "51");
    }

    #[test]
    fn standalone_copy_does_not_overwrite() {
        let directory = std::env::temp_dir().join(format!("xml-mod-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let scratch = DownloadScratch(directory);
        let input = scratch.0.join("example.jar");
        let dest = scratch.0.join("chosen.jar");
        fs::write(&input, "new").unwrap();
        fs::write(&dest, "old").unwrap();
        assert!(save_new_file(&input, &dest).is_err());
        assert_eq!(fs::read_to_string(&dest).unwrap(), "old");
    }

    #[test]
    fn installer_requires_exact_game_and_loader() {
        let file = cf_file_to_version(&serde_json::json!({"gameVersions":["1.21.1", "Fabric"]}));
        assert!(validate_compatibility(&file, "1.21.1", "fabric").is_ok());
        assert!(validate_compatibility(&file, "1.21", "fabric").is_err());
        assert!(validate_compatibility(&file, "1.21.1", "forge").is_err());
    }
}
