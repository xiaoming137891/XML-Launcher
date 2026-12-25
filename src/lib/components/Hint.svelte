<script lang="ts">
  import { tick } from 'svelte';
  import { hints, dismissHint, hint, type HintItem } from '$lib/stores/hint';
  import { surface } from '$lib/motion';
  import NavIcon from './NavIcon.svelte';

  // 错误常驻一行，普通提示单独排队，避免持续报错挤掉正在阅读的消息。
  const notices = $derived($hints.filter((item) => item.kind !== 'error').slice(-4));
  const errors = $derived($hints.filter((item) => item.kind === 'error').reverse());
  const latest = $derived(errors[0]);
  let expanded = $state(false);
  let toggle = $state<HTMLButtonElement>();
  let details = $state<HTMLDivElement>();
  let previousFocus: HTMLElement | null = null;

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      hint('success', '已复制错误信息');
    } catch {
      hint('info', '复制失败，请展开错误详情后手动选择文字复制。');
    }
  }

  async function toggleDetails() {
    expanded = !expanded;
    if (!expanded) {
      toggle?.focus({ preventScroll: true });
      return;
    }
    await tick();
    if (expanded && details) {
      details.scrollTop = 0;
      details.focus({ preventScroll: true });
    }
  }

  function closeError(id: number) {
    if (errors.length === 1) {
      expanded = false;
      if (previousFocus?.isConnected) previousFocus.focus({ preventScroll: true });
      previousFocus = null;
    } else if (expanded) {
      details?.focus({ preventScroll: true });
    }
    dismissHint(id);
  }

  function onKey(event: KeyboardEvent) {
    if (event.defaultPrevented || event.isComposing || event.key !== 'Escape' ||
        !(event.target instanceof Element) || !event.target.closest('.hint.error')) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (expanded) void toggleDetails();
    else if (!event.repeat && latest) closeError(latest.id);
  }
</script>

<svelte:window onkeydowncapture={onKey} />

