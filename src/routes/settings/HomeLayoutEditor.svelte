<script lang="ts">
  import { tick } from 'svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  import { clamp, DragTrack } from '$lib/gesture';
  import { defaultLayout, home, layoutLimits, saveHome, type HomeLayout } from '$lib/stores/home';
  import { hint } from '$lib/stores/hint';

  const drag = new DragTrack();
  let editing = $state(false);
  let saving = $state(false);
  let draft = $state<HomeLayout>(defaultLayout());
  let preview = $state<HTMLDivElement>();
  let editButton = $state<HTMLButtonElement>();
  let launchHandle = $state<HTMLButtonElement>();
  let dragKind = $state<'move' | 'resize' | null>(null);
  let offset = $state(0);
  let startPercent = 0;
  let startWidth: number | null = null;
  let previewWidth = 1;
  let moved = false;

  const right = $derived(draft.side === 'right');
  const percent = $derived(draft.width ?? layoutLimits.standard);
  const changed = $derived(draft.side !== $home.layout.side || draft.width !== $home.layout.width);

  async function open() {
    draft = { ...$home.layout };
    editing = true;
    await tick();
    launchHandle?.focus();
  }

  async function close() {
    editing = false;
    await tick();
    editButton?.focus();
  }

  function adjust(width: number) {
    draft = { ...draft, width: clamp(Math.round(width), layoutLimits.min, layoutLimits.max) };
  }

  function moveTo(side: HomeLayout['side']) {
    draft = { ...draft, side };
  }

  function start(event: PointerEvent, kind: 'move' | 'resize') {
    moved = false;
    if (saving || event.button !== 0 || !preview?.clientWidth || !drag.begin(event)) return;
    dragKind = kind;
    startPercent = percent;
    startWidth = draft.width;
    previewWidth = preview.clientWidth;
  }

  function move(event: PointerEvent) {
    if (!dragKind || !drag.owns(event)) return;
    drag.move(event);
    if (dragKind === 'resize') {
      if (drag.dx !== 0) adjust(startPercent + drag.dx / previewWidth * 100 * (right ? -1 : 1));
    } else {
      const space = previewWidth * (1 - percent / 100);
      offset = clamp(drag.dx, right ? -space : 0, right ? 0 : space);
    }
  }

  function finish(event: PointerEvent) {
    if (!dragKind || !drag.owns(event)) return;
    const commit = event.type === 'pointerup';
    if (commit) move(event);
    moved = drag.moved;
    if (dragKind === 'move' && moved && commit && preview) {
      const bounds = preview.getBoundingClientRect();
      moveTo(event.clientX > bounds.left + bounds.width / 2 ? 'right' : 'left');
    } else if (dragKind === 'resize' && !commit) {
      draft = { ...draft, width: startWidth };
    }
    offset = 0;
    dragKind = null;
    drag.end();
  }

  function moveKey(event: KeyboardEvent) {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    event.preventDefault();
    moveTo(event.key === 'ArrowLeft' ? 'left' : 'right');
  }

  function resizeKey(event: KeyboardEvent) {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(event.key)) return;
    event.preventDefault();
    if (event.key === 'Home') adjust(layoutLimits.min);
    else if (event.key === 'End') adjust(layoutLimits.max);
    else adjust(percent + (event.key === 'ArrowLeft' ? -1 : 1) * (right ? -1 : 1));
  }

  async function save() {
    if (saving || !changed) return;
    saving = true;
    try {
      if (await saveHome({ layout: { ...draft } })) {
        await close();
        hint('success', '首页排版已保存');
      }
    } finally {
      saving = false;
    }
  }
</script>

