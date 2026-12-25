import type { LocalVersion } from './types';

/** 是否应该归入“可安装 Mod”分组（加载器/整合包/已装 Mod）。 */
export function isModdedVersion(v: LocalVersion): boolean {
  return (
    (!!v.loader && v.loader !== 'vanilla') ||
    v.kind === 'modpack' ||
    (v.mods ?? 0) > 0
  );
}

export function versionKindLabel(kind: string): string {
  switch ((kind || 'release').toLowerCase()) {
    case 'modpack':
      return '整合包';
    case 'snapshot':
      return '快照';
    case 'old_beta':
      return '旧测试版';
    case 'old_alpha':
      return '旧预览版';
    case 'release':
      return '正式版';
    default:
      return kind || '正式版';
  }
}

export function versionSubtitle(v: LocalVersion): string {
  const parts = [`${versionKindLabel(v.kind)} ${v.game_version || v.id}`];
  if (v.loader && v.loader !== 'vanilla') {
    const loader = v.loader === 'neoforge' ? 'NeoForge' : v.loader[0].toUpperCase() + v.loader.slice(1);
    parts.push(`${loader}${v.loader_version ? ` ${v.loader_version}` : ''}`);
  }
  return parts.join(', ');
}
