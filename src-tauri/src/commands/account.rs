//! 账号：离线账号 + 微软设备码登录
use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::models::Account;
use crate::util;
use serde_json::{json, Value};

/// 官方 Minecraft（Java 版）OAuth 客户端 ID。
/// PCL/Prism 同样使用该 Live Connect 应用，设备码必须走 login.live.com，
/// 否则 v2.0 consumers 端点会返回 AADSTS700016。
const MS_CLIENT_ID: &str = "00000000402b5328";
const MS_SCOPE: &str = "service::user.auth.xboxlive.com::MBI_SSL";
const DEVICE_CODE_URL: &str = "https://login.live.com/oauth20_connect.srf";
const TOKEN_URL: &str = "https://login.live.com/oauth20_token.srf";

fn persist(accounts: &[Account], selected: &str) -> AppResult<()> {
    let v = json!({ "accounts": accounts, "selected": selected });
    util::write_json(&util::accounts_path(), &v)
}

#[tauri::command]
pub fn get_accounts() -> ApiResp<Value> {
    let (accounts, selected) = util::load_accounts();
    let sel = if selected.is_empty() {
        accounts.first().map(|a| a.id.clone()).unwrap_or_default()
    } else {
        selected
    };
    ApiResp::ok(json!({ "accounts": accounts, "selected": sel }))
}

#[tauri::command]
pub fn add_offline_account(name: String) -> ApiResp<Account> {
    let r = (|| -> AppResult<Account> {
        let name = util::sanitize(&name.trim().to_string());
        if name.trim().is_empty() {
            return Err(AppError::param("玩家名不能为空"));
        }
        if name.chars().count() > 16 {
            return Err(AppError::param("玩家名不能超过 16 个字符"));
        }
        let (mut list, selected) = util::load_accounts();
        if list.iter().any(|a| a.name.eq_ignore_ascii_case(&name) && a.kind == "offline") {
            return Err(AppError::param("已存在同名离线账号"));
        }
        let acc = Account {
            id: format!("offline-{}", util::offline_uuid(&name)),
            name: name.clone(),
            uuid: util::offline_uuid(&name),
            kind: "offline".to_string(),
            access_token: String::new(),
            refresh_token: String::new(),
            avatar: Account::avatar_url(&name),
        };
        list.push(acc.clone());
        let sel = if selected.is_empty() { acc.id.clone() } else { selected };
        persist(&list, &sel)?;
        Ok(acc)
    })();
    to_resp(r)
}

#[tauri::command]
pub fn remove_account(id: String) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let (mut list, mut selected) = util::load_accounts();
        list.retain(|a| a.id != id);
        if selected == id {
            selected = list.first().map(|a| a.id.clone()).unwrap_or_default();
        }
        persist(&list, &selected)?;
        Ok(())
    })();
    to_resp(r)
}

#[tauri::command]
pub fn select_account(id: String) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let (list, _) = util::load_accounts();
        if !list.iter().any(|a| a.id == id) {
            return Err(AppError::param("账号不存在"));
        }
        persist(&list, &id)?;
        let mut s = util::load_settings();
        s.selected_account = id;
        util::save_settings(&s)?;
        Ok(())
    })();
    to_resp(r)
}

// ---------------- 微软设备码登录 ----------------

#[derive(serde::Deserialize)]
struct DeviceCodeResp {
    device_code: String,
    user_code: String,
    #[serde(default)]
    verification_uri: String,
    #[serde(default)]
    expires_in: u64,
    #[serde(default)]
    interval: u64,
    #[serde(default)]
    message: String,
}

#[tauri::command]
pub async fn ms_start_login() -> ApiResp<Value> {
    let r = async {
        let client = util::http(20)?;
        let resp = client
            .post(DEVICE_CODE_URL)
            .form(&[
                ("client_id", MS_CLIENT_ID),
                ("scope", MS_SCOPE),
                // Live Connect 设备码流程必须显式声明 response_type
                ("response_type", "device_code"),
            ])
            .send()
            .await?;
        if !resp.status().is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(AppError::api(format!("获取设备码失败: {}", text)));
        }
        let d: DeviceCodeResp = resp.json().await?;
        Ok::<Value, AppError>(json!({
            "device_code": d.device_code,
            "user_code": d.user_code,
            "verification_uri": if d.verification_uri.is_empty() { "https://www.microsoft.com/link".to_string() } else { d.verification_uri },
            "interval": d.interval.max(1),
            "expires_in": d.expires_in,
            "message": d.message
        }))
    }
    .await;
    to_resp(r)
}

