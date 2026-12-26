import { clamp, DragTrack, project, RELEASE_MS, rubberBand, spring, UI_MS } from './gesture';

type Box = { x: number; y: number; w: number; h: number };
const selected = '[aria-current="page"], [aria-pressed="true"]';
const option = 'button[aria-pressed], button[aria-current], .tab, .pcl-nav-item, .room-tabs a:not(.return)';

// One travelling selection per control. Its layout box is always the final box.
// A new interaction picks up the presentation transform, even mid-settle.
export function selection(root: HTMLElement, axis: 'x' | 'y' = 'x') {
  const lens = document.createElement('span');
  lens.className = 'selection-lens';
  lens.setAttribute('aria-hidden', 'true');
  root.classList.add('selection-track');
  root.append(lens);
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const track = new DragTrack();
  const horizontal = axis === 'x';
  const extent = (rect:Box) => horizontal ? rect.w : rect.h;
  const centerOf = (rect:Box) => rect[axis] + extent(rect) / 2;
  root.classList.toggle('selection-vertical', !horizontal);
  let animation: Animation | undefined;
  let box: Box | undefined;
  let dragStart: Box | undefined;
  let pressed: HTMLElement | null = null;
  let lastCenter: number | undefined;
  let glint = 0;
  let choices: { el: HTMLElement; box: Box }[] = [];
  let blockClick = false;
  let current: HTMLElement | null = null;
  function layout(el: HTMLElement): Box {
    let x = 0, y = 0;
    for (let n: HTMLElement | null = el; n && n !== root; n = n.offsetParent as HTMLElement | null) {
      x += n.offsetLeft;
      y += n.offsetTop;
    }
    return { x, y, w: el.offsetWidth, h: el.offsetHeight };
  }
  function presentation() {
    if (!box) return;
    const transform = getComputedStyle(lens).transform;
    const matrix = new DOMMatrixReadOnly(transform === 'none' ? undefined : transform);
    return { x: box.x + matrix.m41, y: box.y + matrix.m42, w: box.w * matrix.a, h: box.h * matrix.d };
  }
  function move(next: Box, velocity = 0, immediate = false) {
    const from = presentation();
    animation?.cancel();
    box = next;
    Object.assign(lens.style, {
      left: next.x + 'px', top: next.y + 'px', width: next.w + 'px', height: next.h + 'px',
      transform: 'none', visibility: 'visible'
    });
    if (immediate || reduced.matches || !from || !next.w || !next.h) return;
    const ms = velocity ? RELEASE_MS : UI_MS;
    const kind = velocity ? 'release' : 'ui';
    const dx = spring(from.x - next.x, 0, axis === 'x' ? velocity : 0, kind);
    const dy = spring(from.y - next.y, 0, axis === 'y' ? velocity : 0, kind);
    const sx = spring(from.w / next.w, 1, 0, kind);
    const sy = spring(from.h / next.h, 1, 0, kind);
    const stretch = clamp(Math.hypot(from.x - next.x, from.y - next.y) / 1200, 0, .085);
    animation = lens.animate(Array.from({length: 25}, (_, i) => {
      const t = i * ms / 24;
      const d = stretch * Math.sin(Math.PI * (i / 24) ** .6) * (1 - i / 24);
      const dw = horizontal ? d : -d / 2, dh = horizontal ? -d / 2 : d;
      return { transform: 'translate(' + (dx(t) - next.w * dw / 2) + 'px,' + (dy(t) - next.h * dh / 2) +
        'px) scale(' + (sx(t) + dw) + ',' + (sy(t) + dh) + ')' };
    }), ms);
  }
  function sync(immediate = false) {
    if (!horizontal) root.classList.toggle('selection-scrollable', root.scrollHeight > root.clientHeight + 1);
    if (track.active) return;
    const el = root.querySelector<HTMLElement>(selected);
    if (!el) { lens.style.visibility = 'hidden'; box = undefined; current = null; return; }
    const next = layout(el);
    if (!immediate && el === current && box && next.x === box.x && next.y === box.y && next.w === box.w && next.h === box.h) return;
    current = el;
    move(next, 0, immediate);
  }
  function down(event: PointerEvent) {
    blockClick = false;
    if (event.button !== 0 || event.ctrlKey || event.metaKey || event.shiftKey || track.active ||
        !(event.target instanceof Element) || !current || current.matches(':disabled')) return;
    const rect = lens.getBoundingClientRect();
    const onLens = animation?.playState === 'running' && event.clientX >= rect.left && event.clientX <= rect.right &&
      event.clientY >= rect.top && event.clientY <= rect.bottom;
    if (!current.contains(event.target) && !onLens) return;
    const target = event.target.closest<HTMLElement>(option);
    if (target?.matches(':disabled') || (event.target.closest('button,a') && !target)) return;
    choices = Array.from(root.querySelectorAll<HTMLElement>(option))
      .filter(el => !el.matches(':disabled') && el.offsetWidth)
      .map(el => ({el, box: layout(el)}));
    if (choices.length < 2 || (horizontal && choices.some(c => Math.abs(c.box.y - choices[0].box.y) > 3))) return;
    if (!horizontal && root.scrollHeight > root.clientHeight + 1 && event.pointerType === 'touch') return;
    dragStart = presentation();
    if (!dragStart || !track.begin(event)) return;
    pressed = target;
    lastCenter = centerOf(dragStart);
    move(dragStart, 0, true);
    root.classList.add('selection-held');
    glint = clamp((event.clientX - rect.left) / Math.max(rect.width, 1) - .5, -.43, .43);
    lens.style.setProperty('--glint-x', (glint * 100) + '%');
  }
  function drag(event: PointerEvent) {
    if (!track.owns(event) || !dragStart || !box) return;
    track.move(event);
    const raw = dragStart[axis] + (horizontal ? track.dx : track.dy);
    const at = rubberBand(raw, choices[0].box[axis], choices.at(-1)!.box[axis], 10);
    lastCenter = at + extent(dragStart) / 2;
    if (reduced.matches) return;
    const speed = clamp(track.velocity()[axis] / 1600, -1, 1);
    const distortion = Math.abs(speed) * .075;
    const dw = horizontal ? distortion : -distortion / 2;
    const dh = horizontal ? -distortion / 2 : distortion;
    const offset = at - box[axis];
    const x = (horizontal ? offset : 0) - box.w * dw / 2;
    const y = (horizontal ? 0 : offset) - box.h * dh / 2;
    lens.style.transform = 'translate(' + x + 'px,' + y + 'px) scale(' + (1+dw) + ',' + (1+dh) + ')';
    lens.style.setProperty('--glint-x', (clamp(glint - speed * .2, -.46, .46) * 100) + '%');
  }
  function end(event: PointerEvent) {
    if (!track.owns(event) || !dragStart) return;
    const up = event.type === 'pointerup';
    if (up) drag(event);
    const at = presentation()!;
    const v = track.velocity()[axis];
    const bounds = root.getBoundingClientRect();
    const inside = event.clientY >= bounds.top - 10 && event.clientY <= bounds.bottom + 10 &&
      event.clientX >= bounds.left - 10 && event.clientX <= bounds.right + 10;
    const along = horizontal ? Math.abs(track.dx) > Math.abs(track.dy) : Math.abs(track.dy) > Math.abs(track.dx);
    const commit = up && inside && track.moved && along;
    const center = lastCenter ?? centerOf(at);
    // A flick can tip the nearest choice, never jump several labels beyond the pointer.
    const target = center + clamp(project(center, v) - center, -extent(at) * .32, extent(at) * .32);
    const distance = (b: Box) => Math.abs(centerOf(b) - target);
    const choice = choices.reduce((a,b) => distance(a.box) < distance(b.box) ? a : b);
    const moved = track.moved;
    blockClick = true;
    root.classList.remove('selection-held');
    track.end();
    dragStart = undefined;
    const tap = up && inside && !moved;
    if (commit && choice.el !== current) {
      choice.el.focus({preventScroll:true});
      choice.el.click();
      current = choice.el;
    } else if (tap && pressed?.isConnected) {
      pressed.click();
    }
    pressed = null;
    lastCenter = undefined;
    if (current) move(layout(current), commit ? clamp(v, -850, 850) : 0);
  }
  function click(event: MouseEvent) {
    if (blockClick && event.detail > 0) { event.preventDefault(); event.stopImmediatePropagation(); blockClick = false; }
  }
  const observe = new MutationObserver(() => sync());
  observe.observe(root, {subtree: true, childList: true, attributes: true, attributeFilter:['aria-current','aria-pressed']});
  // Changing density moves the rows without resizing the sidebar itself.
  if (!horizontal) observe.observe(document.documentElement, {attributes: true, attributeFilter: ['data-density']});
  const resize = new ResizeObserver(() => sync(true));
  resize.observe(root);
  const reset = () => { track.end(); root.classList.remove('selection-held'); sync(true); };
  reduced.addEventListener('change', reset);
  root.addEventListener('pointerdown', down);
  root.addEventListener('pointermove', drag);
  root.addEventListener('pointerup', end);
  root.addEventListener('pointercancel', end);
  root.addEventListener('lostpointercapture', end);
  root.addEventListener('click', click, true);
  sync(true);
  return { destroy() {
    observe.disconnect(); resize.disconnect();
    reduced.removeEventListener('change', reset);
    root.removeEventListener('pointerdown', down);
    root.removeEventListener('pointermove', drag);
    root.removeEventListener('pointerup', end);
    root.removeEventListener('pointercancel', end);
    root.removeEventListener('lostpointercapture', end);
    root.removeEventListener('click', click, true);
    track.end(); animation?.cancel(); lens.remove();
    root.classList.remove('selection-track','selection-held','selection-vertical','selection-scrollable');
  }};
}
