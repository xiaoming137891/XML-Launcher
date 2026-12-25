//! Per-instance choices are local launcher data. Never load launch options from downloaded packs.
use crate::{
    error::{to_resp, ApiResp, AppError, AppResult},
    models::Settings,
    util,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub favorite: bool,
    pub hidden: bool,
    pub description: String,
    pub category: String,
    pub memory_mb: Option<u32>,
    pub fullscreen: Option<bool>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub window_title: String,
    pub login_mode: String,
    pub disable_mod_updates: bool,
    pub java_path: String,
    pub jvm_args: String,
    pub game_args: String,
    pub server: String,
}

impl Profile {
    fn validate(&self) -> AppResult<()> {
        if self.window_title.encode_utf16().count() > 100
            || self.window_title.chars().any(char::is_control)
        {
            return Err(AppError::param("游戏窗口标题请使用不超过 100 个字符的单行文字"));
        }
        if self.width.is_some_and(|n| !(320..=16384).contains(&n))
            || self.height.is_some_and(|n| !(240..=16384).contains(&n))
        {
            return Err(AppError::param(
                "窗口宽度至少 320，高度至少 240，最大 16384 像素",
            ));
        }
        if !matches!(self.category.as_str(),""|"modded"|"vanilla"|"rare"|"special") {
            return Err(AppError::param("版本分类无效"));
        }
        if !matches!(self.login_mode.as_str(), "" | "offline" | "microsoft") {
            return Err(AppError::param("登录方式无效"));
        }
        if self.memory_mb.is_some_and(|n| !(512..=131072).contains(&n)) {
            return Err(AppError::param("内存应在 512 至 131072 MB 之间"));
        }
        if self.description.chars().count() > 128
            || self.java_path.len() > 2048
            || self.jvm_args.len() > 4096
            || self.game_args.len() > 4096
        {
            return Err(AppError::param("描述或启动参数过长"));
        }
        if self.server.len() > 255
            || self.server.contains(['/', '\\', '?', '#', '@'])
            || self.server.chars().any(char::is_whitespace)
            || self.server.starts_with('-')
            || self.server.ends_with(':')
            || self.server.chars().any(char::is_control)
        {
            return Err(AppError::param("请输入服务器域名或 IP，可带端口号"));
        }
        if !self.server.is_empty() {
            let url = reqwest::Url::parse(&format!("https://{}", self.server))
                .map_err(|_| AppError::param("服务器地址或端口无效"))?;
            if url.host_str().is_none() || url.port() == Some(0) {
                return Err(AppError::param("服务器地址或端口无效"));
            }
        }
        Ok(())
    }
    pub fn apply(&self, settings: &mut Settings) -> AppResult<()> {
        self.validate()?;
        if let Some(m) = self.memory_mb {
            settings.memory_mb = m;
        }
        if let Some(full) = self.fullscreen {
            settings.fullscreen = full;
        }
        if let Some(width) = self.width {
            settings.window_width = width;
        }
        if let Some(height) = self.height {
            settings.window_height = height;
        }
        if !self.game_args.is_empty() {
            settings.game_args = self.game_args.clone();
        }
        if !self.jvm_args.is_empty() {
            settings.jvm_args = self.jvm_args.clone();
        }
        Ok(())
    }
    pub fn extra_args(&self, game: &mut Vec<String>, modern: bool) {
        if !self.server.is_empty() {
            if modern {
                game.extend(["--quickPlayMultiplayer".to_string(), self.server.clone()]);
            } else {
                let (host, port) = self
                    .server
                    .rsplit_once(':')
                    .filter(|(_, p)| p.parse::<u16>().is_ok())
                    .unwrap_or((&self.server, "25565"));
                game.extend([
                    "--server".to_string(),
                    host.to_string(),
                    "--port".to_string(),
                    port.to_string(),
                ]);
            }
        }
    }
}

pub(super) fn path(name: &str) -> PathBuf {
    let key = util::version_dir(name).to_string_lossy().to_lowercase();
    util::launcher_dir()
        .join("instances")
        .join(format!("{:x}.json", md5::compute(key.as_bytes())))
}
pub(super) fn read(name: &str) -> Profile {
    fs::read(path(name))
        .ok()
        .and_then(|v| serde_json::from_slice(&v).ok())
        .unwrap_or_default()
}

#[tauri::command]
pub fn save_instance_profile(version: String, mut profile: Profile) -> ApiResp<()> {
    let result = (|| {
        if version.contains(['\\', '/', ':'])
            || !util::version_dir(&version)
                .join(format!("{version}.json"))
                .is_file()
        {
            return Err(AppError::param("版本不存在，请刷新列表"));
        }
        profile.description = profile.description.trim().to_owned();
        profile.window_title = profile.window_title.trim().to_owned();
        profile.java_path = profile.java_path.trim().to_owned();
        profile.server = profile.server.trim().to_owned();
        profile.validate()?;
        if !profile.java_path.is_empty() {
            let path = std::path::Path::new(&profile.java_path);
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if !path.is_absolute()
                || !path.is_file()
                || !matches!(name.as_str(), "java.exe" | "javaw.exe")
            {
                return Err(AppError::param("请浏览并选择已有的 java.exe 或 javaw.exe"));
            }
        }
        let path = path(&version);
        if profile == Profile::default() {
            if path.exists() {
                fs::remove_file(path)?;
            }
        } else {
            util::ensure_dir(path.parent().unwrap())?;
            util::write_json(&path, &serde_json::json!(profile))?;
        }
        Ok(())
    })();
    to_resp(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_profiles_keep_the_original_title_and_new_titles_are_single_line() {
        let mut p: Profile = serde_json::from_str(r#"{"favorite":true}"#).unwrap();
        assert!(p.favorite && p.window_title.is_empty());
        p.window_title = "世界".repeat(50);
        p.validate().unwrap();
        assert_eq!(serde_json::from_slice::<Profile>(&serde_json::to_vec(&p).unwrap()).unwrap(), p);
        for title in ["🎮".repeat(51), "foo\nbar".to_string(), "foo\0bar".to_string()] {
            p.window_title = title;
            assert!(p.validate().is_err());
        }
    }

    #[test]
    fn overrides_are_optional_and_server_uses_correct_syntax() {
        let mut settings = Settings::default();
        let original = settings.memory_mb;
        let mut p = Profile::default();
        p.apply(&mut settings).unwrap();
        assert_eq!(original, settings.memory_mb);
        p.memory_mb = Some(7000);
        p.fullscreen = Some(true);
        p.server = "example.com:24444".into();
        p.apply(&mut settings).unwrap();
        assert!(settings.fullscreen);
        assert_eq!(settings.memory_mb, 7000);
        let mut args = vec![];
        p.extra_args(&mut args, false);
        assert_eq!(args, ["--server", "example.com", "--port", "24444"]);
        args.clear();
        p.extra_args(&mut args, true);
        assert_eq!(args, ["--quickPlayMultiplayer", "example.com:24444"]);
        p.server = "example.com:123456".into();
        assert!(p.validate().is_err());
        p.server.clear();
        p.memory_mb = Some(0);
        assert!(p.validate().is_err());
    }
}
