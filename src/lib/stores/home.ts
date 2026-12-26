import { get, writable } from 'svelte/store';
import { call, CMD } from '$lib/api';
import { hint } from './hint';
import { MORE_ITEMS } from './nav';

export const DOWNLOAD_TABS = [
  { k: 'vanilla', t: '原版游戏' },
  { k: 'mod', t: 'Mod' },
  { k: 'modpack', t: '整合包' },
  { k: 'datapack', t: '数据包' },
  { k: 'resourcepack', t: '资源包' },
  { k: 'shader', t: '光影包' }
] as const;

// Store sidebar preferences as deep links. Each section keeps its landing page.
// /logs doubles as the top-level “更多” entry, so its sidebar row always stays.
export const sidebarGroups = [
  { title: '下载', items: DOWNLOAD_TABS.filter(item => item.k !== 'vanilla')
    .map(item => ({ href: '/download?tab=' + item.k, title: item.t })) },
  { title: '设置', items: [
    { href: '/settings?tab=account', title: '账号' },
    { href: '/settings?tab=java', title: 'Java' }
  ] },
  { title: '更多', items: MORE_ITEMS.filter(item => item.href !== '/logs') }
];

export type HomeLayout = { side: 'left' | 'right'; width: number | null };
export const layoutLimits = { min: 24, max: 42, standard: 26 };
export const defaultLayout = (): HomeLayout => ({ side: 'left', width: null });
export type Home = { hidden: string[]; title: string; text: string; url: string; layout: HomeLayout };
export const defaults = (): Home => ({ hidden: [], title: '', text: '', url: '', layout: defaultLayout() });
export const home = writable<Home>(defaults());

function withLayout(value: Home): Home {
  return { ...value, layout: value.layout ?? defaultLayout() };
}

export async function loadHome() {
  const reply = await call<Home>(CMD.loadHome);
  if (reply.code === 200 && reply.data) home.set(withLayout(reply.data));
  else if (reply.code >= 400) hint('error', '未能读取主页设置，暂用默认导航。' + reply.msg);
}

let lastSave: Promise<unknown> = Promise.resolve();
export function saveHome(changes: Partial<Home>) {
  // Layout and notice forms can save independently, using the last saved values.
  const saved = lastSave.then(async () => {
    const current = { ...get(home), ...changes };
    const reply = await call<Home>(CMD.saveHome, { home: current });
    if (reply.code !== 200 || !reply.data) {
      hint('error', '主页设置未保存。' + reply.msg);
      return false;
    }
    home.set(withLayout(reply.data));
    return true;
  });
  lastSave = saved.catch(() => {});
  return saved;
}

// Explicitly configured public, plain-text notices only. Render as a Svelte
// text node. No cookies, redirects, active HTML, or access to Tauri commands.
export async function readNotice(url: string, signal: AbortSignal) {
  const source = new URL(url);
  if (source.protocol !== 'https:' || source.username || source.password || source.search || source.hash) {
    throw Error('请检查主页文本地址');
  }
  const response = await fetch(source, {
    signal, credentials: 'omit', redirect: 'error', referrerPolicy: 'no-referrer',
    cache: 'no-store', headers: { Accept: 'text/plain' }
  });
  if (!response.ok || !response.body) throw Error('服务器返回 HTTP ' + response.status);
  if (response.headers.get('content-type')?.split(';')[0].trim().toLowerCase() !== 'text/plain') {
    throw Error('该地址未返回纯文本');
  }
  const reader = response.body.getReader();
  const decoder = new TextDecoder('utf-8', { fatal: true });
  let text = '', bytes = 0;
  try {
    for (;;) {
      const part = await reader.read();
      if (part.done) break;
      bytes += part.value.byteLength;
      if (bytes > 16384) throw Error('内容超过 16 KB');
      text += decoder.decode(part.value, { stream: true });
    }
    text = (text + decoder.decode()).trim();
    if (!text) throw Error('文本为空');
    return text;
  } finally {
    await reader.cancel().catch(() => {});
  }
}
