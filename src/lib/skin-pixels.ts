import { inferModelType, loadImage, loadSkinToCanvas } from 'skinview-utils';

export type SkinModel = 'classic' | 'slim';
export type SkinModelChoice = SkinModel | 'auto';

export function normalizeSkin(canvas: HTMLCanvasElement, image: HTMLImageElement, preserveOuter = false) {
  if (preserveOuter && image.width === 64 && image.height === 64) {
    // The normalizer removes all overlays on fully opaque images, including
    // intentional patterns. Keep the original 64×64 pixels when requested.
    const context = canvas.getContext('2d', { willReadFrequently: true });
    if (!context) throw new Error('无法读取皮肤贴图');
    canvas.width = image.width;
    canvas.height = image.height;
    context.drawImage(image, 0, 0);
  } else {
    // Includes conversion of old 64×32 skins and their mirrored limbs.
    loadSkinToCanvas(canvas, image);
  }
}

export function detectSkinModel(canvas: HTMLCanvasElement, sourceHeight: number): SkinModel {
  if (sourceHeight === 32) return 'classic';
  return inferModelType(canvas) === 'slim' ? 'slim' : 'classic';
}

/** Account application can still resolve Auto if WebGL is unavailable. */
export async function inspectSkinModel(url: string): Promise<SkinModel> {
  const image = await loadImage(url);
  const canvas = document.createElement('canvas');
  try {
    normalizeSkin(canvas, image);
    return detectSkinModel(canvas, image.height);
  } finally {
    canvas.width = canvas.height = 0;
  }
}
