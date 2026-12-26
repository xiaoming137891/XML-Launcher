// Only the editor converts the old two-column layout to grid cells. Until
// the first edit, the homepage retains its exact responsive width and order.
export const units = 12;
export const blocks = ['account', 'launch', 'library'] as const;
export type Block = typeof blocks[number];
export type Rect = { x: number; y: number; w: number; h: number };
export type Grid = Record<Block, Rect>;
export type HomeLayout = { side: 'left' | 'right'; width: number | null; blocks?: Grid };
export const defaultLayout = (): HomeLayout => ({ side: 'left', width: null });
export const minWidth = (id: Block) => id === 'library' ? 5 : 3;
export const minHeight = 5;

export function toGrid(layout: HomeLayout): Grid {
  if (layout.blocks) return layout.blocks;
  const w = Math.round((layout.width ?? 26) * units / 100);
  const x = layout.side === 'left' ? 0 : units - w;
  return {
    account: { x, y: 0, w, h: 5 },
    launch: { x, y: 5, w, h: 7 },
    library: { x: x ? 0 : w, y: 0, w: units - w, h: units }
  };
}

export function area(r: Rect) {
  return `${r.y + 1} / ${r.x + 1} / span ${r.h} / span ${r.w}`;
}

export function sameRect(a: Rect, b: Rect) {
  return a.x === b.x && a.y === b.y && a.w === b.w && a.h === b.h;
}

function limit(n: number, min: number, max: number) {
  return Math.max(min, Math.min(max, Math.round(n)));
}

// Anchor the outer corner, leaving a reachable handle even on right/bottom edges.
export function handles(r: Rect) {
  return { left: r.x * 2 + r.w > units, top: r.y * 2 + r.h > units };
}

export function resize(id: Block, r: Rect, dw: number, dh: number): Rect {
  const { left, top } = handles(r);
  const w = limit(r.w + dw, minWidth(id), left ? r.x + r.w : units - r.x);
  const h = limit(r.h + dh, minHeight, top ? r.y + r.h : units - r.y);
  return { x: left ? r.x + r.w - w : r.x, y: top ? r.y + r.h - h : r.y, w, h };
}

export function translate(r: Rect, dx: number, dy: number): Rect {
  return { ...r, x: limit(r.x + dx, 0, units - r.w), y: limit(r.y + dy, 0, units - r.h) };
}

type Box = { left: number; top: number; right: number; bottom: number };

function spaces(r: Rect): Box[] {
  const all = { left: 0, top: 0, right: units, bottom: units };
  return [
    { ...all, right: r.x }, { ...all, left: r.x + r.w },
    { ...all, bottom: r.y }, { ...all, top: r.y + r.h }
  ];
}

function fit(id: Block, r: Rect, box: Box) {
  const w = Math.min(r.w, box.right - box.left);
  const h = Math.min(r.h, box.bottom - box.top);
  if (w < minWidth(id) || h < minHeight) return;
  const x = limit(r.x, box.left, box.right - w);
  const y = limit(r.y, box.top, box.bottom - h);
  const cost = Math.abs(x - r.x) + Math.abs(y - r.y) + 5 * (r.w - w + r.h - h);
  return { rect: { x, y, w, h }, cost };
}

// With three panels, each neighbour is on one side of the active panel,
// and a single horizontal or vertical line separates the two neighbours.
// Enumerate those lines only when a grid cell changes. Prefer preserving
// sizes over moving a neighbouring panel, and never accept overlaps.
export function place(grid: Grid, id: Block, next: Rect): Grid | null {
  if (sameRect(grid[id], next)) return grid;
  const [a, b] = blocks.filter(k => k !== id);
  const free = spaces(next);
  let best: Grid | null = null;
  let cost = Infinity;
  function consider(first: Box, second: Box) {
    const p = fit(a, grid[a], first);
    if (!p || p.cost >= cost) return;
    const q = fit(b, grid[b], second);
    if (!q || p.cost + q.cost >= cost) return;
    cost = p.cost + q.cost;
    best = { ...grid, [id]: next, [a]: p.rect, [b]: q.rect };
  }
  for (const p of free) {
    for (const q of free) {
      for (let line = 3; line <= units - 3; line++) {
        const left = { ...p, right: Math.min(p.right, line) };
        const right = { ...q, left: Math.max(q.left, line) };
        consider(left, right);
        consider(right, left);
        if (line < minHeight || line > units - minHeight) continue;
        const top = { ...p, bottom: Math.min(p.bottom, line) };
        const bottom = { ...q, top: Math.max(q.top, line) };
        consider(top, bottom);
        consider(bottom, top);
      }
    }
  }
  return best;
}
