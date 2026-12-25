import { open } from '@tauri-apps/plugin-dialog';
import { get, writable } from 'svelte/store';
import { call, CMD } from '$lib/api';
import { currentVersion } from '$lib/stores/account';
import { hint, progressHint, finishProgressHint } from '$lib/stores/hint';
import { refreshVersions, selectVersion } from '$lib/version-selection';

interface PackInfo {
  name: string;
  minecraft: string;
  loader: string;
  loaderVersion: string;
  optional: { key: string; name: string; selected: boolean }[];
}
interface Selection {
  meta: string;
  name: string;
  deferAssets: boolean;
  local: boolean;
  items: PackInfo['optional'];
}
type Options = { packName: string; deferAssets: boolean; optional: string[] };
export const packChoices = writable<Selection | null>(null);
let finish: ((out: Options | null) => void) | undefined;
export function resolveChoices(selection: Selection | null) {
  const done = finish;
  finish = undefined;
  packChoices.set(null);
  done?.(selection ? {
    packName: selection.name.trim(), deferAssets: selection.deferAssets,
    optional: selection.items.filter(item => item.selected).map(item => item.key)
  } : null);
}

export async function choosePack(
  request: { path: string } | { source: string; projectId: string; versionId: string },
  name = '', defer = false
): Promise<Options | null> {
  const res = await call<PackInfo>(CMD.inspectModpack, request);
  if (res.code !== 200 || !res.data) {
    hint(res.code === 499 ? 'info' : 'error', '读取整合包失败：' + res.msg);
    return null;
  }
  const info = res.data;
  const local = 'path' in request;
  if (!local && !info.optional.length) return {packName:name, deferAssets:defer, optional:[]};
  if (finish) {
    hint('info', '请先处理已打开的整合包');
    return null;
  }
  return new Promise(resolve => {
    finish = resolve;
    packChoices.set({
      name: name || info.name, local, deferAssets: defer, items: info.optional,
      meta: [info.name, 'Minecraft ' + info.minecraft, info.loader === 'vanilla' ? '原版' : info.loader + ' ' + info.loaderVersion].join(' · ')
    });
  });
}

// All entry points share a single import and retain a subsequent manual selection.
export const importingPack = writable(false);
export async function importPack(file?: string) {
  if (get(importingPack)) {
    hint('info', '正在导入另一个整合包，请在完成后重试');
    return;
  }
  importingPack.set(true);
  let id: number | undefined;
  try {
    const path = file ?? await open({
      title: '选择整合包',
      multiple: false,
      filters: [{name: 'Minecraft 整合包', extensions: ['mrpack','zip']}]
    });
    if (typeof path !== 'string') return;
    const opts = await choosePack({path});
    if (!opts) return;
    const previous = get(currentVersion);
    id = progressHint('正在安装 ' + (opts.packName || '整合包') + '…');
    const result = await call<string>(CMD.installLocalModpack, {path, ...opts});
    if (result.code !== 200 || !result.data) {
      finishProgressHint(id, 'error', '导入失败：' + result.msg);
      return;
    }
    const unchanged = get(currentVersion) === previous;
    await refreshVersions();
    if (unchanged) await selectVersion(result.data);
    finishProgressHint(id, 'success', '整合包已安装为 ' + result.data);
  } catch (e) {
    const message = '无法导入整合包：' + String(e);
    if (id !== undefined) finishProgressHint(id, 'error', message);
    else hint('error', message);
  } finally { importingPack.set(false); }
}
