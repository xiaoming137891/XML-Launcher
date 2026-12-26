use serde::{Deserialize, Serialize};

/// 账号（离线 / 微软）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub name: String,
    pub uuid: String,
    /// offline | microsoft
    pub kind: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub avatar: String,
}

impl Account {
    pub fn avatar_url(name: &str) -> String {
        format!("https://mc-heads.net/avatar/{}/64", name)
    }
}

/// 启动器设置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// java.exe 绝对路径，空表示自动
    pub java_path: String,
    /// 最大内存 MB
    pub memory_mb: u32,
    /// 启动时动态计算，保留手动数值作为后备。
    pub auto_memory: bool,
    /// custom | default | g1 | zgc
    pub gc_preset: String,
    /// auto | official | mirror
    pub download_source: String,
    /// 游戏文件的合计下载速度，KiB/s，0 表示不限速。
    pub download_limit_kib: u32,
    /// 一批同时下载的文件数，0 表示按资源种类自动选择。
    pub download_concurrency: u32,
    /// 仅对没有 options.txt 的新游戏指定语言。
    pub first_launch_chinese: bool,
    /// 游戏目录（.minecraft），空表示默认
    pub game_dir: String,
    pub selected_account: String,
    pub selected_version: String,
    pub auto_java: bool,
    pub jvm_args: String,
    /// 附加窗口参数，空表示默认
    pub window_width: u32,
    pub window_height: u32,
    pub fullscreen: bool,
    pub follow_launcher_size: bool,
    pub launcher_visibility: String,
    pub process_priority: String,
    pub game_args: String,
    pub recent_game_dirs: Vec<String>,
    pub named_game_dirs: std::collections::BTreeMap<String, String>,
    /// P2P 使用的虚拟网卡标识（网卡名或 IP，空表示自动）
    pub p2p_adapter: String,
    /// P2P 节点开关，控制联机与文件传输。启动器更新独立于此设置。
    pub p2p_enabled: bool,
    /// 是否优先使用 aria2 加速大文件下载
    pub aria2_enabled: bool,
    /// aria2c.exe 路径；空表示自动查找启动器目录
    pub aria2_path: String,
    /// GPU 渲染偏好：auto | discrete | integrated
    pub gpu_preference: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            java_path: String::new(),
            memory_mb: 4096,
            auto_memory: false,
            gc_preset: "custom".into(),
            download_source: "auto".to_string(),
            download_limit_kib: 0,
            download_concurrency: 0,
            first_launch_chinese: false,
            game_dir: String::new(),
            selected_account: String::new(),
            selected_version: String::new(),
            auto_java: true,
            jvm_args: "-XX:+UseG1GC -XX:-UseAdaptiveSizePolicy -XX:-OmitStackTraceInFastThrow".to_string(),
            window_width: 854,
            window_height: 480,
            fullscreen: false,
            follow_launcher_size: false,
            launcher_visibility: "stay".into(),
            process_priority: "normal".into(),
            game_args: String::new(),
            recent_game_dirs: vec![],
            named_game_dirs: Default::default(),
            p2p_adapter: String::new(),
            p2p_enabled: true,
            aria2_enabled: true,
            aria2_path: String::new(),
            gpu_preference: "auto".to_string(),
        }
    }
}

/// 本地已安装版本
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalVersion {
    #[serde(default)]
    pub profile: crate::commands::profile::Profile,
    pub game_dir: String,
    pub version_dir: String,
    pub root_dir: String,
    pub name: String,
    pub id: String,
    /// 真正的 Minecraft 原版版本号（加载器版本会从 inheritsFrom 解析）
    pub game_version: String,
    pub main_class: String,
    /// vanilla | fabric | forge | neoforge | quilt
    pub loader: String,
    pub loader_version: String,
    pub jar: String,
    pub inherits_from: String,
    /// release | snapshot | modpack 等 version.json 中的类型
    #[serde(default)]
    pub kind: String,
    /// 自定义图标 data URL；为空时前端按加载器显示默认图标
    #[serde(default)]
    pub icon: String,
    pub mods: usize,
    pub size: u64,
    pub has_jar: bool,
    /// 是否正在下载/安装（安装未完成时禁止启动）
    pub installing: bool,
}

/// 远端版本
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteVersion {
    pub id: String,
    /// release | snapshot | old_beta | old_alpha
    pub kind: String,
    pub url: String,
    pub release_time: String,
}

/// 加载器版本
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoaderVersion {
    pub version: String,
    pub stable: bool,
    #[serde(default)]
    pub release_time: String,
}

/// Modrinth 搜索命中项
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub project_id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub icon_url: String,
    pub downloads: u64,
    pub follows: u64,
    pub author: String,
    pub categories: Vec<String>,
    pub versions: Vec<String>,
    pub project_type: String,
}

/// Modrinth 文件版本
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectVersion {
    pub id: String,
    pub name: String,
    pub version_number: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub date_published: String,
    pub download_url: String,
    pub filename: String,
    #[serde(default)]
    pub sha1: String,
    #[serde(default)]
    pub file_size: u64,
    /// 文件下载次数（CurseForge 文件接口可能不返回）
    #[serde(default)]
    pub downloads: u64,
    /// release | beta | alpha
    #[serde(default)]
    pub version_type: String,
    pub dependencies: Vec<Dependency>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Dependency {
    pub version_id: Option<String>,
    pub project_id: Option<String>,
    /// required | optional | incompatible | embedded
    pub dependency_type: String,
}

/// 依赖解析结果（供前端弹窗展示可选依赖与冲突）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DependencyChoice {
    pub project_id: String,
    pub title: String,
    pub version_id: String,
    pub dependency_type: String,
}

/// 版本目录下的文件（材质/光影/投影等）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderEntry {
    pub file: String,
    pub name: String,
    pub size: u64,
    pub broken: bool,
}

/// 局域网 Minecraft 世界
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanWorld {
    pub motd: String,
    pub address: String,
    pub port: u16,
    pub last_seen: String,
}

/// 下载进度事件
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub stage: String,
    pub done: usize,
    pub total: usize,
    pub name: String,
}

/// 游戏运行状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameState {
    pub running: bool,
    pub version: String,
    pub pid: u32,
    /// 启动时间
    pub started_at: String,
    /// 退出码
    pub exit_code: Option<i32>,
    /// 是否异常退出
    pub crashed: bool,
}

impl Default for GameState {
    fn default() -> Self {
        Self {
            running: false,
            version: String::new(),
            pid: 0,
            started_at: String::new(),
            exit_code: None,
            crashed: false,
        }
    }
}

/// 日志行
#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub time: String,
    pub level: String,
    pub text: String,
}

/// 本地 Mod
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalMod {
    pub file: String,
    pub name: String,
    pub size: u64,
    pub enabled: bool,
    pub broken: bool,
}

/// Java 运行时
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JavaInfo {
    pub path: String,
    pub version: String,
    pub major: i32,
    pub arch: String,
}
