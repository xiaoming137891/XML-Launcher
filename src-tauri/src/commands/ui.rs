//! 自定义 UI / 皮肤配置
//!
//! 皮肤配置单独保存在 `PCLLauncherData/ui-theme.json`，
//! 与 settings.json、accounts.json 完全分离。
//!
//! 说明：
//! - 背景图、头像、自定义图标由前端在用户主动选择文件后转成 data URL 再保存。
//! - 后端只负责读写 JSON，不会扫描磁盘上的图片。
//! - 前端 `theme.js` 通过 Tauri IPC 调用这里的命令，业务页面完全不参与皮肤逻辑。

use std::fs;
use std::path::PathBuf;

use serde_json::Value;

use crate::error::{to_resp, ApiResp, AppResult};
use crate::util;

fn theme_path() -> PathBuf {
    util::launcher_dir().join("ui-theme.json")
}

/// 读取皮肤配置。文件不存在时返回 data: null。
#[tauri::command]
pub fn load_ui_theme() -> ApiResp<Option<Value>> {
    let r = (|| -> AppResult<Option<Value>> {
        let path = theme_path();
        if !path.exists() {
            return Ok(None);
        }
        Ok(util::read_json(&path))
    })();
    to_resp(r)
}

/// 保存皮肤配置（整体覆盖写入）。
#[tauri::command]
pub fn save_ui_theme(theme: Value) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        util::write_json(&theme_path(), &theme)?;
        Ok(())
    })();
    to_resp(r)
}

/// 删除本地皮肤配置，下次启动恢复“原版深色 UI”。
#[tauri::command]
pub fn reset_ui_theme() -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let path = theme_path();
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    })();
    to_resp(r)
}

/// Kept apart from themes: exporting colors must never export a private notice.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Home {
    hidden: Vec<String>,
    title: String,
    text: String,
    url: String,
    layout: HomeLayout,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct HomeLayout {
    side: LaunchSide,
    width: Option<i32>,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum LaunchSide {
    #[default]
    Left,
    Right,
}

impl Home {
    fn checked(mut self) -> AppResult<Self> {
        // Keep each section's default page and the controls needed to restore
        // navigation, install updates and access attribution reachable.
        self.hidden.retain(|s| {
            matches!(
                s.as_str(),
                "/download" | "/multiplayer" | "/logs"
                    | "/download?tab=mod" | "/download?tab=modpack"
                    | "/download?tab=datapack" | "/download?tab=resourcepack"
                    | "/download?tab=shader"
                    | "/settings?tab=account" | "/settings?tab=java"
                    | "/help" | "/about" | "/skin"
            )
        });
        self.hidden.sort();
        self.hidden.dedup();
        self.title = self.title.trim().to_owned();
        self.text = self.text.trim().to_owned();
        self.url = self.url.trim().to_owned();
        self.layout.width = self.layout.width.map(|width| width.clamp(24, 42));
        if self.title.chars().count() > 48
            || self.text.chars().count() > 4000
            || self.url.len() > 2048
        {
            return Err(crate::error::AppError::param(
                "请将标题和正文分别限制在 48 和 4000 字以内，网址不超过 2048 字节",
            ));
        }
        if !self.url.is_empty() {
            let valid = reqwest::Url::parse(&self.url).is_ok_and(|u| {
                u.scheme() == "https"
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.query().is_none()
                    && u.fragment().is_none()
            });
            if !valid {
                return Err(crate::error::AppError::param(
                    "请输入不含账号、参数或片段的 HTTPS 文本地址",
                ));
            }
        }
        Ok(self)
    }
}

#[tauri::command]
pub fn load_home() -> ApiResp<Home> {
    let path = util::launcher_dir().join("home.json");
    to_resp((|| {
        if !path.try_exists()? {
            return Ok(Home::default());
        }
        let home: Home = serde_json::from_slice(&fs::read(path)?)?;
        home.checked()
    })())
}

#[tauri::command]
pub fn save_home(home: Home) -> ApiResp<Home> {
    to_resp(home.checked().and_then(|h| {
        util::write_json(&util::launcher_dir().join("home.json"), &h)?;
        Ok(h)
    }))
}

#[test]
fn home_sidebar_visibility_preserves_landing_pages_and_recovery() {
    let home = Home {
        hidden: [
            "/download?tab=vanilla", "/download?tab=modpack", "/download?tab=modpack",
            "/settings?tab=launch", "/settings?tab=ui", "/settings?tab=about",
            "/settings?tab=update", "/settings?tab=java", "/help", "/unknown",
        ]
        .map(str::to_owned)
        .to_vec(),
        ..Home::default()
    }
    .checked()
    .unwrap();
    assert_eq!(home.hidden, ["/download?tab=modpack", "/help", "/settings?tab=java"]);
}

#[test]
fn home_never_hides_launch_or_settings_and_limits_sources() {
    let home = Home {
        hidden: ["/", "/logs", "/settings", "/logs"]
            .map(str::to_owned)
            .to_vec(),
        url: "https://example.org/news.txt".into(),
        ..Home::default()
    }
    .checked()
    .unwrap();
    assert_eq!(home.hidden, ["/logs"]);
    for address in [
        "http://example.org",
        "https://user@example.org/",
        "https://example.org/?key=x",
        "file:///C:/news.txt",
    ] {
        assert!(Home {
            url: address.to_owned(),
            ..Home::default()
        }
        .checked()
        .is_err());
    }
}
