import type { SkinAppearance } from './skin-scene';

const WIDTH = 90;
const HEIGHT = 123;

type Thumbnail = Omit<SkinAppearance, 'cape'>;
type SkinScene = ReturnType<typeof import('./skin-scene').createSkinScene>;
type Card = {
  node: HTMLElement;
  appearance: Thumbnail;
  visible: boolean;
  request?: AbortController;
  url?: string;
};

export function createSkinThumbnails() {
  const cards = new Map<Element, Card>();
  const pending = new Set<Card>();
  let renderer: Promise<SkinScene | null> | undefined;
  let observer: IntersectionObserver | undefined;
  let working = false;
  let disposed = false;

  function clear(card: Card) {
    pending.delete(card);
    card.request?.abort();
    card.request = undefined;
    card.node.replaceChildren();
    card.node.removeAttribute('data-thumbnail-ready');
    if (card.url) URL.revokeObjectURL(card.url);
    card.url = undefined;
  }

  async function openRenderer() {
    try {
      const { createSkinScene } = await import('./skin-scene');
      if (disposed) return null;
      const scene = createSkinScene({ distance: 3.65, pixelRatio: 1, capture: true });
      scene.setSize(WIDTH, HEIGHT);
      scene.rotation.set(0.04, 0.22, 0);
      return scene;
    } catch {
      // When WebGL is unavailable, the existing texture avatar remains usable.
      return null;
    }
  }

  async function render(card: Card, request: AbortController) {
    const scene = await (renderer ??= openRenderer());
    if (!scene || request.signal.aborted) return;
    await scene.setAppearance(card.appearance, request.signal);
    if (request.signal.aborted) return;
    scene.draw();
    const blob = await new Promise<Blob | null>(resolve => scene.canvas.toBlob(resolve, 'image/png'));
    if (!blob || request.signal.aborted) return;
    const image = document.createElement('img');
    image.alt = '';
    image.decoding = 'async';
    card.url = URL.createObjectURL(blob);
    image.src = card.url;
    await image.decode();
    if (request.signal.aborted) return;
    card.node.replaceChildren(image);
    card.node.dataset.thumbnailReady = '';
  }

  async function run() {
    if (working || disposed) return;
    working = true;
    try {
      for (const card of pending) {
        pending.delete(card);
        const request = new AbortController();
        card.request = request;
        try {
          await render(card, request);
        } catch {
          // A broken texture leaves its avatar visible without stopping the queue.
          if (card.request === request) clear(card);
        } finally {
          if (card.request === request) card.request = undefined;
        }
      }
    } finally {
      working = false;
      if (!cards.size) releaseRenderer();
    }
  }

  function releaseRenderer() {
    const previous = renderer;
    renderer = undefined;
    void previous?.then(scene => scene?.dispose());
  }

  function enqueue(card: Card) {
    pending.add(card);
    void run();
  }

  function observe(node: HTMLElement, appearance: Thumbnail) {
    if (typeof IntersectionObserver === 'undefined' || disposed) return;
    observer ??= new IntersectionObserver(entries => {
      for (const entry of entries) {
        const card = cards.get(entry.target);
        if (!card || card.visible === entry.isIntersecting) continue;
        card.visible = entry.isIntersecting;
        if (card.visible) enqueue(card);
        else clear(card);
      }
    }, { rootMargin: '112px' });
    const card: Card = { node, appearance, visible: false };
    cards.set(node, card);
    observer.observe(node);
    return {
      update(next: Thumbnail) {
        if (card.appearance.skin === next.skin && card.appearance.model === next.model) return;
        clear(card);
        card.appearance = next;
        if (card.visible) enqueue(card);
      },
      destroy() {
        observer?.unobserve(node);
        cards.delete(node);
        clear(card);
        if (!cards.size && !working) releaseRenderer();
      }
    };
  }

  function destroy() {
    disposed = true;
    observer?.disconnect();
    for (const card of cards.values()) clear(card);
    cards.clear();
    releaseRenderer();
  }

  return { observe, destroy };
}