async fn ms_token(client: &reqwest::Client, device_code: &str) -> AppResult<Value> {
    let resp = client
        .post(TOKEN_URL)
        .form(&[
            ("grant_type", "device_code"),
            ("client_id", MS_CLIENT_ID),
            ("device_code", device_code),
        ])
        .send()
        .await?;
    let v: Value = resp.json().await?;
    if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
        return Err(AppError::new(502, err.to_string()));
    }
    Ok(v)
}

async fn xbox_chain(client: &reqwest::Client, ms_access: &str) -> AppResult<(String, String)> {
    // 1. XBL
    let r1: Value = client
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .json(&json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                // 官方 Java 版 title client 使用 t= 前缀（自定义 Azure 应用才是 d=）
                "RpsTicket": format!("t={}", ms_access)
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()
        .await?
        .json()
        .await?;
    let xbl = r1
        .get("Token")
        .and_then(|t| t.as_str())
        .ok_or_else(|| AppError::new(502, "Xbox Live 认证失败"))?
        .to_string();
    let uhs = r1
        .get("DisplayClaims")
        .and_then(|d| d.get("xui"))
        .and_then(|x| x.as_array())
        .and_then(|a| a.first())
        .and_then(|x| x.get("uhs"))
        .and_then(|u| u.as_str())
        .ok_or_else(|| AppError::new(502, "Xbox Live 返回缺少 uhs"))?
        .to_string();

    // 2. XSTS
    let r2: Value = client
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .json(&json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()
        .await?
        .json()
        .await?;
    if let Some(xerr) = r2.get("XErr").and_then(|e| e.as_i64()) {
        let tip = match xerr {
            2148916233 => "该微软账号尚未创建 Xbox 档案",
            2148916235 => "该账号所在地区不支持 Xbox Live",
            2148916238 => "未成年账号需要先加入家庭组",
            _ => "XSTS 授权被拒绝",
        };
        return Err(AppError::new(502, format!("{}（XErr {}）", tip, xerr)));
    }
    let xsts = r2
        .get("Token")
        .and_then(|t| t.as_str())
        .ok_or_else(|| AppError::new(502, "XSTS 认证失败"))?
        .to_string();

    Ok((format!("XBL3.0 x={};{}", uhs, xsts), uhs))
}

/// 轮询登录：authorization_pending 时返回 code=204
#[tauri::command]
pub async fn ms_poll_login(device_code: String) -> ApiResp<Account> {
    let r = async {
        let client = util::http(20)?;
        let tok = ms_token(&client, &device_code).await?;
        let ms_access = tok
            .get("access_token")
            .and_then(|t| t.as_str())
            .ok_or_else(|| AppError::new(502, "未取得微软 access_token"))?
            .to_string();
        let refresh = tok
            .get("refresh_token")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string();

        let (identity, _) = xbox_chain(&client, &ms_access).await?;

        // 3. Minecraft 登录
        let mc: Value = client
            .post("https://api.minecraftservices.com/authentication/login_with_xbox")
            .json(&json!({ "identityToken": identity }))
            .send()
            .await?
            .json()
            .await?;
        let mc_token = mc
            .get("access_token")
            .and_then(|t| t.as_str())
            .ok_or_else(|| AppError::new(502, "Minecraft 服务认证失败（可能未拥有游戏）"))?
            .to_string();

        // 4. 档案
        let profile: Value = client
            .get("https://api.minecraftservices.com/minecraft/profile")
            .bearer_auth(&mc_token)
            .send()
            .await?
            .json()
            .await?;
        let name = profile
            .get("name")
            .and_then(|n| n.as_str())
            .ok_or_else(|| AppError::new(502, "该账号没有 Minecraft 档案"))?
            .to_string();
        let uuid = profile
            .get("id")
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string();

        let acc = Account {
            id: format!("ms-{}", uuid),
            name: name.clone(),
            uuid,
            kind: "microsoft".to_string(),
            access_token: mc_token,
            refresh_token: refresh,
            avatar: Account::avatar_url(&name),
        };
        let (mut list, _selected) = util::load_accounts();
        list.retain(|a| a.id != acc.id);
        list.push(acc.clone());
        persist(&list, &acc.id)?;
        let mut s = util::load_settings();
        s.selected_account = acc.id.clone();
        let _ = util::save_settings(&s);
        Ok::<Account, AppError>(acc)
    }
    .await;

    match r {
        Ok(acc) => ApiResp::ok(acc),
        Err(e) => {
            // authorization_pending / slow_down 属于正常轮询状态
            if e.msg.contains("authorization_pending") || e.msg.contains("slow_down") {
                ApiResp { code: 204, msg: e.msg, data: None }
            } else {
                ApiResp::err(e.code, e.msg)
            }
        }
    }
}
