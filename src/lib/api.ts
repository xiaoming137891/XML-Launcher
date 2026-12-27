import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ApiResp } from './types';

/** 后端命令名集中管理，避免拼写错位 */
export const CMD = {
  serverAction: 'server_action',
  // 版本
  fetchRemoteVersions: 'fetch_remote_versions',
  getLocalVersions: 'get_local_versions',
  getVersionDetail: 'get_version_detail',
  controlDownload: 'control_download',
  installVersion: 'install_version',
  repairVersion: 'repair_version',
  deleteVersion: 'delete_version',
  renameVersion: 'rename_version',
  setVersionIcon: 'set_version_icon',
  fetchLoaderVersions: 'fetch_loader_versions',
  installLoader: 'install_loader',
  migrateLoader: 'migrate_loader',
  installFabricApi: 'install_fabric_api',
  installOptiFabric: 'install_optifabric',
  // Modrinth
  resourceCategories: 'resource_categories',
  searchModrinth: 'search_modrinth',
  getProject: 'get_project',
  getProjectVersions: 'get_project_versions',
  installMod: 'install_mod',
  resolveDependencies: 'resolve_dependencies',
  // MC百科
  mcmodLookup: 'mcmod_lookup',
  // P2P / 文件传输
  getP2pInfo: 'get_p2p_info',
  listVirtualAdapters: 'list_virtual_adapters',
  setP2pAdapter: 'set_p2p_adapter',
  p2pStatus: 'p2p_status',
  p2pStart: 'p2p_start',
  p2pStop: 'p2p_stop',
  createGameRoom: 'create_game_room',
  joinGameRoom: 'join_game_room',
  leaveGameRoom: 'leave_game_room',
  getGameRoom: 'get_game_room',
  p2pShareFile: 'p2p_share_file',
  p2pReceiveFile: 'p2p_receive_file',
  p2pOpenDownloads: 'p2p_open_downloads',
  // GitHub Releases 启动器更新
  updateConfig: 'update_config',
  saveUpdateConfig: 'save_update_config',
  checkUpdate: 'check_update',
  downloadUpdate: 'download_update',
  installUpdate: 'install_update',
  updateBuildVersion: 'update_build_version',
  publishUpdate: 'publish_update',
  // CurseForge (MCIM)
  searchCurseforge: 'search_curseforge',
  getCurseforgeVersions: 'get_curseforge_versions',
  getCurseforgeFilePage: 'get_curseforge_file_page',
  getModSaveDirectory: 'get_mod_save_directory',
  saveModFile: 'save_mod_file',
  installCurseforge: 'install_curseforge',
  installCurseforgeModpack: 'install_curseforge_modpack',
  resolveCurseforgeDependencies: 'resolve_curseforge_dependencies',
  listMods: 'list_mods',
  listFolderFiles: 'list_folder_files',
  checkModUpdates: 'check_mod_updates',
  updateMod: 'update_mod',
  undoModUpdate: 'undo_mod_update',
  copyVersion: 'copy_version',
  classifyArchive: 'classify_archive',
  listWorlds: 'list_worlds',
  importDataPack: 'import_data_pack',
  downloadDataPack: 'download_data_pack',
  moveModsToBackup: 'move_mods_to_backup',
  restoreMods: 'restore_mods',
  importResource: 'import_resource',
  toggleMod: 'toggle_mod',
  deleteMod: 'delete_mod',
  deleteFolderFile: 'delete_folder_file',
  importJar: 'import_jar',
  // 整合包
  inspectModpack: 'inspect_modpack',
  installModpack: 'install_modpack',
  installLocalModpack: 'install_local_modpack',
  downloadModpack: 'download_modpack',
  exportModpack: 'export_modpack',
  // 启动
  launchGame: 'launch_game',
  cancelLaunch: 'cancel_launch',
  getLaunchProgress: 'get_launch_progress',
  loadHome: 'load_home',
  saveHome: 'save_home',
  stopGame: 'stop_game',
  getGameState: 'get_game_state',
  // 账号
  getAccounts: 'get_accounts',
  addOfflineAccount: 'add_offline_account',
  removeAccount: 'remove_account',
  selectAccount: 'select_account',
  msStartLogin: 'ms_start_login',
  msPollLogin: 'ms_poll_login',
  // Java
  scanJava: 'scan_java',
  recommendJava: 'recommend_java',
  ensureJava: 'ensure_java',
  pickJavaPath: 'pick_java_path',
  // 皮肤
  listSkins: 'list_skins',
  readSkin: 'read_skin',
  importSkin: 'import_skin',
  saveSkinData: 'save_skin_data',
  deleteSkin: 'delete_skin',
  renameSkin: 'rename_skin',
  listCapes: 'list_capes',
  readCape: 'read_cape',
  importCape: 'import_cape',
  deleteCape: 'delete_cape',
  getAccountSkin: 'get_account_skin',
  refreshSkinCache: 'refresh_skin_cache',
  applySkin: 'apply_skin',
  applySkinData: 'apply_skin_data',
  listDefaultSkins: 'list_default_skins',
  // 投影 / 原理图
  scanSchematics: 'scan_schematics',
  readSchematicPreview: 'read_schematic_preview',
  readBlockTextures: 'read_block_textures',
  renameSchematic: 'rename_schematic',
  deleteSchematic: 'delete_schematic',
  openSchematic: 'open_schematic',
  // GPU 渲染
  getGpuStatus: 'get_gpu_status',
  applyGpuRendering: 'apply_gpu_rendering',
  // 设置
  requestedInstance: 'requested_instance',
  exportLaunchScript: 'export_launch_script',
  saveInstanceProfile: 'save_instance_profile',
  getSettings: 'get_settings',
  saveSettings: 'save_settings',
  previewLaunchMemory: 'preview_launch_memory',
  exportLaunchPreferences: 'export_launch_preferences',
  importLaunchPreferences: 'import_launch_preferences',
  getDownloadEngineInfo: 'get_download_engine_info',
  getGameDir: 'get_game_dir',
  getLauncherDir: 'get_launcher_dir',
  openPath: 'open_path',
  openVersionDir: 'open_version_dir',
  openModsDir: 'open_mods_dir',
  openVersionFolder: 'open_version_folder',
  importSchematic: 'import_schematic',
  scanLanWorlds: 'scan_lan_worlds',
  ensureVersionDirs: 'ensure_version_dirs',
  // 日志
  readLogs: 'read_logs',
  listLogFiles: 'list_log_files',
  clearLogs: 'clear_logs',
  getCrashReports: 'get_crash_reports',
  readCrashReport: 'read_crash_report'
} as const;

