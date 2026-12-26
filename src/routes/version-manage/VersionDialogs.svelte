<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import Confirm from '$lib/components/Confirm.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import VersionIconPicker from '$lib/components/VersionIconPicker.svelte';
  import { call, CMD } from '$lib/api';
  import { currentVersion, hint } from '$lib/stores/app';
  import type { LocalVersion } from '$lib/types';
  import { refreshVersions, selectVersion } from '$lib/version-selection';

  let iconTarget = $state<LocalVersion | null>(null);
  let renameTarget = $state<LocalVersion | null>(null);
  let renameValue = $state('');
  let copying = $state(false);
  let includeSaves = $state(false);

  export function duplicate(version: LocalVersion) {
    copying = true;
    includeSaves = false;
    renameTarget = version;
    renameValue = version.name + ' - 副本';
  }
  let deleteTarget = $state<LocalVersion | null>(null);
  let busy = $state(false);

  export function chooseIcon(version: LocalVersion) {
    iconTarget = version;
  }

  export function rename(version: LocalVersion) {
    copying = false;
    renameTarget = version;
    renameValue = version.name;
  }

  export function remove(version: LocalVersion) {
    deleteTarget = version;
  }

  async function doRename() {
    const t = renameTarget;
    if (!t || busy) return;
    const name = renameValue.trim();
    if (!name) {
      hint('error', '名称不能为空');
      return;
    }
    busy = true;
    try {
      const r = copying
        ? await call<string>(CMD.copyVersion, {version:t.name,newName:name,includeSaves: includeSaves && !t.profile?.shared_game_dir})
        : await call<string>(CMD.renameVersion, { oldName: t.name, newName: name });
      if (r.code === 200) {
        const renamed = r.data || name;
        if ($currentVersion === t.name) await selectVersion(renamed);
        hint('success', (copying ? '已创建副本 ' : '已重命名为 ') + renamed);
        renameTarget = null;
        await refreshVersions();
      } else hint('error', (copying ? '复制失败：' : '重命名失败：') + r.msg);
    } finally {
      busy = false;
    }
  }

  async function doDelete() {
    const t = deleteTarget;
    if (!t || busy) return;
    deleteTarget = null;
    busy = true;
    try {
      const r = await call(CMD.deleteVersion, { version: t.name });
      if (r.code === 200) {
        hint('success', `已删除版本 ${t.name}`);
        await refreshVersions();
      } else hint('error', `删除失败：${r.msg}`);
    } finally {
      busy = false;
    }
  }
</script>

<VersionIconPicker version={iconTarget} onClose={() => (iconTarget = null)} onChanged={refreshVersions} />

<Modal open={renameTarget !== null} title={copying ? '复制版本' : '重命名版本'} width={450} onClose={() => { if (!busy) renameTarget = null; }}>
  {#if copying}
    {#if renameTarget?.profile?.shared_game_dir}
      <p>为「{renameTarget.name}」创建独立副本，复制版本游戏文件和启动选项。共享目录里的 Mod、配置与存档保留在原处。</p>
    {:else}
      <p>复制 {renameTarget?.name} 的游戏文件、Mod、配置和启动选项。副本不包含日志、截图或更新备份。</p>
      <label><input type="checkbox" bind:checked={includeSaves} disabled={busy}/> 同时复制存档</label>
    {/if}
  {:else}
    <p>改名后会同步更新版本目录名，已安装的 Mod 与存档不受影响。</p>
  {/if}
  <input class="input" bind:value={renameValue} placeholder="新版本名" aria-label="新版本名" disabled={busy}
    onkeydown={(e) => e.key === 'Enter' && !e.isComposing && !e.repeat && doRename()} />
  {#snippet footer()}
    <button use:glassButton class="btn btn-secondary" onclick={() => (renameTarget = null)} disabled={busy}>取消</button>
    <button use:glassButton={'tinted'} class="btn btn-primary" onclick={doRename} disabled={busy}>{busy ? '处理中…' : copying ? '创建副本' : '确认重命名'}</button>
  {/snippet}
</Modal>

<Confirm open={deleteTarget !== null} title="删除版本？"
  description={deleteTarget?.profile?.shared_game_dir
    ? `将永久删除「${deleteTarget.name}」的版本目录及其中保留的独立数据。共享游戏目录里的 Mod、配置、存档与资源包会保留。`
    : `将永久删除「${deleteTarget?.name}」的版本目录，包括其 Mod、配置、存档与资源包。`}
  confirmLabel="删除版本" disabled={busy}
  onCancel={() => (deleteTarget = null)} onConfirm={doDelete} />

<style>
  .input { width: 100%; }
  label { display: flex; align-items: center; min-height: 34px; gap: 8px; margin-bottom: 8px; cursor: pointer; }
  p { font-size: var(--fs-body); margin: 0 0 10px; }
</style>
