<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import NavIcon from './NavIcon.svelte';

  let path = $derived(page.url.pathname);
  let isHome = $derived(path === '/');

  const bigCards = [
    { href: '/', icon: 'launch', title: '启动游戏', desc: '选择版本，直接开玩' },
    { href: '/download', icon: 'download', title: '资源下载', desc: '原版 / 加载器 / Mod / 整合包' },
    { href: '/multiplayer', icon: 'globe', title: '联机大厅', desc: '局域网与服务器联机' },
    { href: '/settings', icon: 'settings', title: '启动器设置', desc: 'Java、内存、下载源' }
  ];

  const navItems = [
    { href: '/', icon: 'launch', title: '主页' },
    { href: '/download', icon: 'download', title: '资源下载' },
    { href: '/version-manage', icon: 'package', title: '版本管理' },
    { href: '/multiplayer', icon: 'globe', title: '联机大厅' },
    { href: '/logs', icon: 'file', title: '日志与帮助' },
    { href: '/settings', icon: 'settings', title: '启动器设置' }
  ];

  function go(href: string) {
    goto(href);
  }
</script>

<aside class="nav">
  {#if isHome}
    <div class="cards">
      {#each bigCards as c (c.href)}
        <button class="bigcard" class:active={path === c.href} onclick={() => go(c.href)}>
          <span class="icon"><NavIcon name={c.icon} size={22} /></span>
          <span class="txt">
            <span class="t">{c.title}</span>
            <span class="d">{c.desc}</span>
          </span>
        </button>
      {/each}
    </div>
    <div class="foot">
      <button class="link" onclick={() => go('/version-manage')}>版本管理</button>
      <span class="sep">|</span>
      <button class="link" onclick={() => go('/logs')}>日志帮助</button>
    </div>
  {:else}
    <div class="list">
      {#each navItems as n (n.href)}
        <button
          class="navitem"
          class:active={path === n.href || (n.href !== '/' && path.startsWith(n.href))}
          onclick={() => go(n.href)}
        >
          <span class="ni"><NavIcon name={n.icon} size={17} /></span>
          <span>{n.title}</span>
        </button>
      {/each}
      <button class="navitem" class:active={path.startsWith('/version-setup')} onclick={() => go('/version-setup')}>
        <span class="ni"><NavIcon name="blocks" size={17} /></span><span>安装新版本</span>
      </button>
    </div>
    <div class="foot">
      <button class="link" onclick={() => go('/')}>返回首页</button>
    </div>
  {/if}
</aside>

<style>
  .nav {
    width: var(--nav-w);
    flex: 0 0 var(--nav-w);
    background: var(--sidebar);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: 14px 12px 10px;
    overflow-y: auto;
  }
  .cards { display: flex; flex-direction: column; gap: 10px; }
  .bigcard {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 14px 14px;
    background: var(--content-solid);
    border-radius: 12px;
    border: 1px solid var(--border);
    text-align: left;
    --press-scale: .98;
  }
  .bigcard:hover { background: var(--pcl-hover); border-color: var(--primary); }
  .bigcard.active { border-color: var(--primary); }
  .bigcard .icon { font-size: 22px; width: 30px; text-align: center; }
  .bigcard .txt { display: flex; flex-direction: column; gap: 2px; }
  .bigcard .t { font-size: 15px; font-weight: 600; color: var(--text); }
  .bigcard .d { font-size: 11.5px; color: var(--text-dim); }

  .list { display: flex; flex-direction: column; gap: 2px; }
  .navitem {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 8px;
    color: var(--text-dim);
    text-align: left;
    font-size: 13.5px;
    --press-scale: .98;
  }
  .navitem:hover { background: var(--pcl-hover); color: var(--text); }
  .navitem.active { background: var(--pcl-active); color: var(--selected); font-weight: 600; }
  .ni { width: 18px; text-align: center; }

  .foot {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding-top: 12px;
    border-top: 1px solid var(--border);
  }
  .link { font-size: 11.5px; color: var(--muted); }
  .link:hover { color: var(--primary); text-decoration: underline; }
  .sep { color: var(--muted); font-size: 11px; }
</style>
