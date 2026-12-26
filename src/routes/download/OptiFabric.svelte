<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { open } from '@tauri-apps/plugin-dialog';
  import { onDestroy } from 'svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { call, CMD } from '$lib/api';
  import { slideSwitch } from '$lib/fluid-controls';
  import { foldLayout, surface } from '$lib/motion';
  import { hint } from '$lib/stores/hint';
  import type { ProjectVersion } from '$lib/types';

  let { mc, busy, choice = $bindable() }: {
    mc: string;
    busy: boolean;
    choice: { fileId: string; optifine: string } | undefined;
  } = $props();
  let files = $state<ProjectVersion[]>([]);
  let loading = $state(false);
  let error = $state('');
  let request = 0;
  onDestroy(() => { request++; });
  const fileName = $derived(choice?.optifine.split(/[\\/]/).pop());

  async function load() {
    const id = ++request;
    loading = true;
    error = '';
    files = [];
    const r = await call<ProjectVersion[]>(CMD.getCurseforgeVersions, {
      projectId: '322385', gameVersion: mc, loader: 'fabric'
    });
    if (id !== request || !choice) return;
    loading = false;
    files = (r.data ?? []).filter(f => f.game_versions.includes(mc) && f.loaders.includes('fabric') &&
      f.download_url.startsWith('https://') && f.sha1 && /^optifabric-.+\.jar$/i.test(f.filename));
    if (!files.length) {
      error = r.code === 200 ? '未找到适用于 ' + mc + ' 的 OptiFabric。可关闭此项继续安装 Fabric。' : r.msg;
    } else {
      choice.fileId = (files.find(f => f.version_type === 'release') ?? files[0]).id;
    }
  }

  function toggle(on: boolean) {
    request++;
    choice = on ? { fileId: '', optifine: '' } : undefined;
    if (on) void load();
  }

  async function pick() {
    const id = request;
    try {
      const file = await open({ multiple: false, title: '选择 OptiFine 官方安装器', filters: [{ name: 'OptiFine', extensions: ['jar'] }] });
      if (!file || !choice || id !== request) return;
      const name = file.split(/[\\/]/).pop() || '';
      if (!name.replace(/^preview_/, '').startsWith('OptiFine_' + mc + '_') || !name.endsWith('.jar')) {
        hint('error', '请选择文件名中包含 OptiFine_' + mc + '_ 的官方 JAR');
        return;
      }
      choice.optifine = file;
    } catch (e) { hint('error', '无法选择文件，' + String(e)); }
  }
</script>

<div class="card bridge fold-panel" use:foldLayout={!choice}>
  <label>
    <input type="checkbox" role="switch" use:slideSwitch checked={!!choice} disabled={busy}
      onchange={e => toggle(e.currentTarget.checked)} />
    同时安装 OptiFabric
  </label>
  {#if choice}
    <div class="options fold-body" transition:surface={'fold'}>
      {#if loading}
        <span role="status">正在查询适用于 {mc} 的版本…</span>
      {:else if error}
        <span role="alert">{error}</span>
        <button class="btn btn-text" onclick={load}>重试</button>
      {:else}
        <label>OptiFabric 版本
          <select class="input" bind:value={choice.fileId} disabled={busy}>
            {#each files as file (file.id)}
              <option value={file.id}>{file.filename}{file.version_type === 'release' ? '' : ' · 测试版'}</option>
            {/each}
          </select>
        </label>
        <p>OptiFabric 还需要 OptiFine。请选择适用于 {mc} 的官方 JAR，或在启动前自行放入 mods。不要与 Sodium 同时启用。</p>
        <div class="actions">
          <button use:glassButton class="btn btn-secondary" disabled={busy} onclick={pick}>{fileName ? '重新选择' : '选择 OptiFine 文件'}</button>
          <button class="btn btn-text" onclick={() => openUrl('https://optifine.net/downloads').catch(() => hint('error', '请用浏览器打开 OptiFine 官网'))}>前往官网</button>
          {#if fileName}
            <span>{fileName}</span>
            <button class="btn btn-text" disabled={busy} onclick={() => { if (choice) choice.optifine = ''; }}>清除选择</button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .bridge { padding: var(--space-sm) var(--space-lg); }
  label, .actions { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-sm); }
  label { min-height: 34px; cursor: pointer; }
  .options { display: grid; gap: var(--space-sm); justify-items: start; min-width: 0; padding-block: var(--space-xs); }
  p, span { font-size: var(--fs-label); color: var(--text-dim); margin: 0; overflow-wrap: anywhere; }
  select { max-width: 100%; width: auto; }
</style>
