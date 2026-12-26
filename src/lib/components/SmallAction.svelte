<script lang="ts">
  import { glass } from '$lib/stores/glass';
  import type { ActionProps } from '$lib/glass';
  import NavIcon from './NavIcon.svelte';

  let { label, icon, slot, disabled, onclick }: ActionProps = $props();

  function attach(node: HTMLElement, props: ActionProps) {
    return $glass?.mountAction(node, props);
  }
</script>

{#if $glass}
  <div class="small-action" use:attach={{ label, icon, slot, disabled, onclick }}></div>
{:else}
  <button type="button" class="small-action btn btn-secondary btn-sm" {disabled} {onclick}>
    {#if icon}<span data-icon-slot={slot}><NavIcon name={icon} size={14} /></span>{/if}
    {label}
  </button>
{/if}

<style>
  .small-action { flex: none; max-width: 100%; }
  button.small-action { min-height: 32px; }
</style>
