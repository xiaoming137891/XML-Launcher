<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { get } from 'svelte/store';
  import { call, CMD } from '$lib/api';
  import { slideSwitch } from '$lib/fluid-controls';
  import { currentVersion, progressHint, finishProgressHint } from '$lib/stores/app';
  import { refreshVersions, selectVersion } from '$lib/version-selection';
  import type { LocalVersion, LoaderVersion } from '$lib/types';
  import Modal from '$lib/components/Modal.svelte';

  let { target, disabled }: { target: LocalVersion; disabled: boolean } = $props();
  const kinds = [['vanilla', '原版'], ['fabric', 'Fabric'], ['quilt', 'Quilt'], ['forge', 'Forge'], ['neoforge', 'NeoForge']];
  let open = $state(false);
  let busy = $state(false);
  let kind = $state('vanilla');
  let versions = $state<LoaderVersion[]>([]);
  let release = $state('');
  let name = $state('');
  let error = $state('');
  let pending = $state(false);
  let mods = $state(false);
  let worlds = $state(false);
  const shared = $derived(target.profile?.shared_game_dir ?? false);
  let request = 0;

  async function choose(next: string) {
    const id = ++request;
    kind = next;
    mods = !shared && next === target.loader && next !== 'vanilla';
    versions = [];
    error = '';
    release = '';
    pending = next !== 'vanilla';
    if (!pending) return;
    const res = await call<LoaderVersion[]>(CMD.fetchLoaderVersions, { loader: next, mcVersion: target.game_version });
    if (id !== request) return;
    pending = false;
    if (res.code !== 200 || !res.data?.length) {
      error = res.code !== 200 ? res.msg : '没有与此游戏版本匹配的文件，请选择其他加载器。';
      return;
    }
    versions = res.data;
    release = versions.find(v => v.stable)?.version ?? versions[0].version;
  }

  async function create() {
    if (disabled || busy || pending || !name.trim() || (kind !== 'vanilla' && !release)) return;
    const source = target.name;
    const args = { version: source, name: name.trim(), loader: kind, loaderVersion: release, mods: mods && !shared, worlds: worlds && !shared };
    const id = progressHint('正在为 ' + source + ' 创建独立副本…');
    busy = true;
    open = false;
    try {
      const result = await call<string>(CMD.migrateLoader, args);
      if (result.code !== 200 || !result.data) {
        finishProgressHint(id, result.code === 499 ? 'info' : 'error', '未创建副本。' + result.msg);
        return;
      }
      finishProgressHint(id, 'success', '已创建 ' + result.data + '，原版文件已保留');
      await refreshVersions();
      if (get(currentVersion) === source) await selectVersion(result.data);
    } finally { busy = false; }
  }
</script>

<button use:glassButton class="btn btn-secondary" disabled={disabled || busy} onclick={() => {
  name = target.name.slice(0, 70) + ' 副本';
  worlds = false;
  open = true;
  void choose(kinds.some(([k]) => k === target.loader) ? target.loader : 'vanilla');
}}>{busy ? '正在创建副本…' : '更换加载器'}</button>

<Modal {open} title="更换加载器并新建副本" width={510} onClose={() => { open = false; request++; }}>
  <div class="fields">
    {#if shared}
      <p>副本使用 Minecraft {target.game_version}，在独立目录中运行。共享目录里的资源包、光影、Mod 与存档保留在原处。</p>
    {:else}
      <p>保留 {target.name} 原文件。副本使用 Minecraft {target.game_version}，复制 ZIP 资源包和光影，首次启动时补齐游戏资源。</p>
    {/if}
    <label>副本名称<input class="input" maxlength="80" bind:value={name} /></label>
    <label>加载器<select class="select" value={kind} onchange={e => choose(e.currentTarget.value)}>
      {#each kinds as [id, label]}<option value={id}>{label}</option>{/each}
    </select></label>
    {#if pending}
      <p role="status">正在读取兼容版本…</p>
    {:else if error}
      <p role="alert">{error} <button class="btn btn-text" onclick={() => choose(kind)}>重新读取</button></p>
    {:else if versions.length}
      <label>加载器版本<select class="select" bind:value={release}>
        {#each versions as v}<option value={v.version}>{v.version}{v.stable ? '' : ' · 测试版'}</option>{/each}
      </select></label>
    {/if}
    {#if !shared}
      {#if kind === target.loader && kind !== 'vanilla'}
        <label class="toggle"><input type="checkbox" role="switch" use:slideSwitch bind:checked={mods} />复制 Mod 和常见配置</label>
      {:else if target.mods}
        <p>切换加载器类型后，需要重新安装兼容的 Mod。</p>
      {/if}
      <label class="toggle"><input type="checkbox" role="switch" use:slideSwitch bind:checked={worlds} />复制存档</label>
      {#if worlds}<p>打开副本里的存档前，请先确认所需的 Mod 均已安装。</p>{/if}
    {/if}
  </div>
  {#snippet footer()}
    <button use:glassButton class="btn btn-secondary" onclick={() => { open = false; request++; }}>取消</button>
    <button use:glassButton={'tinted'} class="btn btn-primary" disabled={disabled || busy || pending || !name.trim() || (kind !== 'vanilla' && !release)} onclick={create}>创建副本</button>
  {/snippet}
</Modal>

<style>
  .fields, label { display: grid; min-width: 0; gap: var(--space-sm); }
  .toggle { display: flex; align-items: center; cursor: pointer; min-height: 34px; }
  p { margin: 0; font-size: var(--fs-label); color: var(--muted); overflow-wrap: anywhere; }
  [role="alert"] { color: var(--err); }
</style>
