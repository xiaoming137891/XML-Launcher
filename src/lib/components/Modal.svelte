<script lang="ts">
  import type { Snippet } from 'svelte';
  import { sheetDrag } from '$lib/fluid-controls';
  import { surface } from '$lib/motion';
  import NavIcon from './NavIcon.svelte';

  interface Props {
    open: boolean;
    title: string;
    width?: number;
    onClose: () => void;
    children?: Snippet;
    footer?: Snippet;
  }
  let { open, title, width = 420, onClose, children, footer }: Props = $props();

  let dialog = $state<HTMLDivElement>();

  // 弹窗不能被页面侧栏、玻璃效果或滚动容器裁剪。
  function overlay(node: HTMLElement) {
    const root = node.closest('.app-root');
    root?.appendChild(node);
    return { destroy() { node.remove(); } };
  }

  const focusable = 'button:enabled, a[href], input:enabled, select:enabled, textarea:enabled, [tabindex="0"], summary';

  function topDialog() {
    const dialogs = document.querySelectorAll<HTMLElement>('[aria-modal="true"]');
    return dialogs[dialogs.length - 1];
  }

  // Focus belongs to the logical open state, even if a previous outro is running.
  $effect(() => {
    const panel = dialog;
    if (!open || !panel) return;
    const trigger = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const mask = panel.closest<HTMLElement>('.mask');
    if (mask && mask !== mask.parentElement?.lastElementChild) mask.parentElement?.appendChild(mask);
    panel.setAttribute('aria-modal', 'true');
    if (trigger && trigger !== document.body && !panel.contains(trigger) && !panel.style.transformOrigin) {
      const box = trigger.getBoundingClientRect();
      // The unscaled carrier also works during an interrupted sheet gesture.
      const carrier = panel.parentElement!.getBoundingClientRect();
      const x = box.left + box.width / 2 - carrier.left;
      const y = box.top + box.height / 2 - carrier.top;
      panel.style.transformOrigin = `${x}px ${y}px`;
    }
    (panel.querySelector<HTMLElement>('.head button') ?? panel).focus({ preventScroll: true });
    return () => {
      const wasTop = topDialog() === panel;
      panel.removeAttribute('aria-modal');
      if (!wasTop) return;
      const parent = topDialog();
      if (trigger?.isConnected && (!parent || parent.contains(trigger))) {
        trigger.focus({ preventScroll: true });
      } else {
        parent?.focus({ preventScroll: true });
      }
    };
  });

  function onKey(e: KeyboardEvent) {
    if (!open || !dialog || e.defaultPrevented || e.isComposing || topDialog() !== dialog) return;
    if (e.key === 'Escape') {
      e.stopPropagation();
      e.preventDefault();
      onClose();
    } else if (e.key === 'Tab') {
      const stops = Array.from(dialog.querySelectorAll<HTMLElement>(focusable))
        .filter((el) => el.tabIndex >= 0 && !el.closest('[inert]') && el.getClientRects().length);
      const first = stops[0] ?? dialog;
      const last = stops[stops.length - 1] ?? dialog;
      if (document.activeElement === (e.shiftKey ? first : last) ||
          !stops.includes(document.activeElement as HTMLElement)) {
        e.preventDefault();
        (e.shiftKey ? last : first).focus();
      }
    }
  }
</script>

<svelte:window onkeydown={onKey} />

{#if open}
  <div class="mask" use:overlay transition:surface={'scrim'} onclick={onClose} role="presentation">
    <div class="sheet-carrier" role="presentation" onclick={(event) => event.stopPropagation()}>
    <div
      class="dialog floating-surface"
      bind:this={dialog}
      style={`width:${width}px`}
      transition:surface={'dialog'}
      onclick={(e) => e.stopPropagation()}
      onkeydown={onKey}
      role="dialog"
      aria-modal="true"
      aria-label={title}
      tabindex="-1"
    >
      <div class="head" use:sheetDrag={() => onClose()}>
        <span class="truncate" title={title}>{title}</span>
        <button class="btn-icon" type="button" onclick={onClose} aria-label="关闭">
          <NavIcon name="close" size={13} />
        </button>
      </div>
      <div class="body">{#if children}{@render children()}{/if}</div>
      {#if footer}<div class="foot">{@render footer()}</div>{/if}
    </div>
    </div>
  </div>
{/if}

<style>
  .mask {
    position: fixed;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 9000;
    background: var(--scrim);
  }
  .mask:global([inert]) { pointer-events: none; }
  .sheet-carrier { display: flex; min-height: 0; max-width: 100%; }
  .dialog {
    color: var(--text);
    font-variant-numeric: tabular-nums;
    max-width: calc(100vw - 50px);
    max-height: calc(100vh - 50px);
    display: flex;
    flex-direction: column;
    padding: 21px 22px 23px;
  }
  .head {
    touch-action: none;
    position: relative;
    user-select: none;
    cursor: grab;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-md);
    padding: 0 0 9px 7px;
    font-size: var(--fs-title);
    font-weight: 600;
    line-height: var(--lh-title);
    letter-spacing: var(--tracking-title);
    color: var(--text);
  }
  .head::before {
    content:''; position:absolute; top:-13px; left:calc(50% - 18px); width:36px; height:4px;
    background:color-mix(in srgb, var(--muted) 44%, transparent); border-radius:99px;
  }
  .head:global(.grabbing) {cursor:grabbing;}
  .head button { flex: none; }
  .body {
    margin-top: 13px;
    padding: 1px 7px;
    overflow: auto;
    overflow-wrap: anywhere;
    overscroll-behavior: contain;
    scroll-padding-block: 8px;
    font-size: var(--fs-body);
    line-height: var(--lh-body);
    user-select: text;
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-md);
    padding: 17px 8px 0;
  }
</style>
