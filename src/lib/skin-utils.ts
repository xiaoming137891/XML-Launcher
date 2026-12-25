/** 头像与 3D 预览共用 PCL 的默认皮肤。 */
import steveSkin from './assets/Steve.png?inline';

export interface SkinPalette {
  skin: string;
  hair: string;
  shirt: string;
  pants: string;
  shoes: string;
  eye: string;
  mouth: string;
  accent: string;
}

function fill(ctx: CanvasRenderingContext2D, color: string, x: number, y: number, w: number, h: number) {
  ctx.fillStyle = color;
  ctx.fillRect(x, y, w, h);
}

function drawSkin(palette: SkinPalette): string {
  const canvas = document.createElement('canvas');
  canvas.width = 64;
  canvas.height = 64;
  const ctx = canvas.getContext('2d');
  if (!ctx) return '';
  ctx.imageSmoothingEnabled = false;
  ctx.clearRect(0, 0, 64, 64);

  // 头部基础层（0,0 起 32×16）
  fill(ctx, palette.skin, 0, 0, 32, 16);
  fill(ctx, palette.hair, 8, 0, 8, 8); // 头顶
  fill(ctx, palette.hair, 8, 8, 8, 2); // 前额头发
  fill(ctx, palette.hair, 0, 8, 8, 2); // 右侧头发
  fill(ctx, palette.hair, 16, 8, 8, 2); // 左侧头发
  fill(ctx, palette.hair, 24, 8, 8, 2); // 后脑头发

  // 正脸
  fill(ctx, palette.skin, 8, 10, 8, 6);
  fill(ctx, palette.eye, 9, 11, 2, 1);
  fill(ctx, palette.eye, 13, 11, 2, 1);
  fill(ctx, '#384a6e', 10, 11, 1, 1);
  fill(ctx, '#384a6e', 14, 11, 1, 1);
  fill(ctx, palette.mouth, 11, 14, 2, 1);

  // 头部第二层保持透明（由用户皮肤自行绘制帽子/头发覆盖层）

  // 身体基础层（16,16 起 24×16）
  fill(ctx, palette.skin, 16, 16, 24, 16);
  fill(ctx, palette.shirt, 16, 16, 24, 12);
  fill(ctx, palette.shirt, 20, 20, 8, 12); // 正面衣服
  fill(ctx, palette.accent, 20, 20, 8, 2); // 领口/衣领
  fill(ctx, palette.skin, 24, 24, 1, 1); // 衣服上的小细节

  // 右腿基础层（0,16）
  fill(ctx, palette.pants, 0, 16, 16, 16);
  fill(ctx, palette.pants, 4, 20, 4, 12);
  fill(ctx, palette.shoes, 4, 29, 4, 3);

  // 右臂基础层（40,16）
  fill(ctx, palette.shirt, 40, 16, 16, 16);
  fill(ctx, palette.skin, 44, 24, 4, 8); // 露出的手
  fill(ctx, palette.skin, 40, 26, 4, 2);
  fill(ctx, palette.skin, 48, 26, 4, 2);

  // 左腿基础层（16,48）
  fill(ctx, palette.pants, 16, 48, 16, 16);
  fill(ctx, palette.pants, 20, 52, 4, 12);
  fill(ctx, palette.shoes, 20, 61, 4, 3);

  // 左臂基础层（32,48）
  fill(ctx, palette.shirt, 32, 48, 16, 16);
  fill(ctx, palette.skin, 36, 56, 4, 8);
  fill(ctx, palette.skin, 32, 58, 4, 2);
  fill(ctx, palette.skin, 40, 58, 4, 2);

  // 第二层（外套/袖子/裤腿）用半透明强调色，便于展示双层皮肤
  ctx.globalAlpha = 0.55;
  fill(ctx, palette.accent, 16, 32, 24, 16); // 身体外层
  fill(ctx, palette.accent, 40, 32, 16, 16); // 右臂外层
  fill(ctx, palette.accent, 32, 48, 16, 16); // 左臂外层
  fill(ctx, palette.accent, 0, 32, 16, 16); // 右腿外层
  fill(ctx, palette.accent, 0, 48, 16, 16); // 左腿外层
  // 帽子层：只保留顶部和两侧的细边，避免遮住脸
  fill(ctx, palette.hair, 40, 0, 8, 2);
  fill(ctx, palette.hair, 32, 8, 8, 1);
  fill(ctx, palette.hair, 48, 8, 8, 1);
  fill(ctx, palette.hair, 56, 8, 8, 1);
  ctx.globalAlpha = 1;

  return canvas.toDataURL('image/png');
}

export function defaultSkinDataUrl(): string {
  return steveSkin;
}

function hsl(h: number, s: number, l: number): string {
  return `hsl(${h} ${s}% ${l}%)`;
}

function randomInt(max: number): number {
  return Math.floor(Math.random() * max);
}

/** 随机生成一套可用的 64×64 皮肤 */
export function randomSkinDataUrl(model: 'classic' | 'slim' = 'classic'): string {
  if (typeof document === 'undefined') return '';
  const hue = randomInt(360);
  const skinHue = (20 + randomInt(25)) % 360;
  const palette: SkinPalette = {
    skin: hsl(skinHue, 35 + randomInt(20), 45 + randomInt(18)),
    hair: hsl((hue + 20) % 360, 25 + randomInt(25), 15 + randomInt(18)),
    shirt: hsl(hue, 35 + randomInt(35), 30 + randomInt(20)),
    pants: hsl((hue + 180) % 360, 20 + randomInt(25), 22 + randomInt(20)),
    shoes: hsl((hue + 20) % 360, 15 + randomInt(20), 12 + randomInt(12)),
    eye: '#f6f6f6',
    mouth: hsl(skinHue, 30, 28),
    accent: hsl((hue + 40 + randomInt(80)) % 360, 45 + randomInt(30), 45 + randomInt(20))
  };
  // model 只影响 3D 手臂宽度；纹理本身共用 64×64 布局
  void model;
  return drawSkin(palette);
}
