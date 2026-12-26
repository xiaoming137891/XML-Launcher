import type { LocalVersion, ProjectVersion } from '$lib/types';

export type ProjectFileGroup = { key: string; items: ProjectVersion[] };

const snapshot = /^\d{2}w\d{2}[a-z]$/i;
const numericRelease = /^\d+(\.\d+)*$/;
const versionOrder = new Intl.Collator('en', { numeric: true });

function versionRank(version: string): number[] | null {
  if (numericRelease.test(version)) return version.split('.').map(Number);
  const match = /^(\d{2})w(\d{2})[a-z]$/i.exec(version);
  return match ? [2000 + Number(match[1]), Number(match[2])] : null;
}

export function compareGameVersionDesc(a: string, b: string): number {
  const aSnapshot = snapshot.test(a);
  if (aSnapshot !== snapshot.test(b)) return aSnapshot ? 1 : -1;
  const aRank = versionRank(a);
  const bRank = versionRank(b);
  if (aRank && bRank) {
    for (let i = 0; i < Math.max(aRank.length, bRank.length); i++) {
      const diff = (bRank[i] ?? 0) - (aRank[i] ?? 0);
      if (diff) return diff;
    }
  } else if (aRank || bRank) return aRank ? -1 : 1;
  return versionOrder.compare(b, a);
}

function isGameVersionLike(value: string): boolean {
  return /^\d+(\.\d+)+([-_ ][\w.∞ -]+)?$/i.test(value) || /^\d{2}w\d{2}[\w∞-]+$/i.test(value) ||
    /^[abc]\d[\w.-]*$/i.test(value) || /^(?:rd|in|inf)-\d+$/i.test(value);
}

export function collectGameVersions(files: ProjectVersion[], includeAll = false): string[] {
  const versions = new Set<string>();
  for (const file of files) {
    for (const raw of file.game_versions) {
      const version = raw.trim();
      if (includeAll ? version : isGameVersionLike(version)) versions.add(version);
    }
  }
  return [...versions].sort(compareGameVersionDesc);
}

export function channelOf(file: ProjectVersion): 'release' | 'beta' | 'alpha' {
  const type = (file.version_type || 'release').toLowerCase();
  if (type.includes('alpha')) return 'alpha';
  if (type.includes('beta')) return 'beta';
  return 'release';
}

function byPublishedDesc(a: ProjectVersion, b: ProjectVersion): number {
  const dates = (Date.parse(b.date_published) || 0) - (Date.parse(a.date_published) || 0);
  return dates || versionOrder.compare(b.version_number || b.name, a.version_number || a.name);
}

function primaryVersion(file: ProjectVersion, includeAll: boolean): string {
  let first = '';
  for (const raw of file.game_versions) {
    const version = raw.trim();
    if ((includeAll ? !!version : isGameVersionLike(version)) &&
        (!first || compareGameVersionDesc(version, first) < 0)) first = version;
  }
  return first || '其他';
}

export function projectFileList(
  files: ProjectVersion[], { kind, filter, query, showTests }:
    { kind: string; filter: string; query: string; showTests: boolean }
) {
  const mod = kind === 'mod';
  const filtered = !!filter && filter !== 'all';
  const words = mod ? query.trim().toLowerCase().split(/\s+/).filter(Boolean) : [];
  const sort = kind === 'modpack' ? (a: ProjectVersion, b: ProjectVersion) =>
    Number(channelOf(b) === 'release') - Number(channelOf(a) === 'release') || byPublishedDesc(a, b) : byPublishedDesc;
  const groups = new Map<string, ProjectVersion[]>();
  let testsAvailable = false;
  let count = 0;
  for (const file of files) {
    if (filtered && (mod || file.game_versions.length) &&
        !file.game_versions.some(value => value.trim() === filter)) continue;
    if (words.length) {
      const text = [file.name, file.version_number, file.filename, ...file.game_versions].join(' ').toLowerCase();
      if (!words.every(word => text.includes(word))) continue;
    }
    if (mod && channelOf(file) !== 'release') {
      testsAvailable = true;
      if (!showTests) continue;
    }
    const key = filtered ? filter : primaryVersion(file, mod);
    const group = groups.get(key);
    if (group) group.push(file);
    else groups.set(key, [file]);
    count++;
  }
  return {
    count,
    testsAvailable,
    groups: [...groups].map(([key, items]) => ({ key, items: items.sort(sort) })).sort((a, b) => {
      if (a.key === '其他') return 1;
      if (b.key === '其他') return -1;
      return compareGameVersionDesc(a.key, b.key);
    })
  };
}

export function pickProjectFile(groups: ProjectFileGroup[], current: ProjectVersion | null, preferRelease: boolean) {
  let release: ProjectVersion | undefined;
  for (const group of groups) {
    for (const file of group.items) {
      if (file.id === current?.id) return file;
      if (preferRelease && !release && channelOf(file) === 'release') release = file;
    }
  }
  return release ?? groups[0]?.items[0] ?? null;
}

export function projectFilePage(groups: ProjectFileGroup[], page: number, perPage: number) {
  const start = (page - 1) * perPage;
  const end = start + perPage;
  let offset = 0;
  const visible: ProjectFileGroup[] = [];
  for (const group of groups) {
    const first = offset;
    offset += group.items.length;
    if (first >= end) break;
    if (offset > start) visible.push({ key: group.key, items: group.items.slice(Math.max(start - first, 0), end - first) });
  }
  return visible;
}

export function compatibleInstances(file: ProjectVersion, versions: LocalVersion[]): LocalVersion[] {
  const games = new Set(file.game_versions.map(version => version.trim().toLowerCase()));
  const loaders = new Set(file.loaders.map(loader => loader.toLowerCase()));
  return versions.filter(version => {
    const loader = version.loader?.toLowerCase();
    return !version.installing && !!loader && loader !== 'vanilla' &&
      games.has(version.game_version.toLowerCase()) && loaders.has(loader);
  });
}
