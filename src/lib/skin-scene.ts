import { loadCapeToCanvas, loadImage, loadSkinToCanvas } from 'skinview-utils';
import {
  AmbientLight, CanvasTexture, DirectionalLight, Group, Mesh, NearestFilter,
  PerspectiveCamera, Scene, SRGBColorSpace, WebGLRenderer,
  type BufferGeometry, type Material
} from 'three';
import { PlayerObject } from './vendor/skinview3d/model';

export type SkinModel = 'classic' | 'slim';

export interface SkinAppearance {
  skin: string;
  cape?: string;
  model: SkinModel;
}

interface SceneOptions {
  distance: number;
  pixelRatio: number;
  capture?: boolean;
}

function makeTexture() {
  const texture = new CanvasTexture(document.createElement('canvas'));
  texture.minFilter = NearestFilter;
  texture.magFilter = NearestFilter;
  texture.generateMipmaps = false;
  texture.colorSpace = SRGBColorSpace;
  return texture;
}

export function createSkinScene({ distance, pixelRatio, capture = false }: SceneOptions) {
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

  async function setAppearance({ skin, cape, model }: SkinAppearance, signal: AbortSignal) {
    const [skinImage, capeImage] = await Promise.all([
      loadImage(skin),
      cape ? loadImage(cape) : null
    ]);
    if (disposed || signal.aborted) return;
    loadSkinToCanvas(skinTexture.image, skinImage);
    if (capeImage) loadCapeToCanvas(capeTexture.image, capeImage);
    skinTexture.needsUpdate = true;
    if (capeImage) capeTexture.needsUpdate = true;
    const modelType = model === 'slim' ? 'slim' : 'default';
    if (player.skin.modelType !== modelType) player.skin.modelType = modelType;
    player.skin.visible = true;
    player.backEquipment = capeImage ? 'cape' : null;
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
    draw() {
      if (!disposed) renderer.render(scene, camera);
    },
    dispose() {
      if (disposed) return;
      disposed = true;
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
      renderer.dispose();
      renderer.forceContextLoss();
      renderer.domElement.remove();
      renderer.domElement.width = 0;
      renderer.domElement.height = 0;
    }
  };
}
