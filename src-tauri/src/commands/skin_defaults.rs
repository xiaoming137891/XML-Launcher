//! 从已安装的 Minecraft 客户端 jar 中读取官方默认皮肤。
//!
//! 不把 Mojang 贴图打包进启动器：只有当本机有客户端 jar 时，
//! 才从 jar 的 `assets/minecraft/textures/entity/player/{wide,slim}` 读取。
//! 没有客户端时返回空列表，前端继续使用用户本地皮肤库。

use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::util;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

const DEFAULT_NAMES: [(&str, &str); 9] = [
    ("steve", "Steve"),
    ("alex", "Alex"),
    ("zuri", "Zuri"),
    ("sunny", "Sunny"),
    ("noor", "Noor"),
    ("makena", "Makena"),
    ("kai", "Kai"),
    ("efe", "Efe"),
    ("ari", "Ari"),
];

#[derive(Debug, Clone, Serialize)]
pub struct DefaultSkin {
    pub id: String,
    pub name: String,
    /// 默认展示模型：classic | slim
    pub model: String,
    pub width: u32,
    pub height: u32,
    /// 粗手臂贴图 data URL
    pub data: String,
    /// 细手臂贴图 data URL（缺省时与 data 相同）
    pub slim_data: String,
}

fn find_client_jars() -> Vec<PathBuf> {
    let versions = util::game_dir().join("versions");
    let mut jars = Vec::new();
    let Ok(rd) = fs::read_dir(&versions) else {
        return jars;
    };
    for entry in rd.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let Ok(files) = fs::read_dir(entry.path()) else {
            continue;
        };
        for f in files.flatten() {
            let path = f.path();
            let name = f.file_name().to_string_lossy().to_lowercase();
            if !f.file_type().map(|t| t.is_file()).unwrap_or(false) {
                continue;
            }
            if !name.ends_with(".jar") || name.contains("installer") || name.contains("sources") {
                continue;
            }
            jars.push(path);
        }
    }
    jars.sort_by(|a, b| {
        let ma = fs::metadata(a).and_then(|m| m.modified()).ok();
        let mb = fs::metadata(b).and_then(|m| m.modified()).ok();
        mb.cmp(&ma)
    });
    jars
}

fn png_size_and_validate(bytes: &[u8]) -> AppResult<(u32, u32)> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| AppError::param(format!("默认皮肤 PNG 无效：{}", e)))?;
    let (w, h) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if !matches!((w, h), (64, 64) | (64, 32)) {
        return Err(AppError::param("默认皮肤尺寸不是 64×64 / 64×32"));
    }
    let buffer_size = reader
        .output_buffer_size()
        .ok_or_else(|| AppError::param("默认皮肤数据过大"))?;
    let mut out = vec![0u8; buffer_size];
    reader
        .next_frame(&mut out)
        .map_err(|e| AppError::param(format!("默认皮肤数据损坏：{}", e)))?;
    Ok((w, h))
}

fn read_zip_entry(zip: &mut ZipArchive<fs::File>, path: &str) -> Option<Vec<u8>> {
    let mut entry = zip.by_name(path).ok()?;
    if entry.size() > 8 * 1024 * 1024 {
        return None;
    }
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn read_defaults_from_jar(path: &Path) -> Vec<DefaultSkin> {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    let mut zip = match ZipArchive::new(file) {
        Ok(z) => z,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    for (key, label) in DEFAULT_NAMES {
        let wide_path = format!(
            "assets/minecraft/textures/entity/player/wide/{}.png",
            key
        );
        let slim_path = format!(
            "assets/minecraft/textures/entity/player/slim/{}.png",
            key
        );
        let Some(wide) = read_zip_entry(&mut zip, &wide_path) else {
            continue;
        };
        let Ok((width, height)) = png_size_and_validate(&wide) else {
            continue;
        };
        let slim = read_zip_entry(&mut zip, &slim_path)
            .filter(|b| png_size_and_validate(b).is_ok())
            .unwrap_or_else(|| wide.clone());
        out.push(DefaultSkin {
            id: format!("default-{}", key),
            name: label.to_string(),
            model: if key == "alex" { "slim".to_string() } else { "classic".to_string() },
            width,
            height,
            data: format!("data:image/png;base64,{}", STANDARD.encode(&wide)),
            slim_data: format!("data:image/png;base64,{}", STANDARD.encode(&slim)),
        });
    }
    out
}

fn load_default_skins() -> AppResult<Vec<DefaultSkin>> {
    for jar in find_client_jars() {
        let skins = read_defaults_from_jar(&jar);
        if !skins.is_empty() {
            return Ok(skins);
        }
    }
    Ok(Vec::new())
}

#[tauri::command]
pub async fn list_default_skins() -> ApiResp<Vec<DefaultSkin>> {
    let result = tokio::task::spawn_blocking(load_default_skins).await;
    match result {
        Ok(r) => to_resp(r),
        Err(e) => ApiResp::err(500, format!("读取官方默认皮肤失败：{}", e)),
    }
}
