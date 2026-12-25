import type { TransitionConfig } from 'svelte/transition';

type Surface = 'scrim' | 'dialog' | 'hint' | 'fold' | 'materials' | 'dock';

function reduced() {
  return matchMedia('(prefers-reduced-motion: reduce)').matches;
}

// The CSS minifier can shorten 340ms to .34s. WAAPI and Svelte both expect ms.
function duration(style: CSSStyleDeclaration, token: string) {
  const value = style.getPropertyValue(token).trim().toLowerCase();
  const unit = value.endsWith('ms') ? 1 : value.endsWith('s') ? 1000 : 0;
  const time = Number.parseFloat(value);
  return Number.isFinite(time) && time > 0 ? time * unit : 0;
}

// Unit step of a critically damped spring, normalized to reach 1 at one response.
const omega = 2 * Math.PI;
const settle = (t: number) => 1 - (1 + omega * t) * Math.exp(-omega * t);
export const springUI = (t: number) => settle(t) / settle(1);

// Svelte's bidirectional transition keeps t when interrupted and scales the
// remaining duration. No timers or event handlers delay the next action.
export function surface(node: Element, kind: Surface): TransitionConfig {
  const style = getComputedStyle(node);
  if (reduced()) {
    return { duration: duration(style, '--dur-fade'), css: (t) => `opacity: ${t}` };
  }
  const short = kind === 'fold' || kind === 'hint';
  return {
    duration: duration(style, short ? '--dur-reveal' : '--dur-ui'),
    easing: springUI,
    css(t, u) {
      switch (kind) {
        case 'scrim': return `opacity: ${t}`;
        case 'dialog': return `transform: scale(${1 - .045 * u})`;
        case 'hint': return `opacity: ${t}; transform: translateX(${-14 * u}px) scale(${1 - .025 * u})`;
        case 'fold': return `opacity: ${t}; transform: translateY(${-5 * u}px)`;
        case 'materials': return `opacity: ${t}; transform: scale(${1 - .05 * u})`;
        case 'dock': return `opacity: ${t}; transform: translateX(${8 * u}px) scale(${1 - .055 * u})`;
      }
    }
  };
}

type Position = [column: number, row: number];

// Track the played samples so reversing direction keeps the incoming velocity.
// The extra term has derivative 1 at t=0 and settles to 0 with the UI spring.
const shifts = new WeakMap<HTMLElement, { animation: Animation; samples: number[]; ms: number }>();

function shiftCard(node: HTMLElement, delta: number, ms: number) {
  const prior = shifts.get(node);
  let offset = delta;
  let velocity = 0;
  const steps = 30;
  if (prior?.animation.playState === 'running') {
    const progress = Number(prior.animation.currentTime) / prior.ms;
    const index = Math.min(steps - 1, Math.max(0, Math.floor(progress * steps)));
    const transform = getComputedStyle(node).transform;
    if (transform !== 'none') offset += new DOMMatrixReadOnly(transform).m42;
    velocity = (prior.samples[index + 1] - prior.samples[index]) * steps / prior.ms;
    prior.animation.cancel();
  }
  const samples = Array.from({ length: steps + 1 }, (_, i) => {
    const t = i / steps;
    return offset * (1 - springUI(t)) + velocity * ms * t * (1 - t) ** 2 * Math.exp(-omega * t);
  });
  const animation = node.animate(samples.map(y => ({ transform: 'translateY(' + y + 'px)' })), ms);
  shifts.set(node, { animation, samples, ms });
  animation.onfinish = animation.oncancel = () => {
    if (shifts.get(node)?.animation === animation) shifts.delete(node);
  };
}

