import { readonly, writable } from 'svelte/store';
import { hint } from './hint';

type Kit = typeof import('$lib/glass');
const current = writable<Kit | null>(null);
const navigation = writable<Kit | null>(null);
const dialogs = writable<Kit | null>(null);
const pending = writable(false);
export const glass = readonly(current);
export const glassNavigation = readonly(navigation);
export const glassDialogs = readonly(dialogs);
export const preparingGlass = readonly(pending);
let layers: ReturnType<Kit['createButtonLayers']> | undefined;

// Explicit opt-in keeps links, list rows and destructive actions lightweight.
export function glassButton(node: HTMLElement, material: 'auto' | 'tinted' = 'auto') {
  let remove: (() => void) | undefined;
  const unsubscribe = current.subscribe(kit => {
    remove?.();
    remove = kit ? layers?.add(node, material) : undefined;
  });
  return { destroy() { unsubscribe(); remove?.(); } };
}

// Keep the entire React graph (including its stylesheet) behind one client-only import.
export function watchGlass() {
  const root = document.documentElement;
  const solid = matchMedia('(prefers-reduced-transparency: reduce), (prefers-contrast: more), (forced-colors: active)');
  let session: AbortController | undefined;
  let measure = 0;
  function disable() {
    session?.abort();
    session = undefined;
    cancelAnimationFrame(measure);
    measure = 0;
    pending.set(false);
    navigation.set(null);
    dialogs.set(null);
    current.set(null);
    layers?.destroy();
    layers = undefined;
  }

  async function enable(signal: AbortSignal) {
    const kit = await import('$lib/glass');
    // Never replace a focused button, a held tab or an open dialog mid-action.
    async function ready(stage: Parameters<Kit['prepareGlass']>[0], busy: string) {
      if (signal.aborted) return false;
      await kit.prepareGlass(stage, signal);
      while (!signal.aborted && document.querySelector(busy)) {
        await new Promise(resolve => window.setTimeout(resolve, 120));
      }
      return !signal.aborted;
    }

    if (!await ready('actions', ':is(.library-tools, .version-buttons, .vactions):is(:focus-within, :active)')) return;
    layers = kit.createButtonLayers();
    current.set(kit);
    if (!await ready('navigation', '.titlebar nav:is(:focus-within, :active, .selection-held)')) return;
    navigation.set(kit);
    pending.set(false);
    if (await ready('dialog', '[aria-modal="true"], dialog[open]')) dialogs.set(kit);
  }

  function refresh() {
    measure = 0;
    layers?.refresh();
    document.querySelectorAll('[data-glass-host]').forEach(node => {
      node.dispatchEvent(new Event('glass-measure'));
    });
  }
  function sync() {
    // The upstream tab bar and alert have fixed type. Preserve the user's larger text.
    const enabled = root.dataset.liquidGlass === 'true' && !solid.matches &&
      parseFloat(getComputedStyle(document.body).fontSize) <= 16;
    if (!enabled) {
      if (session) disable();
    } else if (session) {
      if (layers && !measure) measure = requestAnimationFrame(refresh);
    } else {
      session = new AbortController();
      const { signal } = session;
      pending.set(true);
      void enable(signal).catch(() => {
        if (signal.aborted) return;
        pending.set(false);
        hint('error', '部分液态玻璃效果未能加载，仍可使用普通控件。');
      });
    }
  }
  // applyVisual always sets data-ui-mode when applying custom typography.
  // Ignore style mutations from scroll locking and the engine's own measurements.
  const observer = new MutationObserver(sync);
  observer.observe(root, { attributes: true, attributeFilter: ['data-liquid-glass', 'data-density', 'data-ui-enabled', 'data-ui-category', 'data-system-dark', 'data-ui-mode', 'data-ui-icon-slots'] });
  solid.addEventListener('change', sync);
  sync();
  return () => {
    observer.disconnect();
    solid.removeEventListener('change', sync);
    disable();
  };
}
