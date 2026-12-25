// Pointer positions are CSS pixels. Convert velocity to the target axis before spring().
export const RELEASE_MS = 360;
export const UI_MS = 340;
const WINDOW_MS = 80;
const DRAG_PX = 10;

type Sample = { x: number; y: number; time: number };

export class DragTrack {
  private pointerId: number | null = null;
  private node: Element | null = null;
  private originX = 0;
  private originY = 0;
  private samples: Sample[] = [];
  dx = 0;
  dy = 0;
  moved = false;

  get active() { return this.pointerId !== null; }

  owns(e: PointerEvent) { return this.pointerId === e.pointerId; }

  begin(e: PointerEvent) {
    if (this.active || !e.isPrimary || !(e.currentTarget instanceof Element)) return false;
    try {
      e.currentTarget.setPointerCapture(e.pointerId);
    } catch {
      return false;
    }
    this.node = e.currentTarget;
    this.pointerId = e.pointerId;
    this.originX = e.clientX;
    this.originY = e.clientY;
    this.record(e);
    return true;
  }

  private record(e: PointerEvent) {
    const { clientX: x, clientY: y, timeStamp: time } = e;
    const last = this.samples.at(-1);
    if (last && time < last.time) return;
    if (last && time === last.time) this.samples.pop();
    this.samples.push({ x, y, time });
    while (time - this.samples[0].time > WINDOW_MS) this.samples.shift();
    this.dx = x - this.originX;
    this.dy = y - this.originY;
    this.moved ||= Math.hypot(this.dx, this.dy) >= DRAG_PX;
  }

  move(e: PointerEvent) {
    if (!this.owns(e)) return false;
    for (const sample of e.getCoalescedEvents?.() ?? []) this.record(sample);
    this.record(e);
    return this.moved;
  }

  velocity() {
    const last = this.samples.at(-1);
    if (!last) return { x: 0, y: 0 };
    // Keep only the final stroke on each axis. A quick reversal should never
    // inherit momentum from the longer drag in the opposite direction.
    const speed = (axis: 'x' | 'y') => {
      let first = last;
      for (let i = this.samples.length - 2; i >= 0; i--) {
        const point = this.samples[i];
        const direction = Math.sign(last[axis] - first[axis]);
        if (direction * (point[axis] - first[axis]) > 1) break;
        first = point;
      }
      const dt = last.time - first.time;
      return dt < 4 ? 0 : (last[axis] - first[axis]) * 1000 / dt;
    };
    return { x: speed('x'), y: speed('y') };
  }

  end() {
    const id = this.pointerId;
    const node = this.node;
    this.pointerId = null;
    this.node = null;
    this.samples.length = 0;
    this.dx = this.dy = 0;
    this.moved = false;
    if (id !== null && node?.hasPointerCapture(id)) node.releasePointerCapture(id);
  }
}

export function clamp(value: number, min: number, max: number) {
  return Math.min(max, Math.max(min, value));
}

// The slope is 1 at the edge and approaches 0 as the drag grows.
export function rubberBand(value: number, min: number, max: number, extra: number) {
  const edge = clamp(value, min, max);
  const delta = value - edge;
  return extra > 0 ? edge + delta / (1 + Math.abs(delta) / extra) : edge;
}

// Re-grabbing during a rebound must not compress the displayed offset twice.
export function inverseRubberBand(value: number, min: number, max: number, extra: number) {
  const edge = clamp(value, min, max);
  const delta = value - edge;
  return extra > 0 ? edge + delta / Math.max(1e-6, 1 - Math.abs(delta) / extra) : edge;
}

export function project(current: number, velocity: number) {
  const d = .998;
  return Number.isFinite(velocity) ? current + velocity / 1000 * d / (1 - d) : current;
}

// Closed-form unit step, sampled in wall time. Fade the small residual to zero
// over the last quarter so the final frame lands exactly, even after dropped frames.
export function spring(from: number, to: number, velocity = 0, kind: 'release' | 'ui' = 'release') {
  const distance = to - from;
  if (!Number.isFinite(distance) || Math.abs(distance) < 1e-8) return () => to;
  const duration = kind === 'release' ? RELEASE_MS : UI_MS;
  const damping = kind === 'release' ? .8 : 1;
  const omega = 2 * Math.PI * 1000 / duration;
  const decay = damping * omega;
  const frequency = omega * Math.sqrt(1 - damping ** 2);
  const initial = Number.isFinite(velocity) ? velocity / distance : 0;
  return (elapsedMs: number) => {
    if (elapsedMs <= 0) return from;
    if (elapsedMs >= duration) return to;
    const seconds = elapsedMs / 1000;
    const residual = frequency
      ? Math.cos(frequency * seconds) + (decay - initial) * Math.sin(frequency * seconds) / frequency
      : 1 + (decay - initial) * seconds;
    const tail = Math.max(0, 4 * elapsedMs / duration - 3);
    return to - distance * Math.exp(-decay * seconds) * residual * (1 - tail * tail * (3 - 2 * tail));
  };
}
