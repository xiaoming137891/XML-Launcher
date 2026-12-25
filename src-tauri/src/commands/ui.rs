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
