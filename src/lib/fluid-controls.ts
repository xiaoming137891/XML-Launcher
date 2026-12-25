import { clamp, DragTrack, inverseRubberBand, project, RELEASE_MS, rubberBand, spring } from './gesture';

const preference = () => matchMedia('(prefers-reduced-motion: reduce)');

// Keep the native checkbox for labels, keyboard activation and accessibility.
// During a drag only its thumb moves. A cancelled drag never changes the setting.
export function slideSwitch(node: HTMLInputElement) {
  const track = new DragTrack();
  const reduce = preference();
  const endX = 18;
  let anchor = 0;
  let x = 0;
  let suppress = false;
  function down(e: PointerEvent) {
    if (e.button !== 0 || node.disabled || !track.begin(e)) return;
    suppress = false;
    const transform = getComputedStyle(node, '::before').transform;
    x = transform === 'none' ? (node.checked ? endX : 0) : new DOMMatrixReadOnly(transform).m41;
    anchor = inverseRubberBand(x, 0, endX, 3);
    node.style.setProperty('--thumb-x', x + 'px');
    node.classList.add('thumb-held');
  }
  function move(e: PointerEvent) {
    if (!track.owns(e)) return;
    track.move(e);
    x = rubberBand(anchor + track.dx, 0, endX, 3);
    if (!reduce.matches) node.style.setProperty('--thumb-x',x + 'px');
  }
  function end(e: PointerEvent) {
    if (!track.owns(e)) return;
    const up = e.type === 'pointerup';
    if (up) move(e);
    const rect = node.getBoundingClientRect();
    const near = e.clientX >= rect.left-10 && e.clientX <= rect.right+10 &&
      e.clientY >= rect.top-10 && e.clientY <= rect.bottom+10;
    const moved = track.moved;
    const velocity = track.velocity().x;
    const horizontal = Math.abs(track.dx) > Math.abs(track.dy);
    suppress = moved || !up || !near;
    track.end();
    if (up && near && moved && horizontal && !node.disabled) {
      const next = x + clamp(project(x, velocity) - x,-6,6) >= endX / 2;
      if (next !== node.checked) node.click();
    }
    node.classList.remove('thumb-held');
    node.style.removeProperty('--thumb-x');
  }
  function click(e: MouseEvent) {
    if (suppress && e.detail > 0) { e.preventDefault(); e.stopImmediatePropagation(); suppress = false; }
  }
  node.addEventListener('pointerdown',down);
  node.addEventListener('pointermove',move);
  node.addEventListener('pointerup',end);
  node.addEventListener('pointercancel',end);
  node.addEventListener('lostpointercapture',end);
  node.addEventListener('click',click,true);
  return { destroy() {
    track.end();
    node.removeEventListener('pointerdown',down);
    node.removeEventListener('pointermove',move);
    node.removeEventListener('pointerup',end);
    node.removeEventListener('pointercancel',end);
    node.removeEventListener('lostpointercapture',end);
    node.removeEventListener('click',click,true);
  }};
}

// Translation lives on a separate carrier so a swipe can interrupt the scale
// transition without competing with Svelte for the same transform.
export function sheetDrag(handle: HTMLElement, dismiss: () => void) {
  const carrier = handle.closest<HTMLElement>('.sheet-carrier')!;
  const track = new DragTrack();
  const reduce = preference();
  let animation: Animation | undefined;
  let start = 0;
  let pos = 0;
  let limit = 0;
  const draw = (y:number) => 'translateY(' + y + 'px)';
  function down(e:PointerEvent) {
    if (e.button !== 0 || (e.target instanceof Element && e.target.closest('button,a,input,select')) || !track.begin(e)) return;
    const transform = getComputedStyle(carrier).transform;
    pos = transform === 'none' ? 0 : new DOMMatrixReadOnly(transform).m42;
    limit = clamp(carrier.offsetHeight * .42, 72, 170);
    start = inverseRubberBand(pos,0,limit,35);
    animation?.cancel();
    carrier.style.transform = draw(pos);
    handle.classList.add('grabbing');
  }
  function move(e:PointerEvent) {
    if (!track.owns(e)) return;
    track.move(e);
    pos = rubberBand(start + track.dy,0,limit,35);
    if (!reduce.matches) carrier.style.transform = draw(pos);
  }
  function end(e:PointerEvent) {
    if (!track.owns(e)) return;
    if (e.type === 'pointerup') move(e);
    const velocity = clamp(track.velocity().y,-1300,1300);
    const drop = e.type === 'pointerup' && track.moved && track.dy > Math.abs(track.dx) &&
      pos > 14 && project(pos,velocity) > limit * .82;
    track.end();
    handle.classList.remove('grabbing');
    carrier.style.removeProperty('transform');
    if (drop) dismiss();
    if (reduce.matches || Math.abs(pos) < .1) return;
    const sample = spring(pos,drop ? limit + 30 : 0, e.type === 'pointerup' ? velocity : 0);
    animation = carrier.animate(Array.from({length:25},(_,i) => ({
      transform:draw(sample(i * RELEASE_MS / 24))
    })),{duration:drop ? 300 : RELEASE_MS});
  }
  const reset = () => {track.end(); animation?.cancel(); handle.classList.remove('grabbing'); carrier.style.removeProperty('transform');};
  reduce.addEventListener('change',reset);
  handle.addEventListener('pointerdown',down);
  handle.addEventListener('pointermove',move);
  handle.addEventListener('pointerup',end);
  handle.addEventListener('pointercancel',end);
  handle.addEventListener('lostpointercapture',end);
  return { destroy(){
    reduce.removeEventListener('change',reset);
    handle.removeEventListener('pointerdown',down);
    handle.removeEventListener('pointermove',move);
    handle.removeEventListener('pointerup',end);
    handle.removeEventListener('pointercancel',end);
    handle.removeEventListener('lostpointercapture',end);
    reset();
  }};
}