<MyCard title="UI 排版" subtitle="调整启动区的位置和宽度">
  {#snippet actions()}
    {#if !editing}<button class="btn btn-secondary btn-sm" bind:this={editButton} onclick={open}>编辑首页</button>{/if}
  {/snippet}
  {#if editing}
    <p id="layout-help">拖动启动区换边，拖动中线调整宽度。也可使用方向键。</p>
    <div class="preview" class:right bind:this={preview} style:--start={percent + '%'}>
      <button type="button" class="launch-preview" class:held={dragKind === 'move'}
        bind:this={launchHandle}
        disabled={saving} style:--offset={offset + 'px'}
        aria-label={`登录与启动，当前在${right ? '右侧' : '左侧'}`}
        aria-describedby="layout-help" onkeydown={moveKey}
        onclick={(event) => { if (!moved || event.detail === 0) moveTo(right ? 'left' : 'right'); }}
        onpointerdown={(event) => start(event, 'move')} onpointermove={move}
        onpointerup={finish} onpointercancel={finish} onlostpointercapture={finish}>
        登录与启动 <span aria-hidden="true">↔</span>
      </button>
      <div class="library-preview">我的版本</div>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (The separator is a keyboard-operated window splitter.) -->
      <div role="separator" tabindex={saving ? -1 : 0} class="divider" class:held={dragKind === 'resize'}
        aria-orientation="vertical" aria-label="启动区宽度" aria-valuemin={layoutLimits.min}
        aria-valuemax={layoutLimits.max} aria-valuenow={percent} aria-valuetext={draft.width === null ? '自动' : percent + '%'}
        aria-disabled={saving} aria-describedby="layout-help"
        onkeydown={(event) => { if (!saving) resizeKey(event); }}
        onpointerdown={(event) => start(event, 'resize')} onpointermove={move}
        onpointerup={finish} onpointercancel={finish} onlostpointercapture={finish}></div>
    </div>
    <div class="footer">
      <span role="status">启动区在{right ? '右侧' : '左侧'} · {draft.width === null ? '自动宽度' : percent + '%'}</span>
      <button class="btn btn-text" disabled={saving} onclick={() => draft = defaultLayout()}>还原布局</button>
      <button class="btn btn-secondary" disabled={saving} onclick={close}>取消</button>
      <button class="btn btn-primary" disabled={saving || !changed} onclick={save}>{saving ? '正在保存…' : '保存排版'}</button>
    </div>
  {/if}
</MyCard>

<style>
  p, .footer span { margin: 0; color: var(--muted); font-size: var(--fs-label); }
  .preview {
    position: relative;
    display: grid;
    grid-template-columns: var(--start) minmax(0, 1fr);
    grid-template-areas: 'launch library';
    height: clamp(76px, 16vw, 112px);
    margin-block: var(--space-sm);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
    padding: var(--space-xs);
    user-select: none;
    background: var(--bg-deep);
  }
  .preview.right { grid-template-columns: minmax(0, 1fr) var(--start); grid-template-areas: 'library launch'; }
  .launch-preview, .library-preview {
    display: grid;
    place-content: center;
    min-width: 0;
    text-align: center;
    overflow-wrap: anywhere;
    border-radius: var(--radius-sm);
    line-height: var(--lh-heading);
    font-size: var(--fs-label);
    font-weight: 600;
  }
  .launch-preview {
    grid-area: launch;
    cursor: grab;
    margin-inline-end: var(--space-sm);
    background: var(--pcl-active);
    color: var(--selected);
    touch-action: none;
    translate: var(--offset);
  }
  .right .launch-preview { margin-inline: var(--space-sm) 0; }
  .launch-preview.held { cursor: grabbing; z-index: 2; }
  .library-preview {
    grid-area: library;
    background: var(--content-solid);
    margin-inline-start: var(--space-sm);
  }
  .right .library-preview { margin-inline: 0 var(--space-sm); }
  .divider {
    position: absolute;
    inset-block: 0;
    inset-inline-start: var(--start);
    width: 24px;
    translate: -50%;
    touch-action: none;
    cursor: ew-resize;
    border-radius: var(--radius-sm);
    display: grid;
    place-items: center;
  }
  .right .divider { inset-inline-start: calc(100% - var(--start)); }
  .divider::before {
    content: '';
    width: 3px;
    height: 34%;
    border-radius: 2px;
    background: var(--muted);
  }
  .divider:is(:hover, :focus-visible, .held)::before { background: var(--selected); }
  .footer { display: flex; justify-content: flex-end; align-items: center; flex-wrap: wrap; gap: var(--space-sm); }
  .footer span { margin-inline-end: auto; }
</style>
