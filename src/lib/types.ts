/** 统一返回体 */
export interface ApiResp<T> {
  code: number;
  msg: string;
  data: T | null;
}

export interface Account {
  id: string;
  name: string;
  uuid: string;
  kind: 'offline' | 'microsoft' | string;
  access_token?: string;
  refresh_token?: string;
  avatar?: string;
}

export interface AccountsPayload {
  accounts: Account[];
  selected: string;
}

export interface Settings {
  java_path: string;
  memory_mb: number;
  auto_memory?: boolean;
  gc_preset?: 'custom' | 'default' | 'g1' | 'zgc';
  download_source: 'auto' | 'official' | 'mirror' | string;
  download_limit_kib?: number;
  download_concurrency?: number;
  first_launch_chinese?: boolean;
  game_dir: string;
  selected_account: string;
  selected_version: string;
  auto_java: boolean;
  jvm_args: string;
  window_width: number;
  window_height: number;
  fullscreen: boolean;
  follow_launcher_size?: boolean;
  launcher_visibility?: string;
  process_priority?: string;
  game_args?: string;
  recent_game_dirs?: string[];
  named_game_dirs?: Record<string, string>;
  p2p_adapter: string;
  p2p_enabled: boolean;
  aria2_enabled: boolean;
  aria2_path: string;
  /** auto | discrete | integrated */
  gpu_preference: string;
}

export interface SkinEntry {
  file: string;
  name: string;
  size: number;
  width: number;
  height: number;
  modified: number;
  /** data:image/png;base64,... */
  data: string;
}

export interface CapeEntry {
  file: string;
  name: string;
  size: number;
  width: number;
  height: number;
  modified: number;
  data: string;
}

export interface DefaultSkin {
  id: string;
  name: string;
  model: 'classic' | 'slim' | string;
  width: number;
  height: number;
  data: string;
  slim_data: string;
}

export interface AccountSkin {
  account_id: string;
  account_name: string;
  kind: string;
  skin: string;
  cape: string;
  skin_file: string;
  cape_file: string;
  model: 'classic' | 'slim' | string;
  source: 'local' | 'microsoft' | 'none' | string;
  message: string;
}

export interface DownloadEngineInfo {
  aria2_enabled: boolean;
  aria2_found: boolean;
  aria2_path: string;
  detected_path: string;
}

export interface InstanceProfile {
  category?: '' | 'modded' | 'vanilla' | 'rare' | 'special';
  favorite: boolean;
  hidden: boolean;
  description: string;
  memory_mb: number | null;
  fullscreen: boolean | null;
  width?: number | null;
  height?: number | null;
  window_title?: string;
  login_mode?: string;
  disable_mod_updates?: boolean;
  shared_game_dir?: boolean;
  java_path: string;
  jvm_args: string;
  game_args: string;
  server: string;
}

export interface LocalVersion {
  profile?: InstanceProfile;
  /** Mutable game data such as saves and mods */
  game_dir?: string;
  version_dir?: string;
  root_dir?: string;
  name: string;
  id: string;
  /** 实际 Minecraft 原版版本号（加载器版本从 inheritsFrom 解析） */
  game_version: string;
  main_class: string;
  loader: string;
  loader_version: string;
  jar: string;
  inherits_from: string;
  /** release | snapshot | modpack 等 */
  kind: string;
  /** 自定义图标 data URL；为空时按加载器显示默认图标 */
  icon: string;
  mods: number;
  size: number;
  has_jar: boolean;
  /** 正在下载/安装，完成后才能启动 */
  installing: boolean;
}

export interface RemoteVersion {
  id: string;
  kind: string;
  url: string;
  release_time: string;
}

export interface LoaderVersion {
  version: string;
  stable: boolean;
  release_time?: string;
}

export interface SearchHit {
  project_id: string;
  slug: string;
  title: string;
  description: string;
  icon_url: string;
  downloads: number;
  follows: number;
  author: string;
  categories: string[];
  versions: string[];
  project_type: string;
  /** modrinth | curseforge */
  source?: string;
}

export interface Dependency {
  version_id: string | null;
  project_id: string | null;
  dependency_type: 'required' | 'optional' | 'incompatible' | 'embedded' | string;
}

export interface ProjectVersion {
  id: string;
  name: string;
  version_number: string;
  game_versions: string[];
  loaders: string[];
  date_published: string;
  download_url: string;
  filename: string;
  sha1?: string;
  file_size?: number;
  /** 文件下载次数 */
  downloads?: number;
  /** release | beta | alpha */
  version_type?: string;
  dependencies: Dependency[];
}

export interface DependencyChoice {
  project_id: string;
  title: string;
  version_id: string;
  dependency_type: 'required' | 'optional' | 'incompatible' | string;
}

