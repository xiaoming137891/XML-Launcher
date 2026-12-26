import type { Texture } from 'three';

type Three = Pick<typeof import('three'),
  'TextureLoader' | 'DataTexture' | 'SRGBColorSpace' | 'NearestFilter' |
  'NearestMipmapLinearFilter' | 'ClampToEdgeWrapping' | 'RGBAFormat'
>;

/** Owns the decoded images and GPU textures for one projection build. */
export function createPreviewTextures(three: Three) {
  const loader = new three.TextureLoader();
  const textures = new Map<string, Texture>();
  let disposed = false;

  const keep = (url: string, texture: Texture) => {
    if (disposed) texture.dispose();
    else textures.set(url, texture);
  };

  async function load(urls: Set<string>) {
    await Promise.all([...urls].map(url => new Promise<void>(resolve => {
      loader.load(url, texture => {
        if (!disposed) {
          texture.colorSpace = three.SRGBColorSpace;
          texture.magFilter = three.NearestFilter;
          texture.minFilter = three.NearestMipmapLinearFilter;
          texture.generateMipmaps = true;
          // Animated vertical atlases show the first frame in a static preview.
          const { width, height } = texture.image;
          if (height > width && height % width === 0) {
            texture.repeat.y = width / height;
            texture.offset.y = 1 - texture.repeat.y;
          }
          texture.wrapS = three.ClampToEdgeWrapping;
          texture.wrapT = three.ClampToEdgeWrapping;
          texture.needsUpdate = true;
        }
        keep(url, texture);
        resolve();
      }, undefined, () => {
        if (!disposed) {
          const texture = new three.DataTexture(new Uint8Array([255, 47, 160, 255]), 1, 1, three.RGBAFormat);
          texture.needsUpdate = true;
          keep(url, texture);
        }
        resolve();
      });
    })));
  }

  return {
    load,
    get: (url: string) => textures.get(url),
    dispose() {
      disposed = true;
      for (const texture of textures.values()) texture.dispose();
      textures.clear();
    }
  };
}
