/**
 * 用同一个离屏 WebGL 渲染器批量生成皮肤库的 3D 全身缩略图。
 * 注意：只在浏览器 onMount 后调用；不会在 SSR 阶段导入 three。
 */
export interface ThumbSkin {
  key: string;
  data: string;
  model: 'classic' | 'slim' | string;
}

type Three = typeof import('three');
type UVRect = { x: number; y: number; w: number; h: number };

const cache = new Map<string, string>();

function cacheKey(item: ThumbSkin): string {
  return `${item.key}|${item.model}|${item.data.length}|${item.data.slice(-48)}`;
}

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('缩略图纹理解码失败'));
    img.src = src;
  });
}

function faceRects(ox: number, oy: number, w: number, h: number, d: number) {
  return {
    top: { x: ox + d, y: oy, w, h: d },
    bottom: { x: ox + d + w, y: oy, w, h: d },
    right: { x: ox, y: oy + d, w: d, h },
    front: { x: ox + d, y: oy + d, w, h },
    left: { x: ox + d + w, y: oy + d, w: d, h },
    back: { x: ox + d + w + d, y: oy + d, w, h }
  };
}

function addBox(
  T: Three,
  parent: any,
  texture: any,
  texW: number,
  texH: number,
  ox: number,
  oy: number,
  w: number,
  h: number,
  d: number,
  pos: [number, number, number],
  overlay = false,
  extra = 0
) {
  const group = new T.Group();
  group.position.set(pos[0], pos[1], pos[2]);
  const bw = w + extra;
  const bh = h + extra;
  const bd = d + extra;
  const rects = faceRects(ox, oy, w, h, d);
  const mat = new T.MeshLambertMaterial({
    map: texture,
    transparent: true,
    alphaTest: 0.02,
    side: T.FrontSide,
    depthWrite: !overlay,
    polygonOffset: overlay,
    polygonOffsetFactor: overlay ? -1 : 0,
    polygonOffsetUnits: overlay ? -1 : 0
  });
  const face = (
    width: number,
    height: number,
    rect: UVRect,
    px: number,
    py: number,
    pz: number,
    ry: number
  ) => {
    const geo = new T.PlaneGeometry(width, height);
    const uv = geo.attributes.uv;
    const u1 = rect.x / texW;
    const u2 = (rect.x + rect.w) / texW;
    const v1 = 1 - (rect.y + rect.h) / texH;
    const v2 = 1 - rect.y / texH;
    uv.setXY(0, u1, v2);
    uv.setXY(1, u2, v2);
    uv.setXY(2, u1, v1);
    uv.setXY(3, u2, v1);
    uv.needsUpdate = true;
    const m = new T.Mesh(geo, mat);
    m.position.set(px, py, pz);
    m.rotation.y = ry;
    group.add(m);
  };
  face(bw, bh, rects.front, 0, 0, bd / 2, 0);
  face(bw, bh, rects.back, 0, 0, -bd / 2, Math.PI);
  face(bd, bh, rects.right, -bw / 2, 0, 0, -Math.PI / 2);
  face(bd, bh, rects.left, bw / 2, 0, 0, Math.PI / 2);
  // top / bottom: rotate around X
  const topGeo = new T.PlaneGeometry(bw, bd);
  const uv = topGeo.attributes.uv;
  const r = rects.top;
  uv.setXY(0, r.x / texW, 1 - r.y / texH);
  uv.setXY(1, (r.x + r.w) / texW, 1 - r.y / texH);
  uv.setXY(2, r.x / texW, 1 - (r.y + r.h) / texH);
  uv.setXY(3, (r.x + r.w) / texW, 1 - (r.y + r.h) / texH);
  uv.needsUpdate = true;
  const top = new T.Mesh(topGeo, mat);
  top.position.set(0, bh / 2, 0);
  top.rotation.x = -Math.PI / 2;
  group.add(top);
  const bottomGeo = new T.PlaneGeometry(bw, bd);
  const bu = bottomGeo.attributes.uv;
  const br = rects.bottom;
  bu.setXY(0, br.x / texW, 1 - br.y / texH);
  bu.setXY(1, (br.x + br.w) / texW, 1 - br.y / texH);
  bu.setXY(2, br.x / texW, 1 - (br.y + br.h) / texH);
  bu.setXY(3, (br.x + br.w) / texW, 1 - (br.y + br.h) / texH);
  bu.needsUpdate = true;
  const bottom = new T.Mesh(bottomGeo, mat);
  bottom.position.set(0, -bh / 2, 0);
  bottom.rotation.x = Math.PI / 2;
  group.add(bottom);
  parent.add(group);
  return group;
}

