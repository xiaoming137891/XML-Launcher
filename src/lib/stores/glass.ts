import { writable } from 'svelte/store';
import { hint } from './hint';

type Kit = typeof import('$lib/glass');
const current = writable<Kit | null>(null);
export const glass = { subscribe: current.subscribe };

// Keep the entire React graph (including its stylesheet) behind one client-only import.
export function watchGlass() {
  const root = document.documentElement;
  const solid = matchMedia('(prefers-reduced-transparency: reduce), (prefers-contrast: more), (forced-colors: active)');
  let requested = false;
  let disposed = false;
  let revision = 0;
  function sync() {
    // The upstream tab bar and alert have fixed type. Preserve the user's larger text.
    const large = parseFloat(getComputedStyle(document.body).fontSize) > 16;
    const enabled = root.dataset.liquidGlass === 'true' && !solid.matches && !large;
    if (requested === enabled) {
      if (enabled) {
        document.querySelectorAll('[data-xml-glass] [data-glass-host]').forEach(node => {
          node.dispatchEvent(new Event('glass-measure'));
        });
      }
      return;
    }
    requested = enabled;
    const id = ++revision;
    if (!enabled) {
      current.set(null);
      return;
    }
    void import('$lib/glass').then(kit => {
      if (!disposed && revision === id) current.set(kit);
    }).catch(() => {
      if (!disposed && revision === id) hint('error', '液态玻璃组件加载失败，请重新开启或重启启动器。');
    });
  }
  // applyVisual always sets data-ui-mode when applying custom typography.
  // Ignore style mutations from scroll locking and the engine's own measurements.
  const observer = new MutationObserver(sync);
  observer.observe(root, { attributes: true, attributeFilter: ['data-liquid-glass', 'data-density', 'data-ui-enabled', 'data-system-dark', 'data-ui-mode', 'data-ui-icon-slots'] });
  solid.addEventListener('change', sync);
  sync();
  return () => {
    disposed = true;
    observer.disconnect();
    solid.removeEventListener('change', sync);
    current.set(null);
  };
}
