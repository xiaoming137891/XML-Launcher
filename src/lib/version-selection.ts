import { get } from 'svelte/store';
import { call, CMD } from '$lib/api';
import { currentVersion, settings, versions, hint } from '$lib/stores/app';
import type { LocalVersion } from '$lib/types';

export async function selectVersion(name: string) {
  currentVersion.set(name);
  const current = get(settings);
  if (!current || current.selected_version === name) return;
  const next = { ...current, selected_version: name };
  settings.set(next);
  const result = await call(CMD.saveSettings, { settings: next });
  if (result.code !== 200) hint('error', `保存版本选择失败：${result.msg}`);
}

export async function refreshVersions() {
  const result = await call<LocalVersion[]>(CMD.getLocalVersions);
  if (result.code !== 200 || !result.data) {
    hint('error', `读取版本失败：${result.msg}`);
    return;
  }
  versions.set(result.data);
  const selected = get(currentVersion);
  if (!result.data.some((v) => v.name === selected)) {
    await selectVersion(result.data[0]?.name ?? '');
  }
}
