<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { goto } from '$app/navigation';
  import type { Snippet } from 'svelte';

  interface Props {
    title: string;
    subtitle?: string;
    showBack?: boolean;
    actions?: Snippet;
  }
  let { title, subtitle = '', showBack = true, actions }: Props = $props();

  function back() {
    if (history.length > 1) history.back();
    else goto('/');
  }
</script>

<header class="ph">
  {#if showBack}
    <button use:glassButton class="btn-icon back" title="返回" onclick={back} aria-label="返回">
      <svg width="16" height="16" viewBox="0 0 16 16">
        <path d="M10 3L5 8l5 5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" />
      </svg>
    </button>
  {/if}
  <div class="tt">
    <h1>{title}</h1>
    {#if subtitle}<p>{subtitle}</p>{/if}
  </div>
  <div class="acts">
    {#if actions}{@render actions()}{/if}
  </div>
</header>

<style>
  .ph {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: var(--panel-pad) var(--space-pane) var(--space-md);
    flex-wrap: wrap;
    flex: 0 0 auto;
  }
  .back { flex: 0 0 auto; }
  .tt { flex: 1; min-width: 0; }
  h1 { margin: 0; font-size: var(--fs-title); font-weight: 700; line-height: var(--lh-title); letter-spacing: var(--tracking-title); }
  p { margin: 3px 0 0; font-size: var(--fs-caption); line-height: var(--lh-caption); color: var(--muted); font-variant-numeric: tabular-nums; }
  .acts { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
</style>
