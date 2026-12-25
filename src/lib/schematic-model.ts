import type { BufferGeometry, Quaternion, Vector3 } from 'three';
import type { BlockModelPart, BlockTextureSet } from './types';

type Three = typeof import('three');
type Element = BlockModelPart['elements'][number];

// 面向方块时的法线、画面向右、画面向下三个轴。±1/2/3 分别表示 ±X/Y/Z。
type Frame = readonly [normal: number, right: number, down: number];
const frames: Record<string, Frame> = {
  north: [-3, -1, -2], south: [3, 1, -2],
  west: [-1, 3, -2], east: [1, -3, -2],
  up: [2, 1, 3], down: [-2, 1, -3]
};
const corners = [[0, 0], [0, 1], [1, 1], [1, 0]] as const;
const rad = Math.PI / 180;

// 原理图通常没有生物群系数据，使用固定的草、树叶和水色。只给指定 tintindex 的面染色。
function tintColor(stateId: string): number {
  const id = stateId.split('[', 1)[0].replace(/^minecraft:/, '');
  if (id === 'redstone_wire') {
    const power = Math.min(15, Number(stateId.match(/\bpower=(\d+)/)?.[1] ?? 0)) / 15;
    const red = power ? power * 0.6 + 0.4 : 0.3;
    const green = Math.max(0, power * power * 0.7 - 0.5);
    return (Math.round(red * 255) << 16) | (Math.round(green * 255) << 8);
  }
  if (id === 'pumpkin_stem' || id === 'melon_stem') {
    const age = Math.min(7, Number(stateId.match(/\bage=(\d+)/)?.[1] ?? 0));
    return ((age * 32) << 16) | ((255 - age * 8) << 8) | (age * 4);
  }
  if (/^attached_(melon|pumpkin)_stem$/.test(id)) return 0xe0c71c;
  if (id === 'spruce_leaves') return 0x619961;
  if (id === 'birch_leaves') return 0x80a755;
  if (id === 'mangrove_leaves') return 0x92c648;
  // 樱花等原图已经带色，即使共用 leaves 模型，也不应再乘绿色。
  if (id === 'vine' || /^(oak|dark_oak|acacia|jungle)_leaves$/.test(id)) return 0x77ab2f;
  if (id === 'lily_pad') return 0x208030;
  if (id === 'water' || id === 'water_cauldron') return 0x3f76e4;
  if (id === 'leaf_litter') return 0x9e814d;
  if (/grass|fern|sugar_cane|pink_petals|wildflowers|bush/.test(id)) return 0x91bd59;
  return 0xffffff;
}

function axisVector(T: Three, axis: number) {
  return new T.Vector3().setComponent(Math.abs(axis) - 1, Math.sign(axis));
}

// uvlock 固定世界方向的纹理，围绕整张图的中心旋转，保留非整面的 UV 偏移。
function lockedTurns(T: Three, [normal, right]: Frame, rotation: Quaternion): number {
  const n = axisVector(T, normal).applyQuaternion(rotation);
  const dst = Object.values(frames).find(([a]) => n.dot(axisVector(T, a)) > 0.999);
  if (!dst) return 0;
  const u = axisVector(T, right).applyQuaternion(rotation);
  const horizontal = u.dot(axisVector(T, dst[1]));
  if (Math.abs(horizontal) > 0.5) return horizontal > 0 ? 0 : 2;
  return u.dot(axisVector(T, dst[2])) > 0 ? 1 : 3;
}

function elementTransform(T: Three, rotation: Element['rotation']) {
  if (!rotation?.angle) return null;
  const index = ['x', 'y', 'z'].indexOf(rotation.axis);
  if (index < 0) return null;
  const angle = rotation.angle * rad;
  const axis = axisVector(T, index + 1);
  const scale = new T.Vector3(1, 1, 1);
  // 斜放的花草、铁轨等需要沿旋转轴以外的两个方向补偿投影长度。
  if (rotation.rescale && Math.abs(Math.cos(angle)) > 1e-6) {
    scale.setScalar(1 / Math.abs(Math.cos(angle))).setComponent(index, 1);
  }
  const [x, y, z] = rotation.origin;
  return new T.Matrix4().makeTranslation(x, y, z)
    .multiply(new T.Matrix4().makeRotationAxis(axis, angle).scale(scale))
    .multiply(new T.Matrix4().makeTranslation(-x, -y, -z));
}

