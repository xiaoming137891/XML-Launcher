import type { BufferGeometry } from 'three';

export function getUV(x: number, y: number, w: number, h: number, imgW?: number, imgH?: number): {
  u0: number; u1: number; v0: number; v1: number
};
export function applySkinUVs(
  geometry: BufferGeometry, x: number, y: number, w: number, h: number, d: number, imgW?: number, imgH?: number
): void;
export function detectSlimSkin(image: HTMLImageElement): boolean;
