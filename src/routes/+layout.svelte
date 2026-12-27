<script lang="ts">
  import '../app.css';
  import { onMount } from 'svelte';
  import { get } from 'svelte/store';
  import { MAIN_ITEMS, MORE_ITEMS, isMorePage, back, go } from '$lib/stores/nav';
  import { navigatePane } from '$lib/motion';
  import { page } from '$app/state';
  import CloseGuard from './multiplayer/server/CloseGuard.svelte';
  import TitleBar from '$lib/components/TitleBar.svelte';
  import LeftNav from '$lib/components/LeftNav.svelte';
  import Hint from '$lib/components/Hint.svelte';
  import DownloadIndicator from '$lib/components/DownloadIndicator.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import { call, CMD, fmtSize, onEvent } from '$lib/api';
  import { startUpdates, updates } from '$lib/stores/updates.svelte';
  import { startGameUpdates } from '$lib/gameUpdates';
  import { loadHome } from '$lib/stores/home';
  import { APP_NAME } from '$lib/version';
  import type { AccountsPayload, GameState, Settings } from '$lib/types';
  import { settings, accounts, versions, currentVersion, gameState } from '$lib/stores/account';
  import { hint } from '$lib/stores/hint';
  import { refreshVersions } from '$lib/version-selection';
  import PackChoices from '$lib/components/PackChoices.svelte';
  import { importPack } from '$lib/modpacks';
  import WorldFiles from './version-setup/WorldFiles.svelte';

  import { watchGlass, glassButton } from '$lib/stores/glass';

  onMount(watchGlass);

  let { children } = $props();
  let dataPack = $state<{version:string,file:string}|null>(null);
  let path = $derived(page.url.pathname);
  const column = $derived(MAIN_ITEMS.findIndex((item) => item.href === (isMorePage(path) ? '/logs' : path)));
  const row = $derived(MORE_ITEMS.findIndex((item) => item.href === path));
  // Version pages sit one level inside the launch tab.
  const position = $derived<[number, number]>(column < 0
    ? [path === '/version-setup' ? .75 : .5, 0]
    : [column, row]);

  // 设置和本地版本加载完毕后再显示各页面，检查更新不阻塞启动。
  let loading = $state(true);

  async function bootstrap() {
    // 设置
    const s = await call<Settings>(CMD.getSettings);
    if (s.code === 200 && s.data) {
      settings.set(s.data);
      const saved = s.data.selected_version || '';
      const local = get(versions);
      currentVersion.set(saved || local[0]?.name || '');
    } else {
      hint('error', `读取设置失败：${s.msg}`);
    }

    // 账号
    const a = await call<AccountsPayload>(CMD.getAccounts);
    if (a.code === 200 && a.data) accounts.set(a.data);

    // 版本
    await refreshVersions();

    // 游戏进程状态
    const g = await call<GameState>(CMD.getGameState);
    if (g.code === 200 && g.data) gameState.set(g.data);
  }

  async function handleDrop(file: string) {
    const lower = file.toLowerCase();
    const ver = get(currentVersion);
    if (lower.endsWith('.zip')) {
      const kind = await call<string>(CMD.classifyArchive,{path:file});
      if (kind.code !== 200 || !kind.data) { hint('error',kind.msg); return; }
      if (kind.data === 'datapacks') {
        if (!ver) {hint('error','请先选择有存档的游戏版本');return;}
        dataPack = {version:ver,file};
        void go('/version-setup');
        return;
      }
      if (kind.data !== 'modpack') {
        if (!ver) { hint('error','请先选择一个游戏版本再导入资源'); return; }
        const r = await call<string>(CMD.importResource,{version:ver,folder:kind.data,path:file});
        if (r.code === 200) {
          const label = kind.data === 'shaderpacks' ? '光影' : '资源包';
          hint('success', `已导入到「${ver}」使用的${label}文件夹：${r.data}`);
          window.dispatchEvent(new CustomEvent('library-updated'));
        } else hint('error',r.msg);
        return;
      }
    }
    if (lower.endsWith('.mrpack') || lower.endsWith('.zip')) {
      await importPack(file);
      return;
    }
    if (lower.endsWith('.jar') || lower.endsWith('.jar.disabled')) {
      if (!ver) {
        hint('error', '请先选择一个游戏版本再拖入 Mod');
        return;
      }
      const r = await call<string>(CMD.importJar, { path: file, targetVersion: ver });
      if (r.code === 200) {
        hint('success', `已导入到「${ver}」使用的 Mod 文件夹：${r.data}`);
        await refreshVersions();
        window.dispatchEvent(new CustomEvent('library-updated'));
      } else hint('error', `导入失败：${r.msg}`);
      return;
    }
    if (/\.(?:litematic|litematica|schem|schematic|nbt)$/.test(lower)) {
      if (!ver) {
        hint('error', '请先选择一个游戏版本');
        return;
      }
      const r = await call<string>(CMD.importSchematic, { path: file, version: ver });
      if (r.code === 200) {
        hint('success', `已导入到「${ver}」使用的投影文件夹：${r.data}`);
        window.dispatchEvent(new CustomEvent('library-updated'));
      } else hint('error', `投影导入失败：${r.msg}`);
      return;
    }
    if (lower.endsWith('.png')) {
      if (window.location.pathname.startsWith('/skin')) {
        window.dispatchEvent(new CustomEvent('skin-import-path', { detail: file }));
      } else {
        hint('info', 'PNG 皮肤或披风请到「皮肤」页面导入');
      }
      return;
    }
    hint('info', '可拖入 Mod、整合包、资源包、光影、数据包、投影或皮肤 PNG 文件');
  }

  onMount(() => {
    const saveError = (event:Event) => queueMicrotask(()=>{if(!event.defaultPrevented)hint('error','自动保存外观失败，请检查目录写入权限');});
    window.addEventListener('theme-save-error',saveError);
    const exit = onEvent<{crashed:boolean;crashReport?:string}>('game-exit', async e => {
      if (e.crashed) hint('error', e.crashReport ? '游戏崩溃，可在日志页查看崩溃报告' : '游戏异常退出');
      else hint('success', '游戏已退出');
      const g = await call<GameState>(CMD.getGameState);
      if (g.code === 200 && g.data) gameState.set(g.data);
    });
    const dark = matchMedia('(prefers-color-scheme: dark)');
    const root = document.documentElement;
    function syncScheme() {
      root.toggleAttribute('data-system-dark', dark.matches && root.dataset.uiEnabled !== 'true' && !root.dataset.uiMode);
    }
    const changes = new MutationObserver(syncScheme);
    changes.observe(root, { attributes: true, attributeFilter: ['data-ui-enabled','data-ui-mode'] });
    dark.addEventListener('change', syncScheme);
    syncScheme();
    void Promise.all([bootstrap(), loadHome()]).finally(() => {
      loading = false;
      void startUpdates();
      startGameUpdates();
    });

    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || loading) return;
      if (e.key === 'F1' && !document.querySelector('[aria-modal="true"], dialog[open], [role="alertdialog"]:not([hidden])')) {
        e.preventDefault();
        if (!e.repeat) void go('/help');
        return;
      }
      if (e.ctrlKey && !e.shiftKey && e.key.toLowerCase()==='f') {
        const target=(document.querySelector('[aria-modal="true"], dialog[open], [role="alertdialog"]:not([hidden])') ?? document).querySelector<HTMLInputElement>('input[type="search"],#resource-query');
        if(target){e.preventDefault();target.focus();target.select();}
        return;
      }
      if(e.key !== 'Escape') return;
      // WebView2 clears a nonempty native search field on the first Escape.
      if (e.target instanceof HTMLInputElement && e.target.type === 'search' && e.target.value) return;
      // 弹窗自己处理 ESC，避免同时返回上一页
      if (document.querySelector('[aria-modal="true"], dialog[open], [role="alertdialog"]:not([hidden])')) return;
      const p = window.location.pathname;
      if (p === '/' || p === '') return;
      back();
    };
    window.addEventListener('keydown', onKey);

    // Tauri 窗口拖拽导入
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        const { getCurrentWebview } = await import('@tauri-apps/api/webview');
        unlisten = await getCurrentWebview().onDragDropEvent(async (event) => {
          if (loading) return;
          const p = event.payload as { type: string; paths?: string[] };
          if (p.type !== 'drop' || !p.paths?.length) return;
          if(page.url.pathname==='/multiplayer' && page.url.searchParams.get('tab')==='server') {
            if(p.paths.length!==1){hint('info','请一次拖入一个服务器目录或文件');return;}
            window.dispatchEvent(new CustomEvent('server-drop',{detail:p.paths[0]}));
            return;
          }
          for (const file of p.paths) await handleDrop(file);
        });
      } catch {
        /* 浏览器预览环境忽略 */
      }
    })();

    return () => {
      void exit.then(off => off());
      window.removeEventListener('theme-save-error',saveError);
      changes.disconnect();
      dark.removeEventListener('change', syncScheme);
      window.removeEventListener('keydown', onKey);
      unlisten?.();
    };
  });
