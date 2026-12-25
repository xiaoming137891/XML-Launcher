<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { importPack, importingPack } from '$lib/modpacks';
  import { arrowFocus } from '$lib/motion';
  import Modal from '$lib/components/Modal.svelte';
  import Loading from '$lib/components/Loading.svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import VersionList from '$lib/components/VersionList.svelte';
  import VersionDialogs from './VersionDialogs.svelte';
  import { refreshVersions, selectVersion } from '$lib/version-selection';
  import { call, CMD, fmtSize } from '$lib/api';
  import type { GameState, LocalVersion, LocalMod } from '$lib/types';
  import { versions, currentVersion, settings, gameState, hint } from '$lib/stores/app';

  let loading = $state(true);
  let query = $state('');
  let gameDir = $state('');
  let directoryError = $state('');
  let dialogs: VersionDialogs;
  let modTarget = $state<LocalVersion | null>(null);
  let mods = $state<LocalMod[]>([]);
  let modsLoading = $state(false);
  let modReq = 0;
  let deleteModTarget = $state<LocalMod | null>(null);

  const keyword = $derived(query.trim().toLowerCase());
  const filtered = $derived($versions.filter((v) => v.name.toLowerCase().includes(keyword) || v.profile?.description.toLowerCase().includes(keyword)));
  const runningName = $derived($gameState.running ? $gameState.version : '');

  onMount(async () => {
    const [g, dir] = await Promise.all([call<GameState>(CMD.getGameState), call<string>(CMD.getGameDir)]);
    if (g.code === 200 && g.data) gameState.set(g.data);
    if (dir.code === 200 && dir.data) gameDir = dir.data;
    else directoryError = dir.msg || '无法读取游戏目录，请在启动设置中检查路径。';
    await refresh();
  });

  async function refresh() {
    loading = true;
    try {
      await refreshVersions();
    } finally {
      loading = false;
    }
  }

  async function openGameDir() {
    if (!gameDir) return;
    const r = await call(CMD.openPath, { path: gameDir });
    if (r.code !== 200) hint('error', r.msg);
  }

  async function openMods(v: LocalVersion) {
    const req = ++modReq;
    modTarget = v;
    modsLoading = true;
    mods = [];
    try {
      const r = await call<LocalMod[]>(CMD.listMods, { version: v.name });
      if (req !== modReq) return;
      if (r.code === 200 && r.data) mods = r.data;
      else hint('error', `读取 Mod 失败：${r.msg}`);
    } finally {
      if (req === modReq) modsLoading = false;
    }
  }

  async function toggleMod(m: LocalMod) {
    if (!modTarget) return;
    const target = modTarget;
    const r = await call(CMD.toggleMod, { version: target.name, file: m.file, enable: !m.enabled });
    if (r.code === 200) {
      hint('success', `${m.name} 已${m.enabled ? '禁用' : '启用'}`);
      // 启用和禁用会更改 .disabled 后缀，重新读取后再执行下一次操作。
      if (modTarget === target) await openMods(target);
    } else hint('error', r.msg);
  }

  async function doDeleteMod() {
    const m = deleteModTarget;
    if (!m || !modTarget) return;
    const r = await call(CMD.deleteMod, { version: modTarget.name, file: m.file });
    if (r.code === 200) {
      hint('success', `已删除 ${m.name}`);
      mods = mods.filter((x) => x.file !== m.file);
      deleteModTarget = null;
      await refresh();
    } else hint('error', r.msg);
  }

  async function openDir(v: LocalVersion, kind: 'root' | 'mods') {
    const r = await call(
      kind === 'root' ? CMD.openVersionDir : CMD.openModsDir,
      { version: v.name }
    );
    if (r.code !== 200) hint('error', r.msg);
  }

  async function play(v: LocalVersion) {
    if (v.installing) {
      hint('info', `${v.name} 还在下载/安装中，完成后再启动`);
      return;
    }
    if (v.profile?.hidden) {
      const r = await call(CMD.saveInstanceProfile,{version:v.name,profile:{...v.profile,hidden:false}});
      if (r.code !== 200) { hint('error',r.msg);return; }
      await refreshVersions();
    }
    await selectVersion(v.name);
    goto('/');
    hint('info', `已选择 ${v.name}，点击启动游戏`);
  }
</script>

