import { writable } from 'svelte/store';

export type HintKind = 'info' | 'success' | 'error';

export interface HintItem {
  id: number;
  kind: HintKind;
  text: string;
  /** 常驻提示，例如下载中的进度，不自动消失 */
  sticky?: boolean;
  /** 0-100，用于下载进度提示 */
  percent?: number;
  /** 重复错误合并计数。游戏日志流只保留最新一条正文。 */
  count?: number;
  gameLog?: boolean;
}

let seq = 0;
export const hints = writable<HintItem[]>([]);

function showError(text: string, progressId?: number, gameLog = false): number {
  let id = progressId ?? ++seq;
  hints.update((list) => {
    const previous = list.find((item) => item.kind === 'error' &&
      (gameLog ? item.gameLog : !item.gameLog && item.text === text));
    if (previous) id = previous.id;
    // 失败独立于进度提示。即使用户之前关掉了进度条，也要报告任务失败。
    const rest = list.filter((item) => item.id !== progressId && item.id !== id);
    return [...rest, { id, kind: 'error', text, sticky: true, gameLog, count: (previous?.count ?? 0) + 1 }];
  });
  return id;
}

export function hintErrorLog(text: string): number {
  return showError(text, undefined, true);
}

/** 蓝=普通 / 绿=成功 / 红=错误 */
export function hint(kind: HintKind, text: string, ms = 3600): number {
  if (kind === 'error') return showError(text);
  const id = ++seq;
  hints.update((list) => [...list, { id, kind, text, sticky: false }]);
  if (ms > 0) setTimeout(() => dismissHint(id), ms);
  return id;
}

export function progressHint(text: string, percent?: number): number {
  const id = ++seq;
  hints.update((list) => [...list, { id, kind: 'info', text, sticky: true, percent }]);
  return id;
}

export function updateProgressHint(id: number, text: string, percent?: number) {
  hints.update((list) => list.map((h) => (h.id === id && h.kind === 'info' && h.sticky ? { ...h, text, percent } : h)));
}

export function finishProgressHint(id: number, kind: HintKind, text: string, ms = 3600) {
  if (kind === 'error') {
    showError(text, id);
    return;
  }
  hints.update((list) => list.map((h) => (h.id === id ? { ...h, text, kind, sticky: false, percent: 100 } : h)));
  setTimeout(() => dismissHint(id), ms);
}

export function dismissHint(id: number) {
  hints.update((list) => list.filter((h) => h.id !== id));
}

/** 全局 loading 计数（并发安全） */
export const loadingCount = writable(0);
export async function withLoading<T>(fn: () => Promise<T>): Promise<T> {
  loadingCount.update((n) => n + 1);
  try {
    return await fn();
  } finally {
    loadingCount.update((n) => Math.max(0, n - 1));
  }
}
export const isLoading = {
  subscribe: (run: (v: boolean) => void) => loadingCount.subscribe((n) => run(n > 0))
};
