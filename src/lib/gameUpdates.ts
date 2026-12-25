import { get, writable } from 'svelte/store';
import { call, CMD } from './api';
import type { RemoteVersion } from './types';
import { hint } from './stores/hint';

export const gameChannels = [
  { key: 'release', label: '正式版' },
  { key: 'snapshot', label: '快照版' }
] as const;
type Channel = typeof gameChannels[number]['key'];
type Version = { id: string; time: number };
type Preferences = Record<Channel, { enabled: boolean; latest?: Version }>;

const storageKey = 'xml.gameUpdates.v1';
const defaults = (): Preferences => ({ release: { enabled: true }, snapshot: { enabled: false } });
export const gameUpdates = writable(defaults());
export const gameNotices = writable<Partial<Record<Channel, string>>>({});
let checking = false;

function validId(id: unknown): id is string {
  return typeof id === 'string' && /^[a-zA-Z0-9][a-zA-Z0-9._ +\-]{0,79}$/.test(id);
}

function save(prefs: Preferences, userAction = false) {
  gameUpdates.set(prefs);
  try {
    localStorage.setItem(storageKey, JSON.stringify(prefs));
  } catch {
    if (userAction) hint('info', '无法保存游戏更新提醒，下次启动时会恢复原设置。');
  }
}

export function startGameUpdates() {
  const prefs = defaults();
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey) || '{}');
    for (const { key } of gameChannels) {
      const entry = saved?.[key];
      if (typeof entry?.enabled !== 'boolean') continue;
      prefs[key].enabled = entry.enabled;
      const last = entry.latest;
      if (entry.enabled && validId(last?.id) && Number.isFinite(last.time)) {
        prefs[key].latest = { id: last.id, time: last.time };
      }
    }
  } catch { /* 浏览器未开放本地存储时仍可在本次会话使用开关。 */ }
  gameUpdates.set(prefs);
  void checkGameUpdates();
}

export function setGameReminder(key: Channel, enabled: boolean) {
  // 每次重新开启都建立新的基准，不补发停用期间的通知。
  save({ ...get(gameUpdates), [key]: { enabled } }, true);
  dismissGameReminder(key);
  if (enabled) void checkGameUpdates();
}

export function dismissGameReminder(key?: Channel) {
  gameNotices.update((current) => key ? { ...current, [key]: undefined } : {});
}

export function gameDownloadUrl(id: string) {
  return '/download?tab=vanilla&version=' + encodeURIComponent(id);
}

async function checkGameUpdates() {
  if (checking || !navigator.onLine || !gameChannels.some(({ key }) => get(gameUpdates)[key].enabled)) return;
  checking = true;
  try {
    const result = await call<RemoteVersion[]>(CMD.fetchRemoteVersions);
    if (result.code !== 200 || !Array.isArray(result.data)) return;
    const newest: Partial<Record<Channel, Version>> = {};
    for (const item of result.data) {
      const key = item?.kind;
      if ((key !== 'release' && key !== 'snapshot') || !validId(item.id)) continue;
      const time = Date.parse(item.release_time);
      if (!Number.isFinite(time) || time <= (newest[key]?.time ?? 0)) continue;
      // 和下载页一样，把愚人节特别版排除在快照提醒之外。
      if (key === 'snapshot') {
        const date = new Date(time + 2 * 3600 * 1000);
        if (date.getUTCMonth() === 3 && date.getUTCDate() === 1) continue;
      }
      newest[key] = { id: item.id, time };
    }
    // 请求过程中允许更改开关。只接受更新的发布时间，避免切换镜像造成重复提醒。
    const prefs = { ...get(gameUpdates) };
    const notices = { ...get(gameNotices) };
    for (const { key } of gameChannels) {
      const { enabled, latest } = prefs[key];
      const next = newest[key];
      if (!enabled || !next || (latest && latest.time >= next.time)) continue;
      if (latest && latest.id !== next.id) notices[key] = next.id;
      prefs[key] = { enabled, latest: next };
    }
    save(prefs);
    gameNotices.set(notices);
  } finally {
    checking = false;
  }
}
