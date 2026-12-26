import { Mesh, type BufferGeometry, type Material } from 'three';
import type { SkinObject } from './vendor/skinview3d/model';
import { createVoxelLayer } from './vendor/bucciafico/Voxelizer.js';

/** Attach voxel geometry alongside each matching outer box, sharing its material. */
export function addSkinVoxels(skin: SkinObject, canvas: HTMLCanvasElement) {
  const context = canvas.getContext('2d', { willReadFrequently: true });
  if (!context || canvas.width !== 64 || canvas.height !== 64) return null;
  const texture = { image: context.getImageData(0, 0, 64, 64) };
  const arm = skin.modelType === 'slim' ? 3 : 4;
  const parts = [
    [skin.head, 32, 0, 8, 8, 8],
    [skin.body, 16, 32, 8, 12, 4],
    [skin.rightArm, 40, 32, arm, 12, 4],
    [skin.leftArm, 48, 48, arm, 12, 4],
    [skin.rightLeg, 0, 32, 4, 12, 4],
    [skin.leftLeg, 0, 48, 4, 12, 4]
  ] as const;
  const layers: { mesh: Mesh; flat: Mesh; wasVisible: boolean }[] = [];

  function dispose() {
    for (const { mesh, flat, wasVisible } of layers) {
      mesh.removeFromParent();
      mesh.geometry.dispose();
      flat.visible = wasVisible;
    }
    layers.length = 0;
  }

  try {
    for (const [part, x, y, w, h, d] of parts) {
      const flat = part.outerLayer;
      if (!(flat instanceof Mesh) || !flat.parent) continue;
      const geometry = createVoxelLayer(texture, { uv: { outer: { x, y } }, size: { w, h, d } });
      if (!geometry) continue;
      const mesh = new Mesh<BufferGeometry, Material | Material[]>(geometry, flat.material);
      mesh.position.copy(flat.position);
      mesh.quaternion.copy(flat.quaternion);
      mesh.name = 'voxel-outer';
      layers.push({ mesh, flat, wasVisible: flat.visible });
      flat.parent.add(mesh);
      flat.visible = false;
    }
    return layers.length ? { dispose } : null;
  } catch (error) {
    dispose();
    throw error;
  }
}