</script>

{#if loading}
  <div class="app-root">
    <TitleBar />
    <div class="boot-screen" role="status">正在加载启动器…</div>
  </div>
{:else}
  <div class="app-root">
    <TitleBar navigation />
    <div class="main">
      {#if isMorePage(path)}<LeftNav />{/if}
      <main class="content" id="xml-main">
        <div class="page-inner" use:navigatePane={position}>
          {@render children()}
        </div>
      </main>
    </div>
    {#if dataPack}<WorldFiles version={dataPack.version} pendingFile={dataPack.file} onDone={() => dataPack=null}/>{/if}
    <CloseGuard />
    <PackChoices />
    <Hint />
    <DownloadIndicator />
    {#if updates.latest?.available}
      <Modal open={updates.showNotice} title={`${APP_NAME} v${updates.latest.version} 可用`}
        width={500} onClose={() => (updates.showNotice = false)}>
        <div class="update-notes">{updates.latest.notes || '本次更新未附带说明。'}</div>
        <div class="update-meta">GitHub Releases · {fmtSize(updates.latest.size)}</div>
        {#snippet footer()}
          <button use:glassButton class="btn btn-secondary" onclick={() => (updates.showNotice = false)}>稍后再说</button>
          <button use:glassButton={'tinted'} class="btn btn-primary" onclick={() => {
            updates.showNotice = false;
            void go('/settings?tab=update');
          }}>前往更新</button>
        {/snippet}
      </Modal>
    {/if}
  </div>
{/if}

<style>
  .update-notes { white-space: pre-wrap; }
  .update-meta { margin-top: var(--space-md); color: var(--muted); font-size: var(--fs-label); font-variant-numeric: tabular-nums; }
  .main {
    display: flex;
    height: calc(100% - var(--title-h));
    min-height: 0;
  }
  .content {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
  }
  .page-inner {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .boot-screen {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--text-dim);
    font-size: 13px;
  }
</style>
