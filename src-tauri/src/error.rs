use serde::Serialize;

/// 统一返回体：{ code, msg, data }
#[derive(Debug, Clone, Serialize)]
pub struct ApiResp<T> {
    pub code: i32,
    pub msg: String,
    pub data: Option<T>,
}

impl<T> ApiResp<T> {
    pub fn ok(data: T) -> Self {
        Self {
            code: 200,
            msg: "ok".to_string(),
            data: Some(data),
        }
    }

    /// 204 无数据
    pub fn empty() -> Self {
        Self {
            code: 204,
            msg: "no content".to_string(),
            data: None,
        }
    }

    pub fn err(code: i32, msg: impl Into<String>) -> Self {
        Self {
            code,
            msg: msg.into(),
            data: None,
        }
    }
}

/// 业务错误：code 遵循 200/204/400/500/502 约定
#[derive(Debug, Clone)]
pub struct AppError {
    pub code: i32,
    pub msg: String,
}

impl AppError {
    pub fn new(code: i32, msg: impl Into<String>) -> Self {
        Self {
            code,
            msg: msg.into(),
        }
    }
    /// 400 参数错误
    pub fn param(msg: impl Into<String>) -> Self {
        Self::new(400, msg)
    }
    /// 500 后端错误
    pub fn inner(msg: impl Into<String>) -> Self {
        Self::new(500, msg)
    }
    /// 502 上游 API 失败
    pub fn api(msg: impl Into<String>) -> Self {
        Self::new(502, msg)
    }
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.msg)
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::inner(format!("文件操作失败: {}", e))
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::inner(format!("JSON 解析失败: {}", e))
    }
}

impl From<reqwest::Error> for AppError {
    fn from(e: reqwest::Error) -> Self {
        AppError::api(format!("网络请求失败: {}", e))
    }
}

impl From<zip::result::ZipError> for AppError {
    fn from(e: zip::result::ZipError) -> Self {
        AppError::inner(format!("压缩包处理失败: {}", e))
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// 把 AppResult 转成统一返回体，命令层直接用
pub fn to_resp<T>(r: AppResult<T>) -> ApiResp<T> {
    match r {
        Ok(v) => ApiResp::ok(v),
        Err(e) => ApiResp::err(e.code, e.msg),
    }
}
