import { clamp, DragTrack, project, RELEASE_MS, spring } from './gesture';

// Native range semantics for keyboards and assistive technology. Pointer
// drags keep their initial grip on the thumb, including a mid-flight re-grab.
export function layerRange(node: HTMLInputElement, mode: string) {
  const drag = new DragTrack();
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  const controller = new AbortController();
  const { signal } = controller;
  let raf = 0;
  let start = 0;
  let perPixel = 0;
  let maximum = 0;
  let grabbed = false;
  let horizontal = false;

  function stop() {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    drag.end();
  }

  function show(index: number) {
    const layer = clamp(Math.round(index), 0, maximum);
    if (node.valueAsNumber === layer) return;
    node.valueAsNumber = layer;
    node.dispatchEvent(new Event('input', { bubbles: true }));
  }

  function down(e: PointerEvent) {
    if (e.button !== 0 || !drag.begin(e)) return;
    e.preventDefault();
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    node.focus({ preventScroll: true });
    const rect = node.getBoundingClientRect();
    const thumb = parseFloat(getComputedStyle(node).getPropertyValue('--layer-thumb'));
    maximum = Math.max(0, Number(node.max));
    perPixel = maximum / Math.max(1, rect.width - thumb);
    const x = e.clientX - rect.left - thumb / 2;
    grabbed = Math.abs(x * perPixel - node.valueAsNumber) <= thumb / 2 * perPixel;
    horizontal = false;
    start = grabbed ? node.valueAsNumber : x * perPixel;
  }

  function move(e: PointerEvent) {
    if (!drag.owns(e)) return;
    drag.move(e);
    // Fine adjustments on the thumb work even below the fling threshold.
    horizontal ||= Math.abs(drag.dx) >= 10 && Math.abs(drag.dx) >= Math.abs(drag.dy);
    if (grabbed || horizontal) show(start + drag.dx * perPixel);
  }

  function up(e: PointerEvent) {
    if (!drag.owns(e)) return;
    move(e);
    const { x, y } = drag.velocity();
    const flick = horizontal && Math.abs(x) >= 420 && Math.abs(x) > Math.abs(y);
    if (!grabbed && !drag.moved) {
      const box = node.getBoundingClientRect();
      if (e.clientX >= box.left - 10 && e.clientX <= box.right + 10 &&
          e.clientY >= box.top - 10 && e.clientY <= box.bottom + 10) show(start);
    }
    drag.end();
    if (reduced.matches || !flick) return;

    // A layer is an editing unit. Even a very fast flick should advance only
    // a few extra layers, and a tap or a deliberate slow adjustment stays exact.
    const current = node.valueAsNumber;
    const reach = Math.min(4, Math.ceil(maximum * .1));
    const speed = clamp(x * perPixel, -reach * 12, reach * 12);
    const target = clamp(Math.round(project(current, speed)),
      Math.max(0, current - reach), Math.min(maximum, current + reach));
    if (target === current) return;
    const sample = spring(current, target, speed);
    const time = performance.now();
    function frame(now: number) {
      show(sample(now - time));
      raf = now - time < RELEASE_MS ? requestAnimationFrame(frame) : 0;
    }
    raf = requestAnimationFrame(frame);
  }

  function cancel(e: PointerEvent) {
    if (drag.owns(e)) stop();
  }

  node.addEventListener('pointerdown', down, { signal });
  node.addEventListener('pointermove', move, { signal });
  node.addEventListener('pointerup', up, { signal });
  node.addEventListener('pointercancel', cancel, { signal });
  node.addEventListener('lostpointercapture', cancel, { signal });
  node.addEventListener('blur', stop, { signal });
  window.addEventListener('blur', stop, { signal });
  node.addEventListener('keydown', stop, { signal });
  reduced.addEventListener('change', stop, { signal });
  return {
    update(next: string) {
      if (mode !== next) stop();
      mode = next;
    },
    destroy() {
      controller.abort();
      stop();
    }
  };
}
