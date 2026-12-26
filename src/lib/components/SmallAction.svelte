<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import NavIcon from './NavIcon.svelte';

  let { label, icon, slot, disabled, onclick }: {
    label: string;
    icon?: string;
    slot?: string;
    disabled?: boolean;
    onclick(): void;
  } = $props();
</script>

<button use:glassButton type="button" class="small-action btn btn-secondary btn-sm" {disabled} {onclick}>
  {#if icon}<span data-icon-slot={slot}><NavIcon name={icon} size={14} /></span>{/if}
  {label}
</button>

<style>
  .small-action { flex: none; max-width: 100%; min-height: 32px; }
</style>
