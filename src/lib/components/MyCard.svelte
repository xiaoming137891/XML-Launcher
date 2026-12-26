<script lang="ts">
  import NavIcon from './NavIcon.svelte';
  import { foldLayout, surface } from '$lib/motion';
  import type { Snippet } from 'svelte';

  interface Props {
    title?: string;
    subtitle?: string;
    collapsed?: boolean;
    collapsible?: boolean;
    padded?: boolean;
    children?: Snippet;
    actions?: Snippet;
  }
  let {
    title = '',
    subtitle = '',
    collapsed = $bindable(false),
    collapsible = false,
    padded = true,
    children,
    actions
  }: Props = $props();
</script>

{#snippet heading()}
  <span class="titles">
    {#if title}<span class="t">{title}</span>{/if}
    {#if subtitle}<span class="s">{subtitle}</span>{/if}
  </span>
{/snippet}

<section class="my-card" class:fold-panel={collapsible} class:collapsed use:foldLayout={collapsible ? collapsed : null}>
  {#if title || actions}
    <header class="head">
      {#if collapsible}
        <button class="title-wrap" type="button" onclick={() => (collapsed = !collapsed)} aria-expanded={!collapsed}>
          {@render heading()}
          <span class="chev" class:open={!collapsed}><NavIcon name="chevron" size={10} /></span>
        </button>
      {:else}
        <div class="title-wrap">{@render heading()}</div>
      {/if}
      {#if actions}<div class="acts">{@render actions()}</div>{/if}
    </header>
  {/if}
  {#if !collapsed}
    <div class="body fold-body" class:padded transition:surface={'fold'}>{#if children}{@render children()}{/if}</div>
  {/if}
</section>

<style>
  .my-card {
    flex: none;
    min-width: 0;
    background: var(--panel-fill);
    border-radius: var(--radius);
    box-shadow: var(--panel-shadow);
  }
  .head, .title-wrap, .acts { display: flex; align-items: center; }
  .title-wrap {
    flex: 1;
    min-width: 0;
    min-height: calc(var(--row-height) - 6px);
    gap: 10px;
    padding: var(--space-sm) var(--panel-pad);
    --press-scale: .993;
    text-align: left;
    border-radius: var(--radius);
  }
  button.title-wrap:hover { color: var(--primary); }
  .titles { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .t { font-size: var(--fs-heading); line-height: var(--lh-heading); font-weight: 600; font-variant-numeric: tabular-nums; }
  .s { font-size: var(--fs-caption); color: var(--muted); line-height: var(--lh-caption); }
  .chev { margin-left: auto; color: var(--muted); transition: transform var(--dur-reveal) var(--spring-ui); }
  .chev.open { transform: rotate(180deg); }
  .acts { max-width: 75%; gap: 8px; flex-wrap: wrap; margin: 5px 12px 5px 0; }
  .body.padded { padding: var(--panel-pad); }
  .head + .body.padded { padding-top: 2px; }
</style>
