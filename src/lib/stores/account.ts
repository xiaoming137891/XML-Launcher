import { writable, get } from 'svelte/store';
import type { Account, GameState, LocalVersion, Settings } from '../types';

export const settings = writable<Settings | null>(null);
export const accounts = writable<{ accounts: Account[]; selected: string }>({ accounts: [], selected: '' });
export const versions = writable<LocalVersion[]>([]);
export const currentVersion = writable<string>('');
export const gameState = writable<GameState>({
  running: false,
  version: '',
  pid: 0,
  started_at: '',
  exit_code: null,
  crashed: false
});
/** 下载源切换后自增，搜索页据此清空结果 */
export const sourceEpoch = writable(0);

export const currentAccount = {
  subscribe: (run: (a: Account | null) => void) =>
    accounts.subscribe((p) => run(p.accounts.find((a) => a.id === p.selected) ?? p.accounts[0] ?? null))
};

export function currentVersionName(): string {
  const s = get(settings);
  return get(currentVersion) || s?.selected_version || '';
}

export function selectedVersionObject(): LocalVersion | undefined {
  const name = currentVersionName();
  return get(versions).find((v) => v.name === name);
}

export function loaderLabel(loader: string): string {
  const map: Record<string, string> = {
    vanilla: '原版',
    fabric: 'Fabric',
    forge: 'Forge',
    neoforge: 'NeoForge',
    quilt: 'Quilt'
  };
  return map[loader] || loader || '原版';
}

export function loaderCategory(loader: string): string {
  if (loader === 'vanilla') return '';
  return loader || '';
}
