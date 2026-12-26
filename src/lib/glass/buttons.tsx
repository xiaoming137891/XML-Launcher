import { memo, useLayoutEffect } from 'react';
import { createPortal } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { GlassLayer, type GlassMaterial } from '@/components/liquid-glass';

// Keep the launcher's native buttons, including form submission, bind:this,
// keyboard focus and any Svelte-owned labels. React owns only the glass.
const lightEdge = {
  shadow: .32, shadowOffset: .5, bevel: .62, rimWidth: .75,
  inner: .36, fresnel: .58, reflection: .72, caustic: .55, mirror: 0
};

const ButtonLayer = memo(function ButtonLayer({ host, material }: { host: HTMLElement; material: GlassMaterial }) {
  useLayoutEffect(() => {
    // Portals append. GlassLayer belongs before the button's existing content.
    const layer = host.querySelector(':scope > canvas[aria-hidden]');
    if (layer) host.prepend(layer);
    host.dataset.glassHost = 'action';
    return () => { delete host.dataset.glassHost; };
  }, [host]);
  return <GlassLayer material={material} surface="liquid" optics={lightEdge} pull={false}
    blur={6} backdrop=".my-card, .dialog" />;
});

// One React root for all native actions. Long scroll panes only pay for
// visible controls. GlassLayer itself shares the kit's WebGL renderer.
export function createButtonLayers() {
  const root = createRoot(document.createDocumentFragment());
  const materials = new WeakMap<HTMLElement, 'auto' | 'tinted'>();
  const visible = new Map<HTMLElement, number>();
  const retiring = new Map<HTMLElement, number>();
  let nextKey = 0;
  let pending = false;
  let disposed = false;
  let frosted = document.documentElement.dataset.uiCategory === 'glass';

  function render() {
    if (pending || disposed) return;
    pending = true;
    queueMicrotask(() => {
      pending = false;
      if (disposed) return;
      root.render(Array.from(visible, ([host, key]) => {
        // Tinted glass keeps its lighting and press response without taking a
        // new picture of a moving pane on every scroll event.
        const clear = frosted && materials.get(host) === 'auto';
        return createPortal(<ButtonLayer host={host} material={clear ? 'clear' : 'tinted'} />, host, key);
      }));
    });
  }

  const observer = new IntersectionObserver(entries => {
    if (disposed) return;
    let changed = false;
    for (const entry of entries) {
      const host = entry.target as HTMLElement;
      if (entry.isIntersecting && host.isConnected && materials.has(host)) {
        clearTimeout(retiring.get(host));
        retiring.delete(host);
        if (!visible.has(host)) {
          visible.set(host, ++nextKey);
          changed = true;
        }
      } else if (visible.has(host) && !retiring.has(host)) {
        // The kit immediately stops drawing offscreen. Keep the same canvas
        // for a short reversal instead of destroying and recreating it.
        retiring.set(host, window.setTimeout(() => {
          retiring.delete(host);
          if (visible.delete(host)) render();
        }, 240));
      }
    }
    if (changed) render();
  });
  return {
    add(host: HTMLElement, material: 'auto' | 'tinted') {
      const surface = host.closest('[data-glass-scroll], .dialog');
      materials.set(host, surface?.hasAttribute('data-glass-scroll') ? 'tinted' : material);
      observer.observe(host);
      return () => {
        materials.delete(host);
        observer.unobserve(host);
        clearTimeout(retiring.get(host));
        retiring.delete(host);
        if (visible.delete(host)) render();
      };
    },
    refresh() {
      const next = document.documentElement.dataset.uiCategory === 'glass';
      if (next !== frosted) {
        frosted = next;
        render();
      }
    },
    destroy() {
      disposed = true;
      observer.disconnect();
      retiring.forEach(timer => clearTimeout(timer));
      retiring.clear();
      visible.clear();
      root.unmount();
    }
  };
}
