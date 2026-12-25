<script lang="ts">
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
        ? await call<string>(CMD.copyVersion, {version:t.name,newName:name,includeSaves})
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
    busy = true;
    try {
      const r = await call(CMD.deleteVersion, { version: t.name });
      if (r.code === 200) {
        hint('success', `已删除版本 ${t.name}`);
        deleteTarget = null;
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
    <p>复制 {renameTarget?.name} 的游戏文件、Mod、配置和启动选项。副本不包含日志、截图或更新备份。</p>
    <label><input type="checkbox" bind:checked={includeSaves} disabled={busy}/> 同时复制存档</label>
  {:else}
    <p>改名后会同步更新版本目录名，已安装的 Mod 与存档不受影响。</p>
  {/if}
  <input class="input" bind:value={renameValue} placeholder="新版本名" aria-label="新版本名" disabled={busy}
    onkeydown={(e) => e.key === 'Enter' && !e.isComposing && !e.repeat && doRename()} />
  {#snippet footer()}
    <button class="btn btn-secondary" onclick={() => (renameTarget = null)} disabled={busy}>取消</button>
    <button class="btn btn-primary" onclick={doRename} disabled={busy}>{busy ? '处理中…' : copying ? '创建副本' : '确认重命名'}</button>
  {/snippet}
</Modal>

<Modal open={deleteTarget !== null} title="删除版本" width={440} onClose={() => { if (!busy) deleteTarget = null; }}>
  <p class="danger-text">
    将永久删除版本 <b>{deleteTarget?.name}</b> 的整个目录，包括其中的 Mod、配置、存档与资源包。此操作不可恢复。
  </p>
  {#snippet footer()}
    <button class="btn btn-secondary" onclick={() => (deleteTarget = null)} disabled={busy}>取消</button>
    <button class="btn btn-danger" onclick={doDelete} disabled={busy}>确认删除</button>
  {/snippet}
</Modal>

<style>
  .input { width: 100%; }
  label { display: flex; align-items: center; min-height: 34px; gap: 8px; margin-bottom: 8px; cursor: pointer; }
  p { font-size: var(--fs-body); margin: 0 0 10px; }
  .danger-text { color: var(--err); overflow-wrap: anywhere; margin: 0; }
</style>
