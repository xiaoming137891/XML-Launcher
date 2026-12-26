<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import Modal from './Modal.svelte';
  import VersionIcon from './VersionIcon.svelte';
  import { open } from '@tauri-apps/plugin-dialog';
  import { call, CMD } from '$lib/api';
  import type { LocalVersion } from '$lib/types';
  import { hint } from '$lib/stores/app';
  import { versionSubtitle } from '$lib/version-utils';

  interface Props {
    version: LocalVersion | null;
    onClose: () => void;
    onChanged?: () => void | Promise<void>;
  }

  let { version, onClose, onChanged }: Props = $props();
  let busy = $state(false);

  async function apply(path: string | null) {
    if (!version || busy) return;
    busy = true;
    try {
      const r = await call(CMD.setVersionIcon, { version: version.name, path });
      if (r.code !== 200) {
        hint('error', `图标更新失败：${r.msg}`);
        return;
      }
      hint('success', path ? '版本图标已更新' : '已恢复默认版本图标');
      await onChanged?.();
      onClose();
    } finally {
      busy = false;
    }
  }

  async function choose() {
    if (!version || busy) return;
    try {
      const picked = await open({
        multiple: false,
        directory: false,
        title: '选择版本图标',
        filters: [{ name: '图片', extensions: ['png', 'jpg', 'jpeg', 'webp', 'gif'] }]
      });
      if (typeof picked === 'string') await apply(picked);
    } catch (e) {
      hint('error', `打开文件选择器失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }
</script>

<Modal open={version !== null} title="版本图标" width={470} {onClose}>
  {#if version}
    <div class="icon-preview">
      <VersionIcon loader={version.loader} kind={version.kind} icon={version.icon} size={58} />
      <div class="icon-meta">
        <div class="icon-name">{version.name}</div>
        <div class="icon-sub">{versionSubtitle(version)}</div>
        <div class="icon-tip">
          恢复默认后优先使用版本自带的 PCL 图标，其余版本按加载器和版本类型显示。
        </div>
      </div>
    </div>
    <div class="fmt">支持 PNG / JPG / WebP / GIF，建议使用正方形图片，最大 8 MB。</div>
  {:else}
    <div class="icon-tip">未选择版本</div>
  {/if}
  {#snippet footer()}
    <span class="foot-note">修改后立即生效</span>
    <button class="btn btn-text" onclick={() => apply(null)} disabled={busy || !version}>恢复默认</button>
    <button use:glassButton class="btn btn-secondary" onclick={onClose} disabled={busy}>取消</button>
    <button use:glassButton={'tinted'} class="btn btn-primary" onclick={choose} disabled={busy || !version}>
      {busy ? '处理中…' : '选择图片'}
    </button>
  {/snippet}
</Modal>

<style>
  .icon-preview {
    display: flex;
    gap: 16px;
    align-items: center;
    padding: 4px 0 10px;
  }
  .icon-meta {
    flex: 1;
    min-width: 0;
  }
  .icon-name {
    font-size: 16px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .icon-sub {
    font-size: 12px;
    color: var(--text-dim);
    margin-top: 5px;
  }
  .icon-tip {
    font-size: 12px;
    line-height: 1.7;
    color: var(--text-dim);
    margin-top: 10px;
  }
  .fmt {
    padding: 10px 12px;
    border-radius: 4px;
    background: var(--pcl-hover);
    color: var(--text-dim);
    font-size: 11.5px;
  }
  .foot-note {
    margin-right: auto;
    align-self: center;
    color: var(--text-dim);
    font-size: 11.5px;
  }
</style>
