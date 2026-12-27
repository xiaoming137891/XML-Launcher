<script lang="ts">
  import { glassDialogs as glass } from '$lib/stores/glass';
  import type { ConfirmProps } from '$lib/glass';
  import Modal from './Modal.svelte';

  let {
    open, title, description = '', confirmLabel, cancelLabel = '取消',
    danger = false, disabled = false, onConfirm, onCancel
  }: ConfirmProps = $props();

  // Mount closed so the kit can prepare the dialog during idle time.
  function attach(node: HTMLElement, props: ConfirmProps) {
    return $glass?.mountConfirm(node, props);
  }
</script>

{#if $glass}
  <div class="confirm-host" use:attach={{open, title, description, confirmLabel, cancelLabel, danger, disabled, onConfirm, onCancel}}></div>
{:else}
  <Modal {open} {title} onClose={onCancel}>
    <p>{description}</p>
    {#snippet footer()}
      <button class="btn btn-secondary" onclick={onCancel}>{cancelLabel}</button>
      <button class={danger?'btn btn-danger':'btn btn-primary'} {disabled} onclick={onConfirm}>{confirmLabel}</button>
    {/snippet}
  </Modal>
{/if}

<style>
  .confirm-host { display: contents; }
  p { margin: 0; line-height: var(--lh-body); overflow-wrap: anywhere; }
</style>