/**
 * 统一 invoke 封装：任何异常都规整为 { code, msg, data }，不向外抛出。
 * 前端只需判断 code 即可，避免页面因未捕获异常而白屏。
 */
const DOWNLOAD_COMMANDS = new Set<string>([
  'install_version',
  'repair_version',
  'install_loader',
  'migrate_loader',
  'install_fabric_api',
  'install_optifabric',
  'install_mod',
  'update_mod',
  'install_modpack',
  'download_modpack',
  'download_data_pack',
  'install_local_modpack',
  'install_curseforge',
  'install_curseforge_modpack',
  'ensure_java'
]);

function reportDownloadError(cmd: string, msg: string) {
  if (!DOWNLOAD_COMMANDS.has(cmd)) return;
  try {
    window.dispatchEvent(new CustomEvent('pcc-download-error', { detail: msg }));
  } catch {
    /* 非浏览器环境忽略 */
  }
}

export async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<ApiResp<T>> {
  try {
    const r = await invoke<ApiResp<T>>(cmd, args ?? {});
    if (!r || typeof r.code !== 'number') {
      reportDownloadError(cmd, '后端返回格式异常');
      return { code: 500, msg: '后端返回格式异常', data: null };
    }
    if (r.code >= 400) reportDownloadError(cmd, r.msg);
    else if (DOWNLOAD_COMMANDS.has(cmd)) {
      window.dispatchEvent(new CustomEvent('pcc-download-finished'));
    }
    return r;
  } catch (e: unknown) {
    const msg = typeof e === 'string' ? e : e instanceof Error ? e.message : '调用失败';
    reportDownloadError(cmd, msg);
    return { code: 500, msg, data: null };
  }
}

/** 订阅后端事件，失败时返回空函数（不打断页面） */
export async function onEvent<T>(name: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  try {
    return await listen<T>(name, (e) => cb(e.payload));
  } catch {
    return () => {};
  }
}

/** 字节格式化 */
export function fmtSize(bytes: number): string {
  if (!bytes || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB'];
  let i = 0;
  let v = bytes;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

/** 数字缩写 */
export function fmtCount(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return String(n ?? 0);
}

export function fmtTime(s: string): string {
  if (!s) return '';
  const d = new Date(s);
  if (isNaN(d.getTime())) return s;
  const p = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}
