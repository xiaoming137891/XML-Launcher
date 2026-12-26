<script lang="ts">
  import { selection as slideSelection } from '$lib/selection';
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { APP_ATTRIBUTION, APP_NAME, APP_VERSION } from '$lib/version';
  import { MAIN_ITEMS, back, go, isMorePage } from '$lib/stores/nav';
  import { home } from '$lib/stores/home';
  import { arrowFocus } from '$lib/motion';
  import { glassNavigation as glass, preparingGlass } from '$lib/stores/glass';
  import type { NavProps } from '$lib/glass';
  import NavIcon from './NavIcon.svelte';

  let { navigation = false }: { navigation?: boolean } = $props();
  let appWindow: ReturnType<typeof getCurrentWindow> | null = null;
  let maximized = $state(false);
  const path = $derived(page.url.pathname);
  const innerTitle = $derived(path === '/version-manage' ? '版本选择' : path === '/version-setup' ? '版本设置' : '');
  const active = $derived(isMorePage(path) ? '/logs' : path);
  const visible = $derived(MAIN_ITEMS.filter(item => item.href === active || !$home.hidden.includes(item.href)));

  function navigate(href: string) {
    if (href !== active) void go(href);
  }

  function glassNav(node: HTMLElement, props: NavProps) {
    return $glass?.mountNav(node, props);
  }

  onMount(() => {
    let disposed = false;
    let off: (() => void) | undefined;
    try {
      appWindow = getCurrentWindow();
      syncMaximized();
      appWindow.onResized(syncMaximized).then((fn) => {
        if (disposed) fn();
        else off = fn;
      }).catch(() => {});
    } catch { /* 普通浏览器没有 Tauri 窗口 */ }
    return () => { disposed = true; off?.(); };
  });

  function syncMaximized() {
    appWindow?.isMaximized().then((v) => (maximized = v)).catch(() => {});
  }
</script>

<header class="titlebar" data-tauri-drag-region>
  {#if navigation && innerTitle}
    <div class="inner" data-tauri-drag-region>
      <button class="wb" aria-label="返回" title="返回 (Esc)" onclick={() => back()}>
        <NavIcon name="back" size={16} />
      </button>
      <span data-tauri-drag-region>{innerTitle}</span>
    </div>
  {:else}
    <div class="brand" data-tauri-drag-region title={`${APP_NAME} v${APP_VERSION}\n${APP_ATTRIBUTION}`}>
      <span class="logo" data-tauri-drag-region>
        <img width="30" height="30" src="/launcher-icon.png" alt="" draggable="false" />
      </span>
      <span class="name" data-tauri-drag-region>{APP_NAME}</span>
    </div>
    {#if navigation && $glass && visible.length >= 2}
      <div class="glass-nav" use:glassNav={{items: visible, value: active, onChange: navigate}}></div>
    {:else if navigation}
      <nav class:preparing={$preparingGlass && visible.length >= 2}
        use:slideSelection aria-label="主导航" use:arrowFocus={'horizontal'}>
        {#each visible as item (item.href)}
          <button class="tab" class:active={active === item.href}
            aria-current={active === item.href ? 'page' : undefined}
            onclick={() => navigate(item.href)}>
            <span class="glyph" data-icon-slot={item.slot}><NavIcon name={item.icon} size={$preparingGlass ? 28 : item.size} /></span>
            {item.title}
          </button>
        {/each}
      </nav>
    {/if}
  {/if}
  <div class="wbtns">
    <button class="wb" title="最小化" aria-label="最小化" onclick={() => appWindow?.minimize()}>
      <NavIcon name="minimize" size={12} />
    </button>
    <button class="wb" title={maximized ? '还原' : '最大化'} aria-label={maximized ? '还原' : '最大化'}
      onclick={() => appWindow?.toggleMaximize().then(syncMaximized)}>
      <NavIcon name={maximized ? 'restore' : 'maximize'} size={12} />
    </button>
    <button class="wb close" title="关闭" aria-label="关闭" onclick={() => appWindow?.close()}>
      <NavIcon name="close" size={12} />
    </button>
  </div>
</header>

<style>
  .titlebar {
    position: relative;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    flex: 0 0 var(--title-h);
    color: var(--title-text);
    background: transparent;
    z-index: 2;
  }
  .glass-nav { grid-column: 2; display: grid; place-items: center; }
  .brand, .inner, nav, .wbtns, .tab, .wb, .glyph, .logo { display: flex; align-items: center; }
  .brand { padding-left: 20px; gap: 10px; }
  .logo { width: 30px; height: 30px; justify-content: center; }
  .logo img { pointer-events: none; image-rendering: pixelated; border-radius: 9px; }
  .name { font-size: var(--fs-heading); letter-spacing: .02em; font-weight: 700; white-space: nowrap; }
  .inner { grid-column: 1 / 3; gap: 8px; padding-left: 12px; font-size: 15px; }
  nav { grid-column: 2; gap: 4px; padding: 4px; border-radius: var(--radius); }
  .tab, .wb { color: inherit; justify-content: center; position: relative; }
  .tab { min-height: max(34px, 1.85em); border-radius: var(--radius-sm); gap: 8px; padding: 0 clamp(10px, 1.5vw, 19px); font-weight: 550; }
  .glyph { justify-content: center; width: 16px; }
  /* Reserve the final tab geometry so late GPU readiness doesn't shift the page. */
  nav.preparing { height: 62px; gap: 0; padding-inline: 7px; border-radius: 99px; }
  nav.preparing .tab { flex-direction: column; width: 86px; height: 54px; padding: 0; gap: 1px; font-size: 10px; line-height: 1.2; border-radius: 99px; }
  nav.preparing .glyph { width: 28px; }
  .tab:hover, .wb:hover { background: var(--title-hover); }
  .tab:active, .wb:active { background: var(--title-press); }
  .tab.active {
    color: var(--title-active);
    font-weight: 700;
  }
  /* Extra vertical tolerance only. Preserve gaps for native window drag. */
  .tab::after, .wb::after {
    content: '';
    position: absolute;
    inset: -5px 0;
  }
  .wbtns { grid-column: 3; justify-self: end; margin-right: 12px; gap: 4px; }
  .wb { width: 36px; height: 34px; border-radius: var(--radius-sm); padding: 0; }
  .wbtns .wb.close:hover { background: var(--hint-error); color: var(--on-action); }
  @media (max-width: 1000px) { .tab { padding-inline: 10px; gap: 6px; } }
  @media (max-width: 850px) { .name { display: none; } }
  @media (max-width: 740px) {
    nav { gap: 3px; }
    .tab { gap: 5px; padding-inline: 8px; }
    .brand { padding-left: 9px; }
    .wbtns { margin-right: 6px; }
  }
</style>
