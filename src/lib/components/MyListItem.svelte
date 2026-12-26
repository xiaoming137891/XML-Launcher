<script lang="ts">
  import type { Snippet } from 'svelte';
  import NavIcon from './NavIcon.svelte';

  interface Props {
    icon?: string;
    title: string;
    subtitle?: string;
    active?: boolean;
    disabled?: boolean;
    onclick?: () => void;
    trailing?: Snippet;
  }
  let { icon = '', title, subtitle = '', active = false, disabled = false, onclick, trailing }: Props =
    $props();
</script>

<button
  type="button"
  class="my-li"
  class:active
  class:disabled
  {disabled}
  {onclick}
>
  <span class="icon" aria-hidden="true">
    {#if icon}<NavIcon name={icon} size={18} />{/if}
  </span>
  <span class="text">
    <span class="t truncate">{title}</span>
    {#if subtitle}<span class="s truncate">{subtitle}</span>{/if}
  </span>
  {#if trailing}<span class="trailing">{@render trailing()}</span>{/if}
</button>

<style>
  .my-li {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    min-height: var(--row-height);
    padding: 6px var(--panel-pad);
    border-radius: 6px;
    text-align: left;
    color: var(--text-dim);
    --press-scale: .992;
    font-variant-numeric: tabular-nums;
  }
  .my-li:hover:not(.disabled) { background: var(--pcl-hover); color: var(--text); }
  .my-li.active { background: var(--pcl-active); color: var(--selected); }
  .my-li.disabled { opacity: 0.45; cursor: not-allowed; }
  .icon {
    width: 18px;
    height: 18px;
    flex: 0 0 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    text-align: center;
  }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .t { font-size: var(--fs-label); line-height: var(--lh-heading); }
  .s { font-size: var(--fs-caption); line-height: var(--lh-caption); color: var(--muted); }
  .trailing { flex: 0 0 auto; display: flex; align-items: center; gap: 6px; }
</style>