{#snippet actions(item: HintItem)}
  <button class="copy" type="button" onclick={() => copy(item.text)} aria-label="复制错误信息">复制</button>
  <button class="x" type="button" onclick={() => closeError(item.id)} aria-label="关闭提示">
    <NavIcon name="close" size={10} />
  </button>
{/snippet}

<div class="hint-layer">
  <div class="notices">
    {#each notices as h, index (h.id)}
      <!-- Stack motion is independent of each item's reversible entrance. -->
      <div class="slot" style:transform={`translateY(calc(${index + 1 - notices.length} * (100% + var(--space-xs))))`}>
        <div class="hint {h.kind}" transition:surface={'hint'} role="status" aria-atomic="true">
          <div class="content">
            <span class="txt" title={h.text}>{h.text}</span>
            {#if typeof h.percent === 'number'}
              <span class="track"><span class="bar" style:transform={`scaleX(${Math.max(0, Math.min(100, h.percent)) / 100})`}></span></span>
            {/if}
          </div>
          <button class="x" type="button" onclick={() => dismissHint(h.id)} aria-label="关闭提示">
            <NavIcon name="close" size={10} />
          </button>
        </div>
      </div>
    {/each}
  </div>

  {#if latest}
    <div class="hint error" transition:surface={'hint'}
      onfocusin={(e) => {
        if (e.relatedTarget instanceof HTMLElement && !e.currentTarget.contains(e.relatedTarget)) {
          previousFocus = e.relatedTarget;
        }
      }}>
      <div class="summary">
        <button type="button" class="toggle" bind:this={toggle} aria-expanded={expanded} onclick={toggleDetails}
          aria-label={expanded ? '收起错误详情' : '展开错误详情'}>
          {expanded ? '收起' : '展开'}{errors.length > 1 ? ` (${errors.length})` : ''}
        </button>
        {#if expanded}
          <span class="txt">错误详情</span>
        {:else}
          <span class="txt" role="alert" aria-atomic="true" title={latest.text}>
            {latest.count && latest.count > 1 ? `(${latest.count} 次) ` : ''}{latest.text}
          </span>
          {@render actions(latest)}
        {/if}
      </div>
      {#if expanded}
        <div class="details" role="region" aria-label="错误详情" tabindex="-1" bind:this={details}
          transition:surface={'fold'}>
          {#each errors as item (item.id)}
            <div class="entry">
              <div class="txt">
                {#if item.gameLog && item.count && item.count > 1}
                  <strong>游戏日志共 {item.count} 条报错，以下为最新一条。其余请到日志页查看。</strong>
                {:else if item.count && item.count > 1}
                  <strong>重复 {item.count} 次</strong>
                {/if}
                <span>{item.text}</span>
              </div>
              {@render actions(item)}
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .hint-layer {
    position: fixed;
    left: 0;
    bottom: 20px;
    z-index: 9500;
    right: 78px;
    pointer-events: none;
  }
  :global(.app-root:has(.launch-left)) .hint-layer { bottom: calc(var(--launch-height) + 79px); }
  :global(.app-root:has(.detail-footer)) .hint-layer { bottom: max(88px, calc(3 * var(--fs-body) + 42px)); }
  .notices { position: relative; }
  .slot {
    position: absolute;
    bottom: 0;
    left: 0;
    width: max-content;
    max-width: 100%;
  }
  @media (prefers-reduced-motion: no-preference) {
    .slot { transition: transform var(--dur-reveal) var(--spring-ui); }
  }
  .hint {
    position: relative;
    display: flex;
    align-items: center;
    gap: 4px;
    height: max(32px, calc(var(--fs-label) * 1.6));
    max-width: 100%;
    padding-left: 13px;
    --tone: var(--hint-info);
    border-radius: 0 var(--radius) var(--radius) 0;
    background: color-mix(in srgb, var(--tone) 96%, transparent);
    backdrop-filter: var(--frost);
    box-shadow: var(--edge), var(--shadow-2);
    color: var(--on-action);
    transform-origin: left center;
    font-variant-numeric: tabular-nums;
    pointer-events: none;
    overflow: hidden;
  }
  .hint.success { --tone: var(--hint-ok); }
  .hint.error {
    --tone: var(--hint-error);
    pointer-events: auto;
    flex-direction: column-reverse;
    align-items: stretch;
    height: auto;
    width: max-content;
    max-width: min(100%, 36rem, 65vw);
    margin-top: var(--space-xs);
    padding-left: var(--space-xs);
    gap: 0;
  }
  .hint.error:has(.details) { width: 100%; }
  .summary, .entry {
    display: flex;
    align-items: center;
    gap: var(--space-xs);
    font-size: var(--fs-label);
  }
  .error .txt { flex: 1; min-width: 0; }
  .details {
    max-height: 27vh;
    overflow: auto;
    overscroll-behavior: contain;
    scrollbar-color: currentColor transparent;
  }
  .entry {
    align-items: flex-start;
    padding: var(--space-xs) 0 var(--space-xs) var(--space-sm);
    border-bottom: 1px solid color-mix(in srgb, currentColor 35%, transparent);
  }
  .entry .txt { white-space: normal; overflow-wrap: anywhere; padding: var(--space-xs) 0; }
  .entry .txt span { display: block; white-space: pre-wrap; }
  .error button {
    flex: none;
    border-radius: var(--radius-sm);
    min-height: max(32px, 1.8em);
    color: inherit;
  }
  .error button:hover { background: color-mix(in srgb, currentColor 15%, transparent); }
  .error .x { opacity: 1; }
  @media (prefers-reduced-transparency: reduce), (prefers-contrast: more) {
    .hint { background: var(--tone); }
  }
  .content { min-width: 0; }
  .txt {
    display: block;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: var(--fs-label);
    line-height: var(--lh-body);
    font-weight: 500;
    user-select: text;
  }
  .track {
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    background: color-mix(in srgb, currentColor 20%, transparent);
  }
  .bar {
    display: block;
    height: 100%;
    background: currentColor;
    transform-origin: left;
    transition: transform var(--dur-fast) var(--ease-out);
  }
  .x {
    pointer-events: auto;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    flex: none;
    color: inherit;
    opacity: .7;
  }
  .x:hover, .x:focus-visible { opacity: 1; }
</style>