function dispose(obj: any) {
  if (!obj) return;
  obj.geometry?.dispose?.();
  if (obj.material) {
    const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
    for (const m of mats) m?.dispose?.();
  }
  for (const child of obj.children ?? []) dispose(child);
}

export async function renderSkinThumbnails(
  items: ThumbSkin[],
  onEach?: (item: ThumbSkin, url: string) => void
): Promise<void> {
  if (typeof document === 'undefined' || items.length === 0) return;
  const pending = items.filter((item) => !cache.has(cacheKey(item)));
  for (const item of items) {
    const hit = cache.get(cacheKey(item));
    if (hit && onEach) onEach(item, hit);
  }
  if (pending.length === 0) return;

  let T: Three;
  try {
    T = await import('three');
  } catch {
    return;
  }
  const width = 150;
  const height = 205;
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  let renderer: any;
  try {
    renderer = new T.WebGLRenderer({
      canvas,
      antialias: true,
      alpha: true,
      preserveDrawingBuffer: true,
      powerPreference: 'low-power'
    });
  } catch {
    return;
  }
  renderer.setClearColor(0x000000, 0);
  renderer.setPixelRatio(1);
  renderer.setSize(width, height, false);
  renderer.outputColorSpace = T.SRGBColorSpace;

  const scene = new T.Scene();
  const camera = new T.PerspectiveCamera(30, width / height, 0.1, 100);
  camera.position.set(0, 0.15, 5.6);
  camera.lookAt(0, 0, 0);
  scene.add(new T.AmbientLight(0xffffff, 1.35));
  const keyLight = new T.DirectionalLight(0xffffff, 0.6);
  keyLight.position.set(2.5, 4, 4);
  const fill = new T.DirectionalLight(0xffffff, 0.25);
  fill.position.set(-3, 2, 2);
  scene.add(keyLight, fill);

  for (const item of pending) {
    let texture: any = null;
    let model: any = null;
    try {
      const img = await loadImage(item.data);
      const texW = img.naturalWidth || 64;
      const texH = img.naturalHeight || 64;
      texture = new T.Texture(img);
      texture.magFilter = T.NearestFilter;
      texture.minFilter = T.NearestFilter;
      texture.generateMipmaps = false;
      texture.needsUpdate = true;
      texture.colorSpace = T.SRGBColorSpace;
      model = new T.Group();
      const slim = String(item.model).toLowerCase() === 'slim';
      const armW = slim ? 3 : 4;
      const armX = 4 + armW / 2;
      addBox(T, model, texture, texW, texH, 0, 0, 8, 8, 8, [0, 28, 0]);
      addBox(T, model, texture, texW, texH, 16, 16, 8, 12, 4, [0, 18, 0]);
      addBox(T, model, texture, texW, texH, 40, 16, armW, 12, 4, [-armX, 18, 0]);
      addBox(
        T,
        model,
        texture,
        texW,
        texH,
        texH >= 64 ? 32 : 40,
        texH >= 64 ? 48 : 16,
        armW,
        12,
        4,
        [armX, 18, 0]
      );
      addBox(T, model, texture, texW, texH, 0, 16, 4, 12, 4, [-2, 6, 0]);
      addBox(
        T,
        model,
        texture,
        texW,
        texH,
        texH >= 64 ? 16 : 0,
        texH >= 64 ? 48 : 16,
        4,
        12,
        4,
        [2, 6, 0]
      );
      if (texH >= 64) {
        addBox(T, model, texture, texW, texH, 16, 32, 8, 12, 4, [0, 18, 0], true, 0.25);
        addBox(T, model, texture, texW, texH, 40, 32, armW, 12, 4, [-armX, 18, 0], true, 0.22);
        addBox(T, model, texture, texW, texH, 48, 48, armW, 12, 4, [armX, 18, 0], true, 0.22);
        addBox(T, model, texture, texW, texH, 0, 32, 4, 12, 4, [-2, 6, 0], true, 0.22);
        addBox(T, model, texture, texW, texH, 0, 48, 4, 12, 4, [2, 6, 0], true, 0.22);
      }
      addBox(T, model, texture, texW, texH, 32, 0, 8, 8, 8, [0, 28, 0], true, 0.4);
      const scale = 0.058;
      model.scale.setScalar(scale);
      model.position.set(0, -17.5 * scale, 0);
      model.rotation.y = 0.22;
      scene.add(model);
      renderer.render(scene, camera);
      const url = renderer.domElement.toDataURL('image/png');
      cache.set(cacheKey(item), url);
      onEach?.(item, url);
    } catch {
      // 某一个皮肤损坏时跳过，不影响其他缩略图
    } finally {
      if (model) {
        scene.remove(model);
        dispose(model);
      }
      texture?.dispose?.();
    }
  }
  renderer.dispose();
}