// One observer per stack. Offset positions exclude the current animated translation
// and scrolling. A resize batch can include two opposite folds or a loader reply.
function watchStack(parent: HTMLElement) {
  const tops = new Map<HTMLElement, number>();
  const preference = matchMedia('(prefers-reduced-motion: reduce)');
  const cancel = () => {
    for (const item of tops.keys()) shifts.get(item)?.animation.cancel();
  };
  preference.addEventListener('change', cancel);
  let queued = false;
  function measure() {
    queued = false;
    const next = new Map<HTMLElement, number>();
    const first = parent.firstElementChild;
    if (!(first instanceof HTMLElement)) return;
    const start = first.offsetTop;
    for (const item of parent.children) {
      if (item instanceof HTMLElement) next.set(item, item.offsetTop - start);
    }
    const ms = preference.matches ? 0 : duration(getComputedStyle(parent), '--dur-reveal');
    for (const [item, top] of next) {
      const previous = tops.get(item);
      if (ms && previous !== undefined && top !== previous) shiftCard(item, previous - top, ms);
    }
    tops.clear();
    for (const [item, top] of next) tops.set(item, top);
  }
  const observer = new ResizeObserver(measure);
  return {
    observer, count: 0,
    // Invert a changed fold before the next animation frame. The resize
    // observer also handles async content that arrives after the toggle.
    schedule() {
      if (queued) return;
      queued = true;
      queueMicrotask(measure);
    },
    destroy() {
      observer.disconnect();
      preference.removeEventListener('change', cancel);
      cancel();
    }
  };
}

const stacks = new WeakMap<HTMLElement, ReturnType<typeof watchStack>>();

export function foldLayout(node: HTMLElement, collapsed: boolean | null) {
  const parent = node.parentElement;
  if (collapsed === null || !parent) return;
  const stack = stacks.get(parent) ?? watchStack(parent);
  stacks.set(parent, stack);
  stack.count++;
  stack.observer.observe(node);
  stack.schedule();
  return {
    update: stack.schedule,
    destroy() {
      stack.observer.unobserve(node);
      if (--stack.count === 0) {
        stack.destroy();
        stacks.delete(parent);
      }
    }
  };
}

// Animate a stable container. A mid-flight navigation inherits its displayed
// transform and alpha before the old animation is cancelled.
export function navigatePane(node: HTMLElement, initial: Position) {
  let previous = initial;
  let animation: Animation | undefined;
  const preference = matchMedia('(prefers-reduced-motion: reduce)');
  const cancel = () => animation?.cancel();
  preference.addEventListener('change', cancel);
  return {
    update(next: Position) {
      const x = Math.sign(next[0] - previous[0]);
      const y = x ? 0 : Math.sign(next[1] - previous[1]);
      previous = next;
      if (!x && !y) return;
      const style = getComputedStyle(node);
      const interrupted = animation?.playState === 'running';
      const from: Keyframe = { opacity: interrupted ? style.opacity : .82 };
      const to: Keyframe = { opacity: 1 };
      const simple = preference.matches;
      if (!simple) {
        from.transform = interrupted ? style.transform : `translate(${x * 12}px, ${y * 9}px)`;
        to.transform = 'none';
      }
      cancel();
      animation = node.animate([from, to], {
        duration: duration(style, simple ? '--dur-fade' : '--dur-ui'),
        easing: style.getPropertyValue(simple ? '--ease-out' : '--spring-ui').trim()
      });
    },
    destroy() {
      preference.removeEventListener('change', cancel);
      cancel();
    }
  };
}

// Arrows only move focus. Do not navigate away from a form until activation.
export function arrowFocus(node: HTMLElement, axis: 'vertical' | 'horizontal') {
  const prev = axis === 'vertical' ? 'ArrowUp' : 'ArrowLeft';
  const next = axis === 'vertical' ? 'ArrowDown' : 'ArrowRight';
  function onKey(e: KeyboardEvent) {
    if (e.defaultPrevented || e.altKey || e.metaKey || e.ctrlKey || e.shiftKey || e.isComposing ||
        !(e.target instanceof HTMLElement) || ![prev, next, 'Home', 'End'].includes(e.key)) return;
    const selector = e.target.matches('.pcl-nav-item') ? '.pcl-nav-item:enabled' :
      e.target.matches('.refresh') ? '.refresh:enabled' : 'button:enabled, a[href]';
    const items = Array.from(node.querySelectorAll<HTMLElement>(selector))
      .filter(item => !item.closest('[inert]') && item.tabIndex >= 0 && item.getClientRects().length);
    const index = items.indexOf(e.target);
    if (index < 0) return;
    e.preventDefault();
    const to = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 :
      (index + items.length + (e.key === next ? 1 : -1)) % items.length;
    items[to].focus();
  }
  node.addEventListener('keydown', onKey);
  return { destroy: () => node.removeEventListener('keydown', onKey) };
}