export interface FolderEntry {
  file: string;
  name: string;
  size: number;
  broken: boolean;
}

export interface SchematicEntry {
  file: string;
  name: string;
  folder: string;
  format: string;
  size: number;
  modified: number;
}

export interface MaterialEntry {
  /** 完整方块 ID；若有状态，格式为 id[facing=north,half=bottom] */
  id: string;
  count: number;
}

export interface SchematicPreview {
  format: string;
  extension: string;
  width: number;
  height: number;
  length: number;
  grid_width: number;
  grid_height: number;
  grid_length: number;
  stride: number;
  downsampled: boolean;
  palette: string[];
  blocks: string;
  sparse: boolean;
  sparse_positions: string;
  sparse_pids: string;
  block_count: number;
  non_air_blocks: number;
  /** 精确材料统计，已按数量从大到小排序 */
  materials: MaterialEntry[];
  warning: string;
}

/** 资源包模型原始坐标为 0～16，角度以度为单位。 */
export interface BlockModelPart {
  x: number;
  y: number;
  uvlock: boolean;
  elements: Array<{
    from: [number, number, number];
    to: [number, number, number];
    rotation?: {
      axis: string;
      angle: number;
      origin: [number, number, number];
      rescale?: boolean;
    };
    faces: Record<string, {
      image: number;
      uv?: number[];
      rotation?: number;
      tintindex?: number;
    }>;
  }>;
}

export interface BlockTextureSet {
  id: string;
  /** PNG base64，不含 data: 前缀 */
  images: string[];
  /** 六面索引：+X, -X, +Y, -Y, +Z, -Z */
  faces: number[];
  missing: boolean;
  /** 当前方块状态匹配的所有模型，面贴图索引指向 images。 */
  parts?: BlockModelPart[];
}

export type GpuPreference = 'auto' | 'discrete' | 'integrated';

export interface GpuAdapter {
  name: string;
  vendor: string;
  /** discrete | integrated | other */
  kind: 'discrete' | 'integrated' | 'other' | string;
  memory_mb: number;
  driver: string;
  detail: string;
}

export interface GpuStatus {
  preference: GpuPreference | string;
  active: GpuPreference | string;
  adapters: GpuAdapter[];
  restart_required: boolean;
  registry_ok: boolean;
  message: string;
}

export interface LanWorld {
  motd: string;
  address: string;
  port: number;
  last_seen: string;
}

export interface ModUpdate {
  version_id: string;
  expected: string;
  channel: string;
  file: string;
  version_number: string;
  download_url: string;
  filename: string;
}

export interface LocalMod {
  file: string;
  name: string;
  size: number;
  enabled: boolean;
  broken: boolean;
}

export interface JavaInfo {
  path: string;
  version: string;
  major: number;
  arch: string;
}

export interface LogLine {
  time: string;
  level: string;
  text: string;
}

export interface GameState {
  running: boolean;
  version: string;
  pid: number;
  started_at: string;
  exit_code: number | null;
  crashed: boolean;
}

export interface McmodInfo {
  found: boolean;
  id: string;
  title: string;
  url: string;
  summary: string;
}

export interface AdapterInfo {
  name: string;
  ip: string;
  is_virtual: boolean;
}

export interface P2pInfo {
  adapters: AdapterInfo[];
  selected_adapter: AdapterInfo | null;
  needs_selection: boolean;
  needs_install: boolean;
  virtual_ip: string;
  virtual_adapter: string;
  lan_ip: string;
  preferred_ip: string;
  kind: 'virtual' | 'lan' | 'none' | string;
  hostname: string;
  port: number;
  node_running: boolean;
  node_id: string;
  download_dir: string;
}

export interface P2pStatus {
  running: boolean;
  node_id: string;
  download_dir: string;
}

export interface ShareInfo {
  ticket: string;
  code: string;
  name: string;
  size: number;
  hash: string;
}

export interface DownloadInfo {
  path: string;
  name: string;
  size: number;
}

export interface UpdateConfig {
  repository: string;
  mirror: string;
  can_publish: boolean;
  auto_check: boolean;
}

export interface LauncherUpdate {
  delta_size?: number | null;
  available: boolean;
  version: string;
  notes: string;
  size: number;
  sha256: string;
}

export interface UpdateProgress {
  stage?: 'patch'|'merge'|'download'|'fallback';
  received: number;
  total: number;
  speed: number;
}

export interface ProgressPayload {
  stage: string;
  done: number;
  total: number;
  name: string;
}

export type LoaderKind = 'vanilla' | 'fabric' | 'forge' | 'neoforge' | 'quilt';
