import type { BufferGeometry } from 'three';

export function createVoxelLayer(
  texture: { image: ImageData },
  part: { uv: { outer: { x: number; y: number } }; size: { w: number; h: number; d: number } }
): BufferGeometry | null;
