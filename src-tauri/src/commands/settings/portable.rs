//! Launch preferences only. Neither IPC nor disk format accepts paths,
//! account IDs, JVM/game arguments, network settings or executables.
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

const FORMAT: &str = "xml-launcher.launch";
const VERSION: u8 = 1;
const MAX_BYTES: u64 = 16 * 1024;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchPreferences {
    memory_mb: u32,
    auto_memory: bool,
    gc_preset: String,
    window_width: u32,
    window_height: u32,
    fullscreen: bool,
    follow_launcher_size: bool,
    launcher_visibility: String,
    process_priority: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: String,
    version: u8,
    preferences: LaunchPreferences,
}

impl LaunchPreferences {
    fn validate(&self) -> AppResult<()> {
        if !(512..=32768).contains(&self.memory_mb)
            || !(320..=16384).contains(&self.window_width)
            || !(240..=16384).contains(&self.window_height)
            || (self.fullscreen && self.follow_launcher_size)
            || !matches!(self.gc_preset.as_str(), "custom" | "default" | "g1" | "zgc")
            || !matches!(
                self.process_priority.as_str(),
                "lower" | "normal" | "higher"
            )
            || !matches!(
                self.launcher_visibility.as_str(),
                "stay" | "minimize" | "hide" | "hide_exit"
            )
        {
            return Err(AppError::param("启动设置中的内存、窗口或启动选项无效"));
        }
        Ok(())
    }
}

fn write_preferences(directory: &Path, preferences: LaunchPreferences) -> AppResult<String> {
    preferences.validate()?;
    if !directory.is_absolute() || !directory.is_dir() {
        return Err(AppError::param("请选择一个存在的文件夹"));
    }
    let data = serde_json::to_vec_pretty(&Document {
        format: FORMAT.into(),
        version: VERSION,
        preferences,
    })?;
    for i in 1..=100 {
        let name = if i == 1 {
            "XML-启动设置.json".into()
        } else {
            format!("XML-启动设置 ({i}).json")
        };
        let path = directory.join(&name);
        let mut file = match File::create_new(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        };
        if let Err(err) = file.write_all(&data).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(err.into());
        }
        return Ok(name);
    }
    Err(AppError::param("同名文件过多，请选择其他文件夹"))
}

fn read_preferences(path: &Path) -> AppResult<LaunchPreferences> {
    if !path.is_absolute()
        || !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        || !path.is_file()
    {
        return Err(AppError::param("请选择 XML 导出的启动设置 JSON 文件"));
    }
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES {
        return Err(AppError::param(
            "启动设置文件超过 16 KB，请选择 XML 导出的文件",
        ));
    }
    let doc: Document = serde_json::from_slice(&data).map_err(|_| {
        AppError::param("启动设置格式错误或包含不支持的字段，请选用 XML 导出的文件")
    })?;
    if doc.format != FORMAT || doc.version != VERSION {
        return Err(AppError::param(
            "不支持该启动设置版本，请从当前版本的 XML 重新导出",
        ));
    }
    doc.preferences.validate()?;
    Ok(doc.preferences)
}

#[tauri::command]
pub async fn export_launch_preferences(
    directory: PathBuf,
    preferences: LaunchPreferences,
) -> ApiResp<String> {
    to_resp(write_preferences(&directory, preferences))
}

#[tauri::command]
pub async fn import_launch_preferences(path: PathBuf) -> ApiResp<LaunchPreferences> {
    // Reading a file only stages values in the form. The existing Save action persists them.
    to_resp(read_preferences(&path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn fixture() -> LaunchPreferences {
        LaunchPreferences {
            memory_mb: 4096,
            auto_memory: true,
            gc_preset: "zgc".into(),
            window_width: 1024,
            window_height: 660,
            fullscreen: false,
            follow_launcher_size: true,
            launcher_visibility: "hide_exit".into(),
            process_priority: "normal".into(),
        }
    }

    #[test]
    fn roundtrip_never_overwrites_an_existing_backup() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let name = write_preferences(&dir, fixture()).unwrap();
        let second = write_preferences(&dir, fixture()).unwrap();
        assert_ne!(name, second);
        assert_eq!(read_preferences(&dir.join(name)).unwrap(), fixture());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn import_rejects_unknown_fields_bad_values_and_oversize_documents() {
        let path = std::env::temp_dir().join(format!("{}.json", uuid::Uuid::new_v4()));
        let valid = json!({"format": FORMAT,"version":VERSION,"preferences":fixture()});
        for (key, value) in [
            ("java_path", json!("ignored")),
            ("selected_account", json!("id")),
            ("jvm_args", json!("test")),
            ("game_args", json!("test")),
            ("p2p_enabled", json!(true)),
            ("memory_mb", json!(0)),
            ("window_height", json!(65535)),
            ("gc_preset", json!("unknown")),
            ("process_priority", json!("unknown")),
            ("fullscreen", json!(true)),
        ] {
            let mut bad = valid.clone();
            bad["preferences"][key] = value;
            fs::write(&path, bad.to_string()).unwrap();
            assert!(read_preferences(&path).is_err(), "{key}");
        }
        for (key, value) in [
            ("version", json!(2)),
            ("format", json!("other")),
            ("unknown", json!(1)),
        ] {
            let mut bad = valid.clone();
            bad[key] = value;
            fs::write(&path, bad.to_string()).unwrap();
            assert!(read_preferences(&path).is_err());
        }
        fs::write(&path, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(read_preferences(&path).is_err());
        fs::remove_file(path).unwrap();
    }
}
