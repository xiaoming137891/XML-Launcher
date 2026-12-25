import { call, CMD } from './api';
import type { BlockTextureSet } from './types';

/**
 * 贴图请求的全局缓存。
 * 同一启动器内多个投影预览共享，重复打开同一投影不会再次读取磁盘。
 */
const memory = new Map<string, BlockTextureSet>();
const stale = new Set<string>();
const generations = new Map<string, number>();
let missingUrl = '';

function cacheKey(version: string, id: string): string {
  return `${version}\0${id}`;
}

function missingSet(id: string): BlockTextureSet {
  return { id, images: [], faces: [0, 0, 0, 0, 0, 0], missing: true };
}

/** 统一的缺失占位图（本地生成，不是任何方块贴图）。 */
export function missingTextureUrl(): string {
  if (missingUrl) return missingUrl;
  const size = 16;
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    missingUrl =
      'data:image/svg+xml;charset=utf-8,' +
      encodeURIComponent(
        '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><rect width="16" height="16" fill="#1a1a22"/><path d="M0 0h8v8H0zM8 8h8v8H8z" fill="#ff2fa0"/></svg>'
      );
    return missingUrl;
  }
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const dark = ((x >> 2) + (y >> 2)) % 2 === 0;
      ctx.fillStyle = dark ? '#1a1a22' : '#ff2fa0';
      ctx.fillRect(x, y, 1, 1);
    }
  }
  missingUrl = canvas.toDataURL('image/png');
  return missingUrl;
}

export function textureUrlFromBase64(data: string): string {
  return `data:image/png;base64,${data}`;
}

/** 从完整状态字符串中取方块 ID，例如 oak_stairs[facing=north] -> oak_stairs。 */
export function baseBlockId(stateId: string): string {
  const index = stateId.indexOf('[');
  return index >= 0 ? stateId.slice(0, index) : stateId;
}

/**
 * 异步加载一组方块贴图。失败时只返回缺失占位数据，不抛出异常，
 * 保证单个贴图问题不会中断整个 3D 预览。
 */
export async function loadBlockTextures(
  version: string,
  ids: string[],
  refresh = false
): Promise<Map<string, BlockTextureSet>> {
  if (refresh) clearTextureMemory(version);
  const generation = generations.get(version);
  const result = new Map<string, BlockTextureSet>();
  const wanted: string[] = [];
  for (const id of new Set(ids)) {
    const clean = id.trim();
    if (!clean || result.has(clean)) continue;
    const key = cacheKey(version, clean);
    const hit = memory.get(key);
    if (hit) {
      result.set(clean, hit);
    } else {
      wanted.push(clean);
    }
  }
  if (!wanted.length) return result;

  // 后端刷新会使整个版本的缓存失效，只对第一批执行。
  const reload = stale.delete(version);
  const byId = new Map<string, BlockTextureSet>();
  for (let i = 0; i < wanted.length; i += 512) {
    const batch = wanted.slice(i, i + 512);
    const r = await call<BlockTextureSet[]>(CMD.readBlockTextures, {
      version,
      blocks: batch,
      refresh: reload && i === 0
    }).catch(() => null);
    if (generations.get(version) !== generation) return result;
    if (r?.code === 200 && r.data) {
      for (const set of r.data) byId.set(set.id, set);
    }
  }
  for (const id of wanted) {
    const set = byId.get(id) ?? missingSet(id);
    const key = cacheKey(version, id);
    if (byId.has(id)) {
      if (memory.size >= 4096) memory.clear();
      memory.set(key, set);
    }
    result.set(id, set);
  }
  return result;
}

/** 资源包或版本变化后可主动清理，当前只在手动刷新时使用。 */
export function clearTextureMemory(version: string): void {
  stale.add(version);
  generations.set(version, (generations.get(version) ?? 0) + 1);
  const prefix = cacheKey(version, '');
  for (const key of memory.keys()) {
    if (key.startsWith(prefix)) memory.delete(key);
  }
}
