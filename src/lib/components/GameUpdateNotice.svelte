<script lang="ts">
  import { goto } from '$app/navigation';
  import { versions } from '$lib/stores/account';
  import { gameChannels, gameDownloadUrl, gameNotices, dismissGameReminder } from '$lib/gameUpdates';
  import { surface } from '$lib/motion';
  import NavIcon from './NavIcon.svelte';

  const available = $derived(gameChannels.flatMap(({ key, label }) => {
    const id = $gameNotices[key];
    if (!id || $versions.some((v) => v.game_version === id || v.name === id)) return [];
    return [{ key, label, id }];
  }));
</script>

{#if available.length}
  <div class="news" aria-live="polite" aria-atomic="true" transition:surface={'fold'}>
    <strong>Minecraft 有新版本</strong>
    {#each available as item (item.key)}
      <button class="btn btn-text" onclick={async () => {
        await goto(gameDownloadUrl(item.id));
        dismissGameReminder(item.key);
      }}>查看{item.label} {item.id}</button>
    {/each}
    <button class="btn-icon" aria-label="关闭游戏更新提醒" title="关闭游戏更新提醒" onclick={(event) => {
      const header = event.currentTarget.closest('header');
      if (event.detail === 0) header?.querySelector('button')?.focus({ preventScroll: true });
      dismissGameReminder();
    }}>
      <NavIcon name="close" size={12} />
    </button>
  </div>
{/if}

<style>
  .news {
    display: flex;
    flex: 1 0 100%;
    min-width: 0;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-xs) var(--space-sm);
    padding: var(--space-xs) var(--space-sm) var(--space-xs) var(--space-lg);
    background: var(--content-solid);
    color: var(--text);
    border-radius: var(--radius);
    box-shadow: var(--shadow-1);
    font-size: var(--fs-label);
    line-height: var(--lh-body);
  }
  .news strong { font-weight: 600; }
  .news .btn { font-size: inherit; white-space: normal; overflow-wrap: anywhere; }
  .news .btn-icon { margin-left: auto; }
  @media (prefers-contrast: more), (forced-colors: active) {
    .news { outline: 1px solid currentColor; outline-offset: -1px; }
  }
</style>
