import { loadCapeToCanvas, loadImage } from 'skinview-utils';
import {
  AmbientLight, CanvasTexture, DirectionalLight, Group, Mesh, NearestFilter,
  PerspectiveCamera, Scene, SRGBColorSpace, WebGLRenderer,
  type BufferGeometry, type Material
} from 'three';
import { PlayerObject } from './vendor/skinview3d/model';
import { detectSkinModel, normalizeSkin, type SkinModel, type SkinModelChoice } from './skin-pixels';

export type SkinVoxelStatus = 'loading' | 'shown' | 'empty' | 'unavailable';

export interface SkinAppearance {
  skin: string;
  cape?: string;
  model: SkinModelChoice;
  preserveOuter?: boolean;
}

interface SceneOptions {
  distance: number;
  pixelRatio: number;
  capture?: boolean;
  onVoxelStatus?(status: SkinVoxelStatus | null): void;
}

function makeTexture() {
  const texture = new CanvasTexture(document.createElement('canvas'));
  texture.minFilter = NearestFilter;
  texture.magFilter = NearestFilter;
  texture.generateMipmaps = false;
  texture.colorSpace = SRGBColorSpace;
  return texture;
}

export function createSkinScene({ distance, pixelRatio, capture = false, onVoxelStatus }: SceneOptions) {
  const renderer = new WebGLRenderer({
    alpha: true,
    antialias: true,
    powerPreference: 'low-power',
    preserveDrawingBuffer: capture
  });
  renderer.setClearColor(0x000000, 0);
  renderer.setPixelRatio(pixelRatio);
  renderer.outputColorSpace = SRGBColorSpace;

  const scene = new Scene();
  const camera = new PerspectiveCamera(34, 1, 0.1, 100);
  camera.position.z = distance;
  const modelPivot = new Group();
  const player = new PlayerObject();
  player.skin.visible = false;
  player.backEquipment = null;
  player.scale.setScalar(0.055);
  modelPivot.add(player);
  scene.add(modelPivot);

  const ambient = new AmbientLight(0xffffff, 1.45);
  const key = new DirectionalLight(0xffffff, 1.1);
  key.position.set(2.5, 3.5, 4);
  const fill = new DirectionalLight(0xffffff, 0.3);
  fill.position.set(-2, 1.5, 3);
  scene.add(ambient, key, fill);

  const skinTexture = makeTexture();
  const capeTexture = makeTexture();
  player.skin.map = skinTexture;
  player.cape.map = capeTexture;
  let disposed = false;
  let sourceSkin: { url: string; image: HTMLImageElement } | undefined;
  let sourceCape = '';
  let preserved = false;
  let inferred: SkinModel | undefined;
  let voxelEnabled = false;
  let loadId = 0;
  let voxelizer: typeof import('./skin-voxels') | undefined;
  let voxelLayer: ReturnType<typeof import('./skin-voxels').addSkinVoxels> = null;

  function removeVoxels() {
    voxelLayer?.dispose();
    voxelLayer = null;
  }

  function refreshVoxels() {
    removeVoxels();
    if (!voxelEnabled || !voxelizer || !sourceSkin) return;
    try {
      voxelLayer = voxelizer.addSkinVoxels(player.skin, skinTexture.image);
      onVoxelStatus?.(voxelLayer ? 'shown' : 'empty');
    } catch {
      onVoxelStatus?.('unavailable');
    }
  }

  function setVoxelized(enabled: boolean) {
    if (disposed || voxelEnabled === enabled) return;
    voxelEnabled = enabled;
    const request = ++loadId;
    if (!enabled) {
      removeVoxels();
      onVoxelStatus?.(null);
      return;
    }
    onVoxelStatus?.('loading');
    if (voxelizer) {
      refreshVoxels();
      return;
    }
    void import('./skin-voxels').then(module => {
      if (disposed || request !== loadId) return;
      voxelizer = module;
      refreshVoxels();
    }).catch(() => {
      if (!disposed && request === loadId) onVoxelStatus?.('unavailable');
    });
  }

  async function setAppearance({ skin, cape = '', model, preserveOuter = false }: SkinAppearance, signal: AbortSignal) {
    const [skinImage, capeImage] = await Promise.all([
      sourceSkin?.url === skin ? sourceSkin.image : loadImage(skin),
      cape && cape !== sourceCape ? loadImage(cape) : null
    ]);
    if (disposed || signal.aborted) return;
    const changed = sourceSkin?.url !== skin || preserveOuter !== preserved;
    if (changed) {
      normalizeSkin(skinTexture.image, skinImage, preserveOuter);
      skinTexture.needsUpdate = true;
      sourceSkin = { url: skin, image: skinImage };
      preserved = preserveOuter;
      inferred = undefined;
    }
    if (capeImage) {
      loadCapeToCanvas(capeTexture.image, capeImage);
      capeTexture.needsUpdate = true;
    }
    if (!cape && sourceCape) {
      capeTexture.image.width = capeTexture.image.height = 0;
      // Disposing this reusable Texture releases the GPU upload until a cape is set again.
      capeTexture.dispose();
    }
    sourceCape = cape;
    const resolved = model === 'auto' ? inferred ??= detectSkinModel(skinTexture.image, skinImage.height) : model;
    const modelType = resolved === 'slim' ? 'slim' : 'default';
    const changedModel = player.skin.modelType !== modelType;
    if (player.skin.modelType !== modelType) player.skin.modelType = modelType;
    player.skin.visible = true;
    player.backEquipment = cape ? 'cape' : null;
    if (changed || changedModel) refreshVoxels();
    return resolved;
  }

  return {
    canvas: renderer.domElement,
    rotation: modelPivot.rotation,
    camera,
    setSize(width: number, height: number) {
      renderer.setSize(width, height, false);
      camera.aspect = width / height;
      camera.updateProjectionMatrix();
    },
    setAppearance,
    setVoxelized,
    draw() {
      if (!disposed) renderer.render(scene, camera);
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      sourceSkin = undefined;
      removeVoxels();
      const geometries = new Set<BufferGeometry>();
      const materials = new Set<Material>();
      player.traverse(object => {
        if (!(object instanceof Mesh)) return;
        geometries.add(object.geometry);
        const material = object.material;
        for (const entry of Array.isArray(material) ? material : [material]) materials.add(entry);
      });
      for (const geometry of geometries) geometry.dispose();
      for (const material of materials) material.dispose();
      skinTexture.dispose();
      capeTexture.dispose();
      skinTexture.image.width = skinTexture.image.height = 0;
      capeTexture.image.width = capeTexture.image.height = 0;
      renderer.dispose();
      renderer.forceContextLoss();
      renderer.domElement.remove();
      renderer.domElement.width = 0;
      renderer.domElement.height = 0;
    }
  };
}
