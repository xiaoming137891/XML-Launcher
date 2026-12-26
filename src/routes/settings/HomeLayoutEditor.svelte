<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { tick } from 'svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  import SmallAction from '$lib/components/SmallAction.svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import { clamp, DragTrack, RELEASE_MS, rubberBand, spring } from '$lib/gesture';
  import { home, saveHome } from '$lib/stores/home';
  import { hint } from '$lib/stores/hint';
  import {
    area, blocks, defaultLayout, handles, minHeight, minWidth, place, resize, sameRect,
    toGrid, translate, units, type Block, type Grid, type HomeLayout, type Rect
  } from '$lib/home-grid';

  const titles = { account: '账号', launch: '启动区', library: '版本列表' };
  const icons = { account: 'account', launch: 'launch', library: 'version' };
  const dimensions = { x: '列', y: '行', w: '宽', h: '高' } as const;
  const fields = Object.keys(dimensions) as (keyof Rect)[];
  const drag = new DragTrack();
  let editing = $state(false);
  let saving = $state(false);
  let draft = $state.raw<HomeLayout>(defaultLayout());
  let history = $state.raw<HomeLayout[]>([]);
  let selected = $state<Block>('account');
  let opener = $state<HTMLDivElement>();
  let preview = $state<HTMLDivElement>();
  let mode = $state<'move' | 'resize' | null>(null);
  let candidate = $state.raw<Grid | null>(null);
  let offset = $state('');
  let cellWidth = 1, cellHeight = 1;
  let grabX = 0, grabY = 0;
  let previous: Rect | undefined;

  const grid = $derived(toGrid(draft));
  const displayed = $derived(candidate ?? grid);
  const rect = $derived(grid[selected]);
  const invalid = $derived(!!mode && !candidate);
  const changed = $derived(!equal(draft, $home.layout));

  function equal(a: HomeLayout, b: HomeLayout) {
    return a.blocks && b.blocks ? blocks.every(id => sameRect(a.blocks![id], b.blocks![id]))
      : !a.blocks && !b.blocks && a.width === b.width && a.side === b.side;
  }

  async function open() {
    draft = $home.layout;
    selected = 'account';
    history = [];
    editing = true;
    await tick();
    preview?.closest('.my-card')?.scrollIntoView({ block: 'nearest' });
    preview?.querySelector('button')?.focus({ preventScroll: true });
  }

  async function close() {
    cancelDrag();
    editing = false;
    history = [];
    await tick();
    requestAnimationFrame(() => opener?.querySelector('button')?.focus());
  }

  function commit(layout: HomeLayout) {
    if (saving || equal(layout, draft)) return;
    history = [...history.slice(-49), draft];
    draft = layout;
  }

  function accept(result: Grid | null) {
    if (result && result !== grid) commit({ ...draft, blocks: result });
  }

  function undo() {
    if (mode || saving || !history.length) return;
    draft = history[history.length - 1];
    history = history.slice(0, -1);
  }

  function start(event: PointerEvent, id: Block, kind: 'move' | 'resize') {
    if (saving || event.button !== 0 || !preview?.clientWidth || !drag.begin(event)) return;
    const tile = (event.currentTarget as HTMLElement).parentElement!;
    const transform = getComputedStyle(tile).transform;
    const at = transform === 'none' ? null : new DOMMatrixReadOnly(transform);
    for (const animation of tile.getAnimations()) animation.cancel();
    grabX = at?.m41 ?? 0;
    grabY = at?.m42 ?? 0;
    if (kind === 'move' && at) offset = transform;
    selected = id;
    mode = kind;
    candidate = grid;
    previous = grid[id];
    cellWidth = preview.clientWidth / units;
    cellHeight = preview.clientHeight / units;
  }

  function move(event: PointerEvent) {
    if (!mode || !drag.move(event)) return;
    const px = drag.dx + grabX, py = drag.dy + grabY;
    const dx = px / cellWidth, dy = py / cellHeight;
    const { left, top } = handles(rect);
    const target = mode === 'move' ? translate(rect, dx, dy)
      : resize(selected, rect, left ? -dx : dx, top ? -dy : dy);
    if (mode === 'move') {
      const x = rubberBand(px, -rect.x * cellWidth, (units - rect.w - rect.x) * cellWidth, 10);
      const y = rubberBand(py, -rect.y * cellHeight, (units - rect.h - rect.y) * cellHeight, 10);
      offset = `translate(${x}px,${y}px)`;
    }
    if (!previous || !sameRect(previous, target)) {
      previous = target;
      candidate = place(grid, selected, target);
    }
  }

  function cancelDrag() {
    mode = null;
    offset = '';
    candidate = null;
    drag.end();
  }

  function finish(event: PointerEvent) {
    if (!drag.owns(event)) return;
    if (event.type === 'pointerup') {
      move(event);
      if (mode === 'move' && offset && !matchMedia('(prefers-reduced-motion: reduce)').matches) {
        // Settle onto the exact cell shown under the pointer, including an
        // invalid drop that needs to travel back to its original position.
        const at = new DOMMatrixReadOnly(offset);
        const dest = displayed[selected];
        const v = drag.velocity();
        const sx = spring(at.m41 - (dest.x - rect.x) * cellWidth, 0, clamp(v.x, -400, 400));
        const sy = spring(at.m42 - (dest.y - rect.y) * cellHeight, 0, clamp(v.y, -400, 400));
        const tile = (event.currentTarget as HTMLElement).parentElement!;
        tile.animate(Array.from({ length: 25 }, (_, i) => {
          const t = i * RELEASE_MS / 24;
          return { transform: `translate(${sx(t)}px,${sy(t)}px)` };
        }), RELEASE_MS);
      }
      accept(candidate);
    }
    cancelDrag();
  }

  function adjust(field: keyof Rect, value: number) {
    if (field === 'x' || field === 'y') {
      return place(grid, selected, { ...rect, [field]: value });
    }
    const target = resize(selected, rect, field === 'w' ? value - rect.w : 0, field === 'h' ? value - rect.h : 0);
    return target[field] === value ? place(grid, selected, target) : null;
  }

  // A wide block may only fit on opposite edges. Skip unreachable positions
  // for both keyboard users and the precise-position dropdowns.
  const options = $derived.by(() => fields.map(field => {
    const first = field === 'w' ? minWidth(selected) : field === 'h' ? minHeight : 0;
    const last = field === 'x' ? units - rect.w : field === 'y' ? units - rect.h : units;
    const result: number[] = [];
    for (let value = first; value <= last; value++) {
      if (adjust(field, value)) result.push(value);
    }
    return result;
  }));

  function arrows(event: KeyboardEvent, id: Block, sizing = false) {
    if (saving || mode || !['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) return;
    event.preventDefault();
    selected = id;
    const horizontal = ['ArrowLeft', 'ArrowRight'].includes(event.key);
    const field = sizing || event.shiftKey ? horizontal ? 'w' : 'h' : horizontal ? 'x' : 'y';
    const delta = ['ArrowLeft', 'ArrowUp'].includes(event.key) ? -1 : 1;
    const list = options[fields.indexOf(field)];
    const value = list[list.indexOf(rect[field]) + delta];
    if (value !== undefined) accept(adjust(field, value));
  }

  function shortcuts(node: HTMLElement) {
    function key(event: KeyboardEvent) {
      if (event.defaultPrevented || event.isComposing || saving) return;
      if (event.key === 'Escape') {
        event.preventDefault();
        if (mode) cancelDrag();
        else void close();
      } else if (event.ctrlKey && event.key.toLowerCase() === 'z') {
        event.preventDefault();
        undo();
      }
    }
    node.addEventListener('keydown', key);
    return { destroy: () => node.removeEventListener('keydown', key) };
  }

  async function save() {
    if (mode || saving || !changed) return;
    saving = true;
    try {
      if (await saveHome({ layout: draft })) {
        await close();
        hint('success', '首页排版已保存');
      }
    } finally {
      saving = false;
    }
  }
</script>

<MyCard title="UI 排版" subtitle={editing ? '拖动模块移动，拖动角标缩放。方向键可移动，按住 Shift 调整宽高。' :
  $home.layout.blocks ? '自定义首页 · 账号、启动区和版本列表' : '调整账号、启动区和版本列表的位置与大小'}>
  {#snippet actions()}
    {#if !editing}
      <div bind:this={opener}><SmallAction label="编辑首页" onclick={open} /></div>
    {/if}
  {/snippet}
  {#if editing}
    <div use:shortcuts>
      <div class="preview" bind:this={preview} class:invalid>
        {#if mode === 'move' && candidate}
          <div class="target" style:grid-area={area(candidate[selected])}></div>
        {/if}
        {#each blocks as id (id)}
          {@const r = displayed[id]}
          {@const handle = handles(grid[id])}
          {@const held = mode === 'move' && selected === id}
          <div class="tile" class:selected={selected === id} class:held
            style:grid-area={area(held ? rect : r)} style:transform={held ? offset : undefined}>
            <button class="move" type="button" aria-label={titles[id]} aria-pressed={selected === id}
              aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown" disabled={saving}
              onpointerdown={e => start(e, id, 'move')} onpointermove={move} onpointerup={finish}
              onpointercancel={finish} onlostpointercapture={finish} onkeydown={e => arrows(e, id)}
              onclick={() => selected = id}>
              <span class="grip" aria-hidden="true"></span>
              <NavIcon name={icons[id]} size={18} />
              <span>{titles[id]}</span>
            </button>
            <button type="button" class="resize" class:left={handle.left} class:top={handle.top}
              aria-label={'调整' + titles[id] + '大小'} title="拖动调整大小，或使用方向键" disabled={saving}
              onpointerdown={e => start(e, id, 'resize')} onpointermove={move} onpointerup={finish}
              onpointercancel={finish} onlostpointercapture={finish} onkeydown={e => arrows(e, id, true)}
              onclick={() => selected = id}></button>
          </div>
        {/each}
      </div>
      <div class="position">
        <span role="status">{invalid ? '此处空间不足' : titles[selected]}{#if mode && !invalid}
          · {displayed[selected].w} × {displayed[selected].h} 格{/if}</span>
        {#each fields as field, i (field)}
          <label>{dimensions[field]}
            <select class="select" aria-label={titles[selected] + dimensions[field]}
              value={rect[field]} disabled={!!mode || saving}
              onchange={e => accept(adjust(field, Number(e.currentTarget.value)))}>
              {#each options[i] as value (value)}
                <option {value}>{value + (i < 2 ? 1 : 0)}</option>
              {/each}
            </select>
          </label>
        {/each}
      </div>
      <div class="footer">
        <SmallAction label="撤销" disabled={!history.length || saving || !!mode} onclick={undo} />
        <SmallAction label="还原布局" disabled={saving || !!mode || equal(defaultLayout(), draft)}
          onclick={() => commit(defaultLayout())} />
        <span></span>
        <SmallAction label="取消" disabled={saving} onclick={close} />
        <button use:glassButton={'tinted'} class="btn btn-primary" disabled={saving || !!mode || !changed} onclick={save}>{saving ? '正在保存…' : '保存排版'}</button>
      </div>
    </div>
  {/if}
</MyCard>

<style>
  .preview {
    display: grid;
    grid-template-columns: repeat(12, minmax(0, 1fr));
    grid-template-rows: repeat(12, minmax(0, 1fr));
    height: clamp(216px, 36vh, 332px);
    border: 1px solid var(--border);
    background-color: var(--bg-deep);
    background-image: linear-gradient(var(--divider) 1px, transparent 1px),
      linear-gradient(90deg, var(--divider) 1px, transparent 1px);
    background-size: calc(100% / 12) calc(100% / 12);
    border-radius: var(--radius);
    user-select: none;
    isolation: isolate;
  }
  .tile, .target {
    position: relative;
    margin: var(--space-xs);
    border-radius: var(--radius-sm);
    border: 1px solid var(--border);
    background: var(--content-solid);
    box-shadow: var(--shadow-1);
  }
  .target {
    border: 2px dashed var(--selected);
    background: var(--pcl-active);
  }
  .tile.selected {
    outline: 2px solid var(--selected);
    outline-offset: -1px;
    color: var(--selected);
    background: var(--lens-active);
  }
  .tile.held { z-index: 1; box-shadow: var(--shadow-2); opacity: .88; }
  .invalid .selected { outline-color: var(--err); }
  .tile button {
    color: inherit;
    touch-action: none;
    border-radius: var(--radius-sm);
    padding: 0;
    --press-scale: 1;
  }
  .move {
    width: 100%; height: 100%;
    display: flex;
    justify-content: center;
    align-items: center;
    cursor: grab;
    gap: var(--space-sm);
    font-weight: 600;
    font-size: var(--fs-label);
  }
  .move:hover, .resize:hover { background: var(--pcl-hover); }
  .held .move { cursor: grabbing; }
  .grip {
    width: 24px;
    height: 3px;
    border-radius: var(--radius-sm);
    background: var(--muted);
    position: absolute;
    inset-block-start: 10px;
  }
  .tile .resize {
    position: absolute;
    right: 0;
    bottom: 0;
    width: 30px;
    height: 30px;
    display: grid;
    place-items: center;
    cursor: nwse-resize;
  }
  .resize::after {
    content: '';
    width: 9px;
    height: 9px;
    border-right: 2px solid currentColor;
    border-bottom: 2px solid currentColor;
    border-radius: 0 0 3px;
  }
  .resize.left { left: 0; right: auto; }
  .resize.top { top: 0; bottom: auto; }
  .resize.left::after { transform: scaleX(-1); }
  .resize.top::after { transform: scaleY(-1); }
  .resize.left.top::after { transform: scale(-1); }
  .resize.left:not(.top), .resize.top:not(.left) { cursor: nesw-resize; }
  .position, .footer, label {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-sm);
    align-items: center;
  }
  .position, .footer { margin-top: var(--space-md); }
  .position { gap: var(--space-md); font-size: var(--fs-label); }
  .position span { margin-right: auto; font-weight: 600; }
  .invalid + .position span { color: var(--err); }
  label { flex-wrap: nowrap; color: var(--muted); }
  .position .select { padding-inline: 8px; min-width: 4em; font-variant-numeric: tabular-nums; }
  .footer span { flex: 1; }
</style>
