import { goto } from '$app/navigation';

export const MAIN_ITEMS = [
  { href: '/', icon: 'launch', title: '启动', slot: 'side1', size: 14 },
  { href: '/download', icon: 'download', title: '下载', slot: 'side2', size: 14 },
  { href: '/multiplayer', icon: 'globe', title: '联机', slot: 'side5', size: 17 },
  { href: '/settings', icon: 'settings', title: '设置', slot: 'side8', size: 18 },
  { href: '/logs', icon: 'more', title: '更多', slot: '', size: 15 }
];

export const MORE_ITEMS = [
  { href: '/logs', icon: 'help', title: '日志与帮助', slot: 'side6' },
  { href: '/help', icon: 'help', title: '使用帮助', slot: '' },
  { href: '/about', icon: 'about', title: '关于与鸣谢', slot: 'tab6' },
  { href: '/skin', icon: 'skin', title: '皮肤与披风', slot: 'side7' }
];

export function isMorePage(path: string) {
  return MORE_ITEMS.some((item) => item.href === path);
}

export function go(href: string) {
  return goto(href);
}

export function back(fallback = '/') {
  if (typeof history !== 'undefined' && history.length > 1) history.back();
  else void goto(fallback);
}
