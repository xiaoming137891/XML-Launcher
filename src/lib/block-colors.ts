/** 投影方块名称 → 预览颜色。颜色只用于 3D 预览，不修改存档或投影文件。 */

const MINECRAFT_COLORS: Record<string, string> = {
  white: '#e9ecef',
  orange: '#f0762b',
  magenta: '#c74ebd',
  light_blue: '#58a6d6',
  yellow: '#f2c94c',
  lime: '#7ac943',
  pink: '#f08fb8',
  gray: '#5f6470',
  light_gray: '#9da2ad',
  cyan: '#3aa6a6',
  purple: '#8a56c9',
  blue: '#3a5bbf',
  brown: '#7a5434',
  green: '#4d7d3a',
  red: '#b63a3a',
  black: '#25262b'
};

export function blockColor(name: string, paletteIndex = 0): string {
  const n = (name || '').toLowerCase();
  if (n.includes('water')) return '#3b8fd4';
  if (n.includes('lava') || n.includes('magma')) return '#ef7b2b';
  if (n.includes('glass')) return '#9ed8e5';
  if (n.includes('ice')) return '#a9dcf2';
  if (n.includes('snow')) return '#eef4f8';
  if (n.includes('grass') || n.includes('leaves') || n.includes('moss')) return '#5f9e46';
  if (n.includes('dirt') || n.includes('mud') || n.includes('podzol')) return '#7b583b';
  if (n.includes('sand')) return '#d8c88e';
  if (n.includes('deepslate')) return '#454b55';
  if (n.includes('stone') || n.includes('cobble') || n.includes('andesite') || n.includes('diorite') || n.includes('granite')) {
    return '#7d828a';
  }
  if (n.includes('log') || n.includes('wood') || n.includes('planks') || n.includes('bamboo')) return '#9b6a43';
  if (n.includes('netherrack') || n.includes('crimson')) return '#7c3337';
  if (n.includes('warped')) return '#2f8f8a';
  if (n.includes('end_stone') || n.includes('purpur')) return '#d8cf9d';
  if (n.includes('quartz')) return '#e7e4de';
  if (n.includes('obsidian') || n.includes('blackstone')) return '#2a2438';
  if (n.includes('gold')) return '#e7bd42';
  if (n.includes('iron') || n.includes('anvil')) return '#c9ced3';
  if (n.includes('copper')) return '#c1784a';
  if (n.includes('diamond')) return '#56d6cc';
  if (n.includes('emerald')) return '#3bc77a';
  if (n.includes('redstone')) return '#c73535';
  if (n.includes('lapis')) return '#2f56bd';
  if (n.includes('coal')) return '#2b2b2f';
  if (n.includes('brick')) return '#a44b3a';
  if (
    n.includes('terracotta') ||
    n.includes('wool') ||
    n.includes('concrete') ||
    n.includes('carpet') ||
    n.includes('stained_glass')
  ) {
    const token = n.split(':').pop()?.split('_')[0] || '';
    if (MINECRAFT_COLORS[token]) return MINECRAFT_COLORS[token];
    if (n.includes('terracotta')) return '#a65c45';
  }
  let hash = (paletteIndex + 1) * 2654435761;
  for (let i = 0; i < n.length; i++) hash = (hash * 33 + n.charCodeAt(i)) >>> 0;
  return `hsl(${hash % 360} 38% 52%)`;
}