{#snippet versionActions(v: LocalVersion)}
  <button class="btn-icon" title={v.profile?.hidden ? '恢复显示并返回启动页' : '选择并返回启动页'} aria-label={v.profile?.hidden ? '恢复显示并返回启动页' : '选择并返回启动页'} onclick={() => play(v)} disabled={v.installing}>
    <NavIcon name="launch" size={14} />
  </button>
  <button class="btn-icon" title="重命名" aria-label="重命名" onclick={() => dialogs.rename(v)} disabled={v.installing || v.name === runningName}>
    <NavIcon name="edit" size={14} />
  </button>
  <button class="btn-icon" title="Mod 管理" aria-label="Mod 管理" onclick={() => openMods(v)}>
    <NavIcon name="mod" size={15} />
  </button>
  <button class="btn-icon" title="打开版本目录" aria-label="打开版本目录" onclick={() => openDir(v, 'root')}>
    <NavIcon name="folder" size={15} />
  </button>
  <button class="btn-icon" title="版本设置" aria-label="版本设置" onclick={async () => {
    await selectVersion(v.name);
    goto('/version-setup');
  }}>
    <NavIcon name="settings" size={16} />
  </button>
  <button class="btn-icon remove" title="删除版本" aria-label="删除版本" onclick={() => dialogs.remove(v)} disabled={v.installing || v.name === runningName}>
    <NavIcon name="delete" size={14} />
  </button>
{/snippet}

<div class="pcl-split">
  <aside aria-label="版本管理" class="pcl-sidebar folders" use:arrowFocus={'vertical'}>
    <div class="pcl-section">文件夹列表</div>
    <button class="pcl-nav-item active location" onclick={openGameDir} title={gameDir ? `打开 ${gameDir}` : directoryError || '正在读取游戏目录'} disabled={!gameDir}>
      <span class="folder-text">
        <span class="truncate">{$settings?.game_dir ? '自定义游戏文件夹' : '当前文件夹'}</span>
        <span class="truncate path">{gameDir || (directoryError ? '读取失败' : '读取游戏目录…')}</span>
      </span>
      <NavIcon name="folder" size={15} />
    </button>
    <div class="pcl-section">添加或导入</div>
    <button class="pcl-nav-item" onclick={() => goto('/settings?tab=launch')}>
      <NavIcon name="settings" size={16} />管理游戏目录
    </button>
    <button class="pcl-nav-item" onclick={() => goto('/download')}>
      <NavIcon name="download" size={16} />安装新版本
    </button>
    <button class="pcl-nav-item" onclick={() => importPack()} disabled={$importingPack}>
      <NavIcon name="pack" size={16} />{$importingPack ? '正在导入…' : '导入整合包'}
    </button>
    <div class="pcl-section">版本列表</div>
    <button class="pcl-nav-item" onclick={refresh} disabled={loading}>
      <NavIcon name="refresh" size={16} />刷新
    </button>
    <label class="search">
      <NavIcon name="search" size={14} />
      <input class="input" type="search" placeholder="搜索版本名称" aria-label="搜索版本名称" bind:value={query} />
    </label>
  </aside>

  <section class="pcl-pane" aria-label="本地版本" aria-busy={loading}>
    {#if directoryError}<div class="danger-text" role="alert">{directoryError}</div>{/if}
    {#if loading}
      <div class="centered">
        <MyCard><Loading inline text="正在获取版本列表" /></MyCard>
      </div>
    {:else if !filtered.length}
      <div class="centered">
        <MyCard>
          <div class="empty">
            <h2>{keyword ? '没有匹配的版本' : '无可用版本'}</h2>
            {#if keyword}
              <p>请尝试其他版本名称。</p>
              <button class="btn btn-secondary" onclick={() => (query = '')}>清空搜索</button>
            {:else}
              <p>未找到任何版本的游戏，请先下载游戏。<br />如果已安装游戏，可以在左侧选择“管理游戏目录”。</p>
              <button class="btn btn-primary" onclick={() => goto('/download')}>下载游戏</button>
            {/if}
          </div>
        </MyCard>
      </div>
    {:else}
      <VersionList
        versions={filtered}
        selected={$currentVersion}
        onSelect={(v) => selectVersion(v.name)}
        onLaunch={play}
        onChangeIcon={(v) => dialogs.chooseIcon(v)}
        actions={versionActions}
      />
    {/if}
  </section>
</div>

<VersionDialogs bind:this={dialogs} />
<!-- Mod 管理 -->
<Modal open={modTarget !== null} title={`${modTarget?.name ?? ''} · Mod 管理`} width={620} onClose={() => (modTarget = null)}>
  {#if modsLoading}
    <Loading text="读取 mods 目录…" inline={false} />
  {:else if mods.length === 0}
    <div class="empty">
      <p>mods 目录为空</p>
      <button class="btn btn-secondary btn-sm" onclick={() => modTarget && openDir(modTarget, 'mods')}>打开目录</button>
    </div>
  {:else}
    <div class="mlist">
      {#each mods as m (m.file)}
        <div class="mrow" class:broken={m.broken}>
          <input
            type="checkbox"
            checked={m.enabled}
            onchange={() => toggleMod(m)}
            aria-label={`启用 ${m.name}`}
          />
          <div class="mmain">
            <div class="mname truncate">{m.name}</div>
            <div class="mfile truncate">{m.file}</div>
          </div>
          <span class="chip">{fmtSize(m.size)}</span>
          {#if m.broken}<span class="chip bad">文件损坏</span>{/if}
          {#if !m.enabled}<span class="chip">已禁用</span>{/if}
          <button class="btn btn-danger btn-sm" aria-label={`删除 ${m.name}`} onclick={() => (deleteModTarget = m)}>删除</button>
        </div>
      {/each}
    </div>
  {/if}
  {#snippet footer()}
    <button class="btn btn-secondary" onclick={() => (modTarget = null)}>关闭</button>
  {/snippet}
</Modal>

<!-- 删除 Mod 二次确认 -->
<Modal open={deleteModTarget !== null} title="删除 Mod" width={420} onClose={() => (deleteModTarget = null)}>
  <p class="danger-text">确认删除 <b>{deleteModTarget?.name}</b>（{deleteModTarget?.file}）？此操作不可恢复。</p>
  {#snippet footer()}
    <button class="btn btn-secondary" onclick={() => (deleteModTarget = null)}>取消</button>
    <button class="btn btn-danger" onclick={doDeleteMod}>确认删除</button>
  {/snippet}
</Modal>

<style>
  .folders .pcl-nav-item {
    min-height: 34px;
    font-size: min(var(--fs-body), 16px);
    padding: var(--space-xs) var(--space-sm) var(--space-xs) var(--space-md);
    gap: 6px;
  }
  .folders .location { min-height: 44px; text-align: left; }
  .folder-text { display: flex; flex: 1; min-width: 0; flex-direction: column; gap: 1px; }
  .path { font-size: 12px; color: var(--text-dim); }
  .search { display: flex; position: relative; align-items: center; margin: 10px var(--space-sm); color: var(--text-dim); }
  .search :global(svg) { position: absolute; left: 10px; pointer-events: none; }
  .search input { width: 100%; padding-left: 29px; font-size: var(--fs-caption); }
  .remove:hover:not(:disabled) { color: var(--err); }
  .centered { margin: auto; max-width: 100%; }
  .chip { font-variant-numeric: tabular-nums; font-size: var(--fs-caption); color: var(--text-dim); }
  .chip.bad { color: var(--err); }
  .empty { display: flex; flex-direction: column; align-items: center; gap: 12px; padding: 4px; color: var(--text); font-size: 13px; }
  .empty h2 { width: 100%; text-align: center; font-size: var(--fs-title); font-weight: 600; letter-spacing: var(--tracking-title); line-height: var(--lh-title); margin: 0; padding-bottom: 9px; border-bottom: 2px solid var(--primary); }
  .empty p { margin: 0 10px; line-height: 1.8; }
  .empty .btn { min-width: 140px; height: 35px; }
  .mlist { max-height: 52vh; overflow: auto; }
  .mrow { display: flex; align-items: center; gap: 10px; padding: 5px 10px; border-radius: 6px; }
  .mrow:hover, .mrow:focus-within { background: var(--pcl-hover); }
  .mrow.broken { color: var(--err); }
  .mmain { flex: 1; min-width: 0; }
  .mname { font-size: 14px; }
  .mfile { font-size: 12px; color: var(--text-dim); }
  .danger-text { color: var(--err); overflow-wrap: anywhere; font-size: 13px; margin: 0; }
</style>
