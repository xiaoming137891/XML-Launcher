import { call, CMD, onEvent } from '$lib/api';
import type { LauncherUpdate, UpdateConfig, UpdateProgress } from '$lib/types';
import { hint } from './hint';

// 在不同页面之间保留更新进度。令牌只从发布表单传给本次调用。
export const updates = $state<{
  noRelease: boolean;
  config: UpdateConfig | null;
  latest: LauncherUpdate | null;
  task: 'loading' | 'saving' | 'checking' | 'downloading' | 'installing' | 'publishing' | '';
  error: string;
  showNotice: boolean;
  progress: UpdateProgress | null;
  verified: boolean;
  publishedUrl: string;
}>({
  noRelease: false,
  config: null,
  latest: null,
  task: '',
  error: '',
  showNotice: false,
  progress: null,
  verified: false,
  publishedUrl: ''
});

export async function startUpdates() {
  await loadUpdateConfig();
  if (updates.config?.auto_check && updates.config.repository) {
    await checkForUpdate(true);
  }
}

export async function loadUpdateConfig() {
  if (updates.task) return;
  updates.task = 'loading';
  updates.error = '';
  const result = await call<UpdateConfig>(CMD.updateConfig);
  if (result.code === 200 && result.data) updates.config = result.data;
  else updates.error = result.msg || '读取更新设置失败';
  updates.task = '';
}

export async function saveUpdateConfig(repository: string, autoCheck: boolean, mirror: string) {
  if (updates.task) return false;
  updates.task = 'saving';
  updates.error = '';
  const result = await call<UpdateConfig>(CMD.saveUpdateConfig, { repository, autoCheck, mirror });
  updates.task = '';
  if (result.code !== 200 || !result.data) {
    updates.error = result.msg || '保存更新设置失败';
    return false;
  }
  if (updates.config?.repository !== result.data.repository || updates.config.mirror !== result.data.mirror) {
    updates.latest = null;
    updates.noRelease = false;
    updates.verified = false;
    updates.showNotice = false;
    updates.publishedUrl = '';
  }
  updates.config = result.data;
  return true;
}

export async function checkForUpdate(background = false) {
  if (updates.task || !updates.config?.repository) return;
  updates.task = 'checking';
  updates.noRelease = false;
  updates.error = '';
  updates.showNotice = false;
  const result = await call<LauncherUpdate>(CMD.checkUpdate);
  if (result.code === 200 && result.data) {
    if (updates.latest?.sha256 !== result.data.sha256 || updates.latest?.version !== result.data.version) {
      updates.verified = false;
    }
    updates.latest = result.data;
    updates.showNotice = background && result.data.available;
  } else if (result.code === 200 && result.data === null) {
    updates.noRelease = true;
    updates.latest = null;
    updates.verified = false;
  } else {
    updates.error = result.msg || '检查更新失败';
    if (!updates.verified) updates.latest = null;
  }
  updates.task = '';
}

export async function downloadUpdate(full = false) {
  const update = updates.latest;
  if (updates.task || !update?.available || updates.verified) return;
  updates.task = 'downloading';
  updates.error = '';
  updates.progress = { received: 0, total: !full && update.delta_size || update.size, speed: 0, stage: !full && update.delta_size ? 'patch':'download' };
  const unlisten = await onEvent<UpdateProgress>('launcher-update-progress', (p) => {
    if(p.stage==='fallback') hint('info','补丁不可用，正在下载完整程序');
    updates.progress = p;
  });
  try {
    const result = await call(CMD.downloadUpdate, { version: update.version, sha256: update.sha256, full });
    if (result.code === 200) {
      updates.verified = true;
      hint('success', '启动器更新已通过校验，可在「设置 → 更新」中安装');
    } else {
      updates.error = result.msg || '下载更新失败';
      hint('error', updates.error);
    }
  } finally {
    unlisten();
    updates.progress = null;
    updates.task = '';
  }
}

export async function installUpdate() {
  if (updates.task || !updates.verified) return;
  updates.task = 'installing';
  updates.error = '';
  const result = await call(CMD.installUpdate);
  if (result.code !== 200) {
    updates.error = result.msg || '安装更新失败';
    // 游戏运行期间，后端仍保留已校验的更新包。
    updates.verified = result.code === 409;
    updates.task = '';
  }
}

export async function publishUpdate(input: {
  repository: string;
  path: string;
  token: string;
  version: string;
  notes: string;
}) {
  if (updates.task || !updates.config?.can_publish) return;
  updates.task = 'publishing';
  updates.error = '';
  updates.publishedUrl = '';
  const result = await call<string>(CMD.publishUpdate, input);
  if (result.code === 200 && result.data) {
    updates.publishedUrl = result.data;
    updates.noRelease = false;
    updates.latest = null;
    updates.verified = false;
    hint('success', '已发布到 GitHub Releases');
  } else {
    updates.error = result.msg || '发布更新失败';
    hint('error', updates.error);
  }
  updates.task = '';
}