function cornerPoint(T: Three, element: Element, [normal, right, down]: Frame, u: number, v: number) {
  const point = new T.Vector3();
  const assign = (axis: number, end: boolean) => {
    const i = Math.abs(axis) - 1;
    const bound = (axis > 0) === end ? element.to : element.from;
    point.setComponent(i, bound[i]);
  };
  assign(normal, true);
  assign(right, !!u);
  assign(down, !!v);
  return point;
}

function projectUV(point: Vector3, axis: number) {
  const value = point.getComponent(Math.abs(axis) - 1);
  return axis > 0 ? value : 16 - value;
}

/** 烘焙一个方块状态，所有实例共享几何体。images 与 geometry.groups 的材质顺序一致。 */
export function buildBlockModel(T: Three, stateId: string, set: BlockTextureSet):
  { geometry: BufferGeometry; images: number[] } | null {
  if (!set.parts?.length || !set.images.length) return null;
  const positions: number[] = [];
  const normals: number[] = [];
  const colors: number[] = [];
  const uvs: number[] = [];
  const byImage = new Map<number, number[]>();
  const layers = new Map<string, number>();
  const tint = new T.Color(tintColor(stateId));
  const white = new T.Color(0xffffff);

  for (const part of set.parts) {
    // 模型状态先绕方块中心的 X 轴、再绕 Y 轴转动，角度方向与元素自身旋转相反。
    const orientation = new T.Quaternion().setFromEuler(
      new T.Euler(-(part.x || 0) * rad, -(part.y || 0) * rad, 0, 'YXZ')
    );
    for (const element of part.elements) {
      const transform = elementTransform(T, element.rotation);
      for (const [side, face] of Object.entries(element.faces)) {
        const frame = frames[side];
        if (!Array.isArray(frame) || !set.images[face.image]) continue;
        const points = corners.map(([u, v]) => cornerPoint(T, element, frame, u, v));
        const rect = face.uv?.length === 4 ? face.uv : [
          projectUV(points[0], frame[1]), projectUV(points[0], frame[2]),
          projectUV(points[2], frame[1]), projectUV(points[2], frame[2])
        ];
        for (const p of points) {
          if (transform) p.applyMatrix4(transform);
          p.multiplyScalar(1 / 16).subScalar(0.5).applyQuaternion(orientation);
        }
        // 零厚度元素（红石、藤蔓等）的正反两面都需要保留，只跳过面积为零的面。
        const normal = points[1].clone().sub(points[0]).cross(points[3].clone().sub(points[0]));
        if (!normal.lengthSq()) continue;
        normal.normalize();
        // 草方块侧面、红石粉会在同一个四边形上画底图和透明覆盖层。
        const key = [...normal, ...points[0], ...points[2]].map(n => Math.round(n * 1e5)).join(',');
        const layer = layers.get(key) ?? 0;
        layers.set(key, layer + 1);
        const color = (face.tintindex ?? -1) >= 0 ? tint : white;
        const turns = Math.round((face.rotation ?? 0) / 90);
        const lock = part.uvlock ? lockedTurns(T, frame, orientation) : 0;
        const start = positions.length / 3;
        for (let i = 0; i < 4; i++) {
          const point = points[i].addScaledVector(normal, layer * 0.0005);
          positions.push(point.x, point.y, point.z);
          normals.push(normal.x, normal.y, normal.z);
          colors.push(color.r, color.g, color.b);
          const [right, bottom] = corners[(i + turns) & 3];
          let u = rect[right * 2] / 16;
          let v = rect[bottom * 2 + 1] / 16;
          for (let j = 0; j < lock; j++) [u, v] = [1 - v, u];
          uvs.push(u, 1 - v);
        }
        const indices = byImage.get(face.image) ?? [];
        indices.push(start, start + 1, start + 2, start, start + 2, start + 3);
        byImage.set(face.image, indices);
      }
    }
  }

  if (!positions.length) return null;
  const geometry = new T.BufferGeometry();
  geometry.setAttribute('position', new T.Float32BufferAttribute(positions, 3));
  geometry.setAttribute('normal', new T.Float32BufferAttribute(normals, 3));
  geometry.setAttribute('color', new T.Float32BufferAttribute(colors, 3));
  geometry.setAttribute('uv', new T.Float32BufferAttribute(uvs, 2));
  const indices: number[] = [];
  const images: number[] = [];
  for (const [image, faces] of byImage) {
    geometry.addGroup(indices.length, faces.length, images.length);
    images.push(image);
    for (const index of faces) indices.push(index);
  }
  geometry.setIndex(indices);
  return { geometry, images };
}
