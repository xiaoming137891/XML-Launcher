<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import {
    DragTrack, RELEASE_MS, UI_MS, clamp, inverseRubberBand, project, rubberBand, spring
  } from '$lib/gesture';
  import { defaultSkinDataUrl } from '$lib/skin-utils';

  type ThreeModule = typeof import('three');

  interface Props {
    skin?: string;
    cape?: string;
    model?: 'classic' | 'slim' | string;
    autoRotate?: boolean;
  }

  let { skin = '', cape = '', model = 'classic', autoRotate = true }: Props = $props();

  let host = $state<HTMLDivElement | null>(null);
  let loading = $state(true);
  let failed = $state('');
  let ready = false;
  let lastBuildKey = '';
  let THREE: ThreeModule | null = null;

  let renderer: any = null;
  let scene: any = null;
  let camera: any = null;
  let root: any = null;
  let resizeObserver: ResizeObserver | null = null;
  let raf = 0;
  let disposed = false;
  const drag = new DragTrack();
  const listeners = new AbortController();
  const reduced = new MediaQuery('(prefers-reduced-motion: reduce)');
  const PITCH = 0.55, EXTRA = 0.12;
  const YAW_PER_PX = 0.008, PITCH_PER_PX = 0.006;
  const HOME = { yaw: 0.14, pitch: 0.02, distance: 4.35 };
  let startYaw = 0, startPitch = 0, lastFrame = 0;
  let autoRotateOn = false;
  let motion: {
    start: number;
    duration: number;
    yaw: (ms: number) => number;
    pitch: (ms: number) => number;
    distance?: (ms: number) => number;
  } | undefined;
  let buildGen = 0;
  let skinTexture: any = null;
  let capeTexture: any = null;

  $effect(() => {
    autoRotateOn = !reduced.current && autoRotate;
    if (reduced.current && root) {
      // 复位是明确选择的目标，惯性则停在当前角度。
      if (motion?.duration === UI_MS) sampleMotion(motion.duration);
      else root.rotation.x = clamp(root.rotation.x, -PITCH, PITCH);
      motion = undefined;
    }
    lastFrame = 0;
    invalidate();
  });

  $effect(() => {
    const s = skin;
    const c = cape;
    const m = model;
    const key = `${s}|${c}|${m}`;
    if (!ready || !THREE || key === lastBuildKey) return;
    lastBuildKey = key;
    void rebuild(s, c, m);
  });

  onMount(async () => {
    if (!host) return;
    try {
      THREE = await import('three');
      if (disposed) return;
      initScene(THREE);
      ready = true;
      lastBuildKey = `${skin}|${cape}|${model}`;
      await rebuild(skin, cape, model);
    } catch (e) {
      failed = e instanceof Error ? e.message : String(e);
    }
  });

  onDestroy(() => {
    disposed = true;
    buildGen++;
    listeners.abort();
    drag.end();
    disposeObject(root);
    if (raf) cancelAnimationFrame(raf);
    resizeObserver?.disconnect();
    if (renderer) {
      renderer.dispose();
      const canvas = renderer.domElement;
      canvas?.remove?.();
    }
    disposeTextures();
  });

  function disposeTextures() {
    skinTexture?.dispose?.();
    capeTexture?.dispose?.();
    skinTexture = null;
    capeTexture = null;
  }

  function initScene(T: ThreeModule) {
    const elHost = host;
    if (!elHost) return;
    renderer = new T.WebGLRenderer({ antialias: true, alpha: true, powerPreference: 'low-power' });
    renderer.setClearColor(0x000000, 0);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.outputColorSpace = T.SRGBColorSpace;
    renderer.domElement.style.width = '100%';
    renderer.domElement.style.height = '100%';
    renderer.domElement.style.display = 'block';
    renderer.domElement.style.touchAction = 'none';
    elHost.appendChild(renderer.domElement);

    scene = new T.Scene();
    camera = new T.PerspectiveCamera(34, 1, 0.1, 100);
    camera.position.set(0, 0, HOME.distance);
    camera.lookAt(0, 0, 0);

    const ambient = new T.AmbientLight(0xffffff, 1.18);
    const key = new T.DirectionalLight(0xffffff, 0.6);
    key.position.set(2.5, 3.5, 4);
    const fill = new T.DirectionalLight(0xffffff, 0.28);
    fill.position.set(-2, 1.5, 3);
    const rim = new T.DirectionalLight(0xffffff, 0.16);
    rim.position.set(-1.5, 2.5, -4);
    scene.add(ambient, key, fill, rim);

    root = new T.Group();
    root.rotation.set(HOME.pitch, HOME.yaw, 0);
    scene.add(root);

    resizeObserver = new ResizeObserver(() => resize());
    resizeObserver.observe(elHost);
    resize();

    const el: HTMLCanvasElement = renderer.domElement;
    el.tabIndex = 0;
    el.setAttribute('aria-label', '皮肤模型，方向键旋转，加减键缩放，Home 键重置视角');
    const { signal } = listeners;
    el.addEventListener('keydown', onKey, { signal });
    el.addEventListener('pointerdown', onPointerDown, { signal });
    el.addEventListener('pointermove', onPointerMove, { signal });
    el.addEventListener('pointerup', onPointerUp, { signal });
    el.addEventListener('pointercancel', onPointerUp, { signal });
    el.addEventListener('lostpointercapture', onPointerUp, { signal });
    el.addEventListener('wheel', onWheel, { passive: false, signal });
    el.addEventListener('contextmenu', prevent, { signal });
    window.addEventListener('blur', cancelDrag, { signal });
    document.addEventListener('visibilitychange', () => {
      if (document.hidden) cancelDrag();
      else resume();
    }, { signal });
  }

  function resume() {
    lastFrame = 0;
    invalidate();
  }

  function invalidate() {
    if (!disposed && root && !document.hidden && !raf) raf = requestAnimationFrame(draw);
  }

  function sampleMotion(elapsed: number) {
    if (!motion) return;
    root.rotation.y = motion.yaw(elapsed);
    root.rotation.x = clamp(motion.pitch(elapsed), -PITCH - EXTRA, PITCH + EXTRA);
    if (motion.distance) camera.position.z = motion.distance(elapsed);
    if (elapsed >= motion.duration) motion = undefined;
  }

  function draw(now: number) {
    raf = 0;
    if (disposed || document.hidden) return;
    const rotating = autoRotateOn && !drag.active && !loading && !failed;
    if (motion) sampleMotion(Math.max(0, now - motion.start));
    else if (rotating && lastFrame) root.rotation.y += 0.00036 * Math.min(now - lastFrame, 64);
    lastFrame = now;
    renderer.render(scene, camera);
    if (motion || rotating) invalidate();
  }

  function prevent(e: Event) {
    e.preventDefault();
  }

  function resize() {
    if (!host || !renderer || !camera) return;
    const w = Math.max(1, host.clientWidth);
    const h = Math.max(1, host.clientHeight);
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    invalidate();
  }

  function onPointerDown(e: PointerEvent) {
    if (e.button !== 0 || !drag.begin(e)) return;
    motion = undefined;
    startYaw = root.rotation.y;
    startPitch = inverseRubberBand(root.rotation.x, -PITCH, PITCH, EXTRA);
    lastFrame = 0;
  }

  function onPointerMove(e: PointerEvent) {
    if (!drag.move(e)) return;
    root.rotation.y = startYaw + drag.dx * YAW_PER_PX;
    const slack = reduced.current ? 0 : EXTRA;
    root.rotation.x = rubberBand(startPitch + drag.dy * PITCH_PER_PX, -PITCH, PITCH, slack);
    invalidate();
  }

  function cancelDrag() {
    if (!drag.active) return;
    drag.end();
    root.rotation.x = clamp(root.rotation.x, -PITCH, PITCH);
    resume();
  }

  function onPointerUp(e: PointerEvent) {
    if (!drag.owns(e)) return;
    if (e.type !== 'pointerup') return cancelDrag();
    onPointerMove(e);
    const velocity = drag.moved && !reduced.current ? drag.velocity() : { x: 0, y: 0 };
    drag.end();

    // 限制短促甩动的总转角，防止高速输入使模型连续转圈。
    const { x: pitch, y: yaw } = root.rotation;
    const vy = clamp(velocity.x * YAW_PER_PX, -12, 12);
    // 俯仰已经受阻时，弹簧继承屏幕上实际显示的速度。
    const excess = Math.max(0, Math.abs(pitch) - PITCH);
    const slope = (1 - excess / EXTRA) ** 2;
    const vp = clamp(velocity.y * PITCH_PER_PX, -4, 4) * slope;
    const endYaw = clamp(project(yaw, vy), yaw - Math.PI / 2, yaw + Math.PI / 2);
    const endPitch = clamp(project(pitch, vp), -PITCH, PITCH);
    if (reduced.current) {
      root.rotation.x = endPitch;
    } else if (endYaw !== yaw || endPitch !== pitch) {
      motion = {
        start: performance.now(),
        duration: RELEASE_MS,
        yaw: spring(yaw, endYaw, vy),
        pitch: spring(pitch, endPitch, vp)
      };
    }
    resume();
  }

  function zoom(delta: number) {
    // 滚轮接管缩放，不影响当前旋转。
    if (motion) motion.distance = undefined;
    camera.position.z = clamp(camera.position.z + delta, 2.6, 6.2);
    invalidate();
  }

  function onWheel(e: WheelEvent) {
    e.preventDefault();
    zoom(e.deltaY * 0.0018);
  }

  function onKey(e: KeyboardEvent) {
    if (drag.active || e.altKey || e.ctrlKey || e.metaKey || e.isComposing) return;
    switch (e.key) {
      case 'Home': resetView(); break;
      case '+': case '=': zoom(-0.25); break;
      case '-': zoom(0.25); break;
      case 'ArrowLeft': case 'ArrowRight': case 'ArrowUp': case 'ArrowDown': {
        motion = undefined;
        const dy = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0;
        const dx = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
        root.rotation.y += dx * Math.PI / 12;
        root.rotation.x = clamp(root.rotation.x + dy * 0.1, -PITCH, PITCH);
        invalidate();
        break;
      }
      default: return;
    }
    e.preventDefault();
  }

  async function loadSkinTexture(T: ThreeModule, src: string) {
    const url = src || defaultSkinDataUrl();
    if (!url) throw new Error('没有可用的皮肤纹理');
    const img = await loadImage(url);
    const texture = new T.Texture(img);
    texture.magFilter = T.NearestFilter;
    texture.minFilter = T.NearestFilter;
    texture.generateMipmaps = false;
    texture.needsUpdate = true;
    texture.colorSpace = T.SRGBColorSpace;
    return { texture, width: img.naturalWidth, height: img.naturalHeight };
  }

  function loadImage(src: string): Promise<HTMLImageElement> {
    return new Promise((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new Error('皮肤图片解码失败'));
      img.src = src;
    });
  }

  async function loadCapeTexture(T: ThreeModule, src: string) {
    if (!src) return null;
    const img = await loadImage(src);
    const canvas = document.createElement('canvas');
    canvas.width = 100;
    canvas.height = 160;
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    ctx.imageSmoothingEnabled = false;
    // 64×32 和 22×17 披风的背面面板都在 (1,1) 10×16
    ctx.drawImage(img, 1, 1, 10, 16, 0, 0, 100, 160);
    const texture = new T.CanvasTexture(canvas);
    texture.magFilter = T.NearestFilter;
    texture.minFilter = T.NearestFilter;
    texture.generateMipmaps = false;
    texture.needsUpdate = true;
    texture.colorSpace = T.SRGBColorSpace;
    return texture;
  }

  type UVRect = { x: number; y: number; w: number; h: number };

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
    T: ThreeModule,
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
    scaleExtra = 0
  ) {
    const group = new T.Group();
    group.position.set(pos[0], pos[1], pos[2]);
    const bw = w + scaleExtra;
    const bh = h + scaleExtra;
    const bd = d + scaleExtra;
    const rects = faceRects(ox, oy, w, h, d);

    const material = new T.MeshLambertMaterial({
      map: texture,
      transparent: true,
      alphaTest: 0.02,
      side: T.FrontSide,
      depthWrite: !overlay,
      polygonOffset: overlay,
      polygonOffsetFactor: overlay ? -1 : 0,
      polygonOffsetUnits: overlay ? -1 : 0
    });

    const makeFace = (
      width: number,
      height: number,
      rect: UVRect,
      px: number,
      py: number,
      pz: number,
      rx: number,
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
      const mesh = new T.Mesh(geo, material);
      mesh.position.set(px, py, pz);
      mesh.rotation.set(rx, ry, 0);
      group.add(mesh);
    };

    // 正面 / 背面
    makeFace(bw, bh, rects.front, 0, 0, bd / 2, 0, 0);
    makeFace(bw, bh, rects.back, 0, 0, -bd / 2, 0, Math.PI);
    // 角色右侧（观察者左侧）/ 左侧
    makeFace(bd, bh, rects.right, -bw / 2, 0, 0, 0, -Math.PI / 2);
    makeFace(bd, bh, rects.left, bw / 2, 0, 0, 0, Math.PI / 2);
    // 头顶 / 脚底
    makeFace(bw, bd, rects.top, 0, bh / 2, 0, -Math.PI / 2, 0);
    makeFace(bw, bd, rects.bottom, 0, -bh / 2, 0, Math.PI / 2, 0);

    parent.add(group);
    return group;
  }

  async function rebuild(skinUrl: string, capeUrl: string, modelName: string) {
    if (!THREE || !root) return;
    const gen = ++buildGen;
    loading = true;
    failed = '';
    try {
      const loaded = await loadSkinTexture(THREE, skinUrl);
      const capeTex = await loadCapeTexture(THREE, capeUrl);
      if (gen !== buildGen || disposed) {
        loaded.texture.dispose?.();
        capeTex?.dispose?.();
        return;
      }
      disposeTextures();
      skinTexture = loaded.texture;
      capeTexture = capeTex;

      const T = THREE;
      const old = root.children.slice();
      for (const child of old) {
        root.remove(child);
        disposeObject(child);
      }

      const group = new T.Group();
      const texW = loaded.width || 64;
      const texH = loaded.height || 64;
      const slim = String(modelName).toLowerCase() === 'slim';
      const armW = slim ? 3 : 4;
      const armX = 4 + armW / 2;

      // 基础层
      addBox(T, group, skinTexture, texW, texH, 0, 0, 8, 8, 8, [0, 28, 0]);
      addBox(T, group, skinTexture, texW, texH, 16, 16, 8, 12, 4, [0, 18, 0]);
      addBox(T, group, skinTexture, texW, texH, 40, 16, armW, 12, 4, [-armX, 18, 0]);
      addBox(
        T,
        group,
        skinTexture,
        texW,
        texH,
        texH >= 64 ? 32 : 40,
        texH >= 64 ? 48 : 16,
        armW,
        12,
        4,
        [armX, 18, 0]
      );
      addBox(T, group, skinTexture, texW, texH, 0, 16, 4, 12, 4, [-2, 6, 0]);
      addBox(
        T,
        group,
        skinTexture,
        texW,
        texH,
        texH >= 64 ? 16 : 0,
        texH >= 64 ? 48 : 16,
        4,
        12,
        4,
        [2, 6, 0]
      );

      // 第二层（64×64 才存在完整的身体/四肢覆盖层）
      if (texH >= 64) {
        addBox(T, group, skinTexture, texW, texH, 16, 32, 8, 12, 4, [0, 18, 0], true, 0.25);
        addBox(T, group, skinTexture, texW, texH, 40, 32, armW, 12, 4, [-armX, 18, 0], true, 0.22);
        addBox(T, group, skinTexture, texW, texH, 48, 48, armW, 12, 4, [armX, 18, 0], true, 0.22);
        addBox(T, group, skinTexture, texW, texH, 0, 32, 4, 12, 4, [-2, 6, 0], true, 0.22);
        addBox(T, group, skinTexture, texW, texH, 0, 48, 4, 12, 4, [2, 6, 0], true, 0.22);
      }
      // 帽子层在 64×64 和 64×32 都存在
      addBox(T, group, skinTexture, texW, texH, 32, 0, 8, 8, 8, [0, 28, 0], true, 0.4);

      if (capeTexture) {
        const capeGeo = new T.PlaneGeometry(10, 16);
        const capeMat = new T.MeshLambertMaterial({
          map: capeTexture,
          transparent: true,
          alphaTest: 0.02,
          side: T.DoubleSide,
          depthWrite: false
        });
        const capeMesh = new T.Mesh(capeGeo, capeMat);
        capeMesh.position.set(0, 16, -2.15);
        capeMesh.rotation.set(0.06, Math.PI, 0);
        group.add(capeMesh);
      }

      group.scale.setScalar(0.055);
      group.position.y = -16 * 0.055;
      root.add(group);
      loading = false;
      invalidate();
    } catch (e) {
      if (gen === buildGen) {
        failed = e instanceof Error ? e.message : String(e);
        loading = false;
      }
    }
  }

  function disposeObject(obj: any) {
    if (!obj) return;
    if (obj.geometry) obj.geometry.dispose?.();
    if (obj.material) {
      const mats = Array.isArray(obj.material) ? obj.material : [obj.material];
      for (const m of mats) m?.dispose?.();
    }
    for (const child of obj.children ?? []) disposeObject(child);
  }

  export function resetView() {
    if (!root) return;
    drag.end();
    const { x: pitch, y: yaw } = root.rotation;
    const turn = Math.PI * 2;
    const nearest = HOME.yaw + Math.round((yaw - HOME.yaw) / turn) * turn;
    motion = {
      start: performance.now(),
      duration: UI_MS,
      yaw: spring(yaw, nearest, 0, 'ui'),
      pitch: spring(pitch, HOME.pitch, 0, 'ui'),
      distance: spring(camera.position.z, HOME.distance, 0, 'ui')
    };
    if (reduced.current) sampleMotion(UI_MS);
    resume();
  }
</script>

<div class="preview-host" bind:this={host}>
  {#if failed}
    <div class="preview-error" role="alert">3D 预览不可用：{failed}</div>
  {:else if loading}
    <div class="preview-loading" role="status"><span class="spin"></span> 加载皮肤预览…</div>
  {/if}
</div>

<style>
  .preview-host {
    position: relative;
    width: 100%;
    height: 100%;
    min-height: 0;
    cursor: grab;
    background: transparent;
    overflow: hidden;
  }
  .preview-host:active {
    cursor: grabbing;
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .preview-loading,
  .preview-error {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--text-dim);
    font-size: var(--fs-caption);
    pointer-events: none;
  }
  .preview-error { color: var(--warn); }
</style>
