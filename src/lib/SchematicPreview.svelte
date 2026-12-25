<script module lang="ts">
  /** 跨预览实例共享的 Three 贴图缓存（同一贴图只解码一次）。 */
  const sharedTextures = new Map<string, Promise<any>>();
</script>

<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import {
    DragTrack, clamp, inverseRubberBand, project, rubberBand, spring, RELEASE_MS, UI_MS
  } from '$lib/gesture';
  import { buildBlockModel } from '$lib/schematic-model';
  import type { BlockTextureSet, SchematicPreview } from '$lib/types';
  import {
    baseBlockId,
    loadBlockTextures,
    missingTextureUrl,
    textureUrlFromBase64
  } from '$lib/schematic-textures';

  type ThreeModule = typeof import('three');
  export type LayerMode = 'all' | 'multi' | 'single';
  export type ViewPreset = 'iso' | 'front' | 'side' | 'top' | 'reset';

  interface Props {
    data?: SchematicPreview | null;
    version?: string;
    wireframe?: boolean;
    highlightSelection?: boolean;
    autoOrbit?: boolean;
    layerMode?: LayerMode;
    layerIndex?: number;
    showHelpers?: boolean;
    /** auto | discrete | integrated，对应 WebGL powerPreference */
    gpuPreference?: string;
  }
  let {
    data = null,
    version = '',
    wireframe = false,
    highlightSelection = true,
    autoOrbit = false,
    layerMode = 'all',
    layerIndex = 0,
    showHelpers = false,
    gpuPreference = 'auto'
  }: Props = $props();

  const PITCH_LIMIT = Math.PI / 2;
  const ISO_PITCH = Math.atan(1 / Math.sqrt(2));
  const DEFAULT_YAW = 0.65;
  const DEFAULT_PITCH = 0.48;

  interface TypeGroup {
    pid: number;
    stateId: string;
    indices: number[];
    first: number;
    matrices: Float32Array;
    meshes: any[];
    materials: any[];
    geometry: any[];
  }

  let host = $state<HTMLDivElement | null>(null);
  let ready = $state(false);
  let libLoading = $state(true);
  let failed = $state('');
  let building = $state(false);
  let textureLoading = $state(false);
  let textureWarning = $state('');
  let progress = $state(0);
  let blocksShown = $state(0);
  let selectedName = $state('');
  let selectedCoords = $state('');
  let downsampled = $state(false);

  let THREE: ThreeModule | null = null;
  let renderer: any = null;
  let scene: any = null;
  let camera: any = null;
  let viewGroup: any = null;
  let yawGroup: any = null;
  let pitchGroup: any = null;
  let modelRoot: any = null;
  let helpers: any = null;
  let boundsBox: any = null;
  let selectionBox: any = null;
  let resizeObserver: ResizeObserver | null = null;
  let raf = 0;
  let disposed = false;
  let buildGen = 0;
  let lastData: SchematicPreview | null = null;

  let groups: TypeGroup[] = [];
  let meshList: any[] = [];
  let allMaterials: any[] = [];

  let sampledPositions: Float64Array | null = null;
  let sampledCoords: Int32Array | null = null;
  let cellSize = 1;
  let layerCount = 0;

  // 相机 / 交互
  let zoom = 1;
  let frameHeight = 3;
  let extents = [1, 1, 1];
  let yaw = DEFAULT_YAW;
  let pitch = DEFAULT_PITCH;
  let panX = 0;
  let panY = 0;
  const PAN_LIMIT = 8;
  const PAN_SLACK = 0.35;
  const YAW_PER_PX = 0.0055;
  const PITCH_PER_PX = 0.0045;
  const drag = new DragTrack();
  let panning = false;
  let grab = { yaw, pitch, panX, panY, dx: 0, dy: 0, units: 1 };
  let lastFrame = 0;
  let motion: {
    start: number;
    duration: number;
    kind: 'release' | 'ui';
    sample: (elapsed: number) => void;
  } | null = null;
  let reduced: MediaQueryList | undefined;
  let listeners: AbortController | undefined;
  let raycaster: any = null;
  let pointer: any = null;

  $effect(() => {
    const w = wireframe;
    requestDraw();
    for (const material of allMaterials) {
      if (material.wireframe !== w) {
        material.wireframe = w;
        material.needsUpdate = true;
      }
    }
  });

  $effect(() => {
    const show = highlightSelection;
    if (boundsBox) boundsBox.visible = show && layerMode === 'all';
    requestDraw();
  });

  $effect(() => {
    const mode = layerMode;
    const idx = layerIndex;
    if (!ready) return;
    applyLayer(mode, idx);
  });

  $effect(() => {
    const show = showHelpers;
    if (helpers) helpers.visible = show;
    requestDraw();
  });

  $effect(() => {
    const d = data;
    if (!ready) return;
    if (!d) {
      lastData = null;
      buildGen++;
      building = false;
      textureLoading = false;
      clearModel();
      return;
    }
    if (d === lastData) return;
    lastData = d;
    void rebuild(d);
  });

  onMount(async () => {
    if (!host) return;
    try {
      THREE = await import('three');
      if (disposed) return;
      initScene(THREE);
      ready = true;
      libLoading = false;
      if (data) {
        lastData = data;
        void rebuild(data);
      }
    } catch (e) {
      libLoading = false;
      failed = e instanceof Error ? e.message : String(e);
    }
  });

  onDestroy(() => {
    disposed = true;
    buildGen++;
    listeners?.abort();
    drag.end();
    motion = null;
    if (raf) cancelAnimationFrame(raf);
    resizeObserver?.disconnect();
    clearModel();
    helpers?.dispose();
    if (renderer) {
      renderer.dispose();
      renderer.forceContextLoss();
      renderer.domElement?.remove?.();
    }
  });

  function rendererPowerPreference(): 'high-performance' | 'low-power' | 'default' {
    if (gpuPreference === 'discrete') return 'high-performance';
    if (gpuPreference === 'integrated') return 'low-power';
    return 'default';
  }

  function initScene(T: ThreeModule) {
    const elHost = host;
    if (!elHost) return;
    renderer = new T.WebGLRenderer({
      antialias: true,
      alpha: true,
      depth: true,
      stencil: false,
      powerPreference: rendererPowerPreference(),
      preserveDrawingBuffer: true
    });
    renderer.setClearColor(0x000000, 0);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.outputColorSpace = T.SRGBColorSpace;
    renderer.sortObjects = true;
    renderer.domElement.style.width = '100%';
    renderer.domElement.style.height = '100%';
    renderer.domElement.style.display = 'block';
    renderer.domElement.style.touchAction = 'none';
    elHost.appendChild(renderer.domElement);

    scene = new T.Scene();
    camera = new T.OrthographicCamera(-2, 2, 2, -2, 0.01, 20);
    camera.position.set(0, 0, 6);
    camera.lookAt(0, 0, 0);

    // 贴近 MC 基础光照：环境光 + 主方向光 + 背部补光，避免全亮/全黑
    scene.add(new T.HemisphereLight(0xffffff, 0xbfc7dc, 1.15));
    scene.add(new T.AmbientLight(0xffffff, 0.82));
    const key = new T.DirectionalLight(0xffffff, 1.45);
    key.position.set(3.5, 6, 5);
    const fill = new T.DirectionalLight(0xffffff, 0.35);
    fill.position.set(-4, 2, -4);
    scene.add(key, fill);

    viewGroup = new T.Group();
    yawGroup = new T.Group();
    pitchGroup = new T.Group();
    modelRoot = new T.Group();
    // 先绕模型的竖轴旋转，再在屏幕坐标系中俯仰，横拖时保持地平线水平。
    yawGroup.add(modelRoot);
    pitchGroup.add(yawGroup);
    viewGroup.add(pitchGroup);
    scene.add(viewGroup);

    helpers = new T.AxesHelper(1);
    helpers.material.depthTest = false;
    helpers.renderOrder = 10;
    helpers.visible = showHelpers;
    scene.add(helpers);

    raycaster = new T.Raycaster();
    pointer = new T.Vector2();

    resizeObserver = new ResizeObserver(() => resize());
    resizeObserver.observe(elHost);
    resize();

    const el: HTMLCanvasElement = renderer.domElement;
    el.tabIndex = 0;
    el.setAttribute('role', 'group');
    el.setAttribute('aria-label', '投影预览。方向键旋转，Shift 加方向键平移，加减键缩放，Home 重置视角');
    listeners = new AbortController();
    const { signal } = listeners;
    el.addEventListener('pointerdown', onPointerDown, { signal });
    el.addEventListener('pointermove', onPointerMove, { signal });
    el.addEventListener('pointerup', onPointerUp, { signal });
    el.addEventListener('pointercancel', onPointerUp, { signal });
    el.addEventListener('lostpointercapture', onPointerUp, { signal });
    el.addEventListener('wheel', onWheel, { passive: false, signal });
    el.addEventListener('contextmenu', e => e.preventDefault(), { signal });
    el.addEventListener('keydown', onKey, { signal });
    reduced = window.matchMedia('(prefers-reduced-motion: reduce)');
    reduced.addEventListener('change', onMotionChange, { signal });
    window.addEventListener('blur', cancelDrag, { signal });
    document.addEventListener('visibilitychange', () => {
      lastFrame = 0;
      if (document.hidden) cancelDrag();
      else requestDraw();
    }, { signal });
  }

  function requestDraw() {
    if (raf || !renderer || disposed || document.hidden) return;
    raf = requestAnimationFrame(renderFrame);
  }

  function renderFrame(now: number) {
    raf = 0;
    if (disposed || document.hidden) return;
    const orbit = autoOrbit && !reduced?.matches && !drag.active && modelRoot?.visible && !building && !failed;
    if (motion) {
      const elapsed = Math.max(0, now - motion.start);
      motion.sample(elapsed);
      if (elapsed >= motion.duration) motion = null;
    } else if (orbit) {
      yaw += 0.00022 * (lastFrame ? clamp(now - lastFrame, 0, 64) : 0);
      if (Math.abs(yaw) > Math.PI * 4) yaw %= Math.PI * 2;
    }
    draw();
    lastFrame = motion || orbit ? now : 0;
    if (motion || orbit) requestDraw();
  }

  function onMotionChange() {
    if (reduced?.matches && motion) {
      if (motion.kind === 'ui') motion.sample(motion.duration);
      motion = null;
      containPan();
    }
    requestDraw();
  }

  // 正交投影下，包围盒在屏幕上占据的宽高是各条边投影长度之和。
  // 环绕时使用整个旋转周期的最大宽度，防止边缘被裁或画面忽大忽小。
  function fitHeight(y: number, p: number, orbit = false) {
    const [w, h, l] = extents;
    const c = Math.abs(Math.cos(y)), s = Math.abs(Math.sin(y));
    const width = orbit ? Math.hypot(w, l) : w * c + l * s;
    const depth = orbit ? width : w * s + l * c;
    const height = h * Math.abs(Math.cos(p)) + depth * Math.abs(Math.sin(p));
    return 1.12 * Math.max(height, width / camera.aspect, 0.01);
  }

  $effect(() => {
    const orbit = autoOrbit;
    if (!ready || !camera) return;
    frameHeight = fitHeight(yaw, pitch, orbit);
    requestDraw();
  });

  function draw() {
    if (!renderer || !scene || !camera) return;
    yawGroup.rotation.y = yaw;
    pitchGroup.rotation.x = pitch;
    viewGroup.position.set(panX, panY, 0);
    const halfH = frameHeight / (2 * zoom);
    const halfW = halfH * camera.aspect;
    camera.left = -halfW;
    camera.right = halfW;
    camera.top = halfH;
    camera.bottom = -halfH;
    camera.updateProjectionMatrix();
    if (helpers?.visible) {
      const unit = (2 * halfH) / Math.max(1, host?.clientHeight ?? 1);
      helpers.position.set(-halfW + 42 * unit, -halfH + 74 * unit, 3);
      helpers.scale.setScalar(31 * unit);
      helpers.rotation.set(pitch, yaw, 0, 'XYZ');
    }
    renderer.render(scene, camera);
  }

  function resize() {
    if (!host || !renderer || !camera) return;
    const w = Math.max(1, host.clientWidth);
    const h = Math.max(1, host.clientHeight);
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    frameHeight = fitHeight(yaw, pitch, autoOrbit);
    if (drag.active) anchorDrag();
    requestDraw();
  }

  function containPan() {
    panX = clamp(panX, -PAN_LIMIT, PAN_LIMIT);
    panY = clamp(panY, -PAN_LIMIT, PAN_LIMIT);
  }

  // 仅在松手后使用弹簧，拖动时直接修改与画面共享的四个坐标。
  function moveTo(
    nextYaw: number, nextPitch: number, nextX: number, nextY: number,
    velocity?: { yaw: number; pitch: number; x: number; y: number },
    reset = false
  ) {
    const kind = velocity ? 'release' : 'ui';
    const duration = velocity ? RELEASE_MS : UI_MS;
    const turn = spring(yaw, nextYaw, velocity?.yaw, kind);
    const tilt = spring(pitch, nextPitch, velocity?.pitch, kind);
    const horizontal = spring(panX, nextX, velocity?.x, kind);
    const vertical = spring(panY, nextY, velocity?.y, kind);
    const rotating = nextYaw !== yaw || nextPitch !== pitch;
    // 预设按当前相机的取景比例过渡，长条模型途中也能完整入镜。
    const framing = spring(frameHeight / fitHeight(yaw, pitch, autoOrbit), 1, 0, 'ui');
    const magnification = spring(zoom, 1, 0, 'ui');
    const sample = (elapsed: number) => {
      yaw = turn(elapsed);
      pitch = clamp(tilt(elapsed), -PITCH_LIMIT, PITCH_LIMIT);
      panX = horizontal(elapsed);
      panY = vertical(elapsed);
      if (reset) {
        zoom = magnification(elapsed);
        frameHeight = fitHeight(yaw, pitch, autoOrbit) * framing(elapsed);
      } else if (rotating && zoom === 1) {
        frameHeight = Math.max(frameHeight, fitHeight(yaw, pitch, autoOrbit));
      }
    };
    motion = null;
    if (reduced?.matches || building || (!reset && !rotating && nextX === panX && nextY === panY)) {
      sample(duration);
    } else {
      motion = { start: performance.now(), duration, kind, sample };
    }
    requestDraw();
  }

  function anchorDrag() {
    grab = {
      yaw, pitch, dx: drag.dx, dy: drag.dy,
      panX: inverseRubberBand(panX, -PAN_LIMIT, PAN_LIMIT, PAN_SLACK),
      panY: inverseRubberBand(panY, -PAN_LIMIT, PAN_LIMIT, PAN_SLACK),
      units: frameHeight / zoom / Math.max(1, host?.clientHeight ?? 1)
    };
  }

  function onPointerDown(e: PointerEvent) {
    if (!camera || e.button < 0 || e.button > 2 || !drag.begin(e)) return;
    // 这里的角度和位移就是上一次绘制的位置，取消后不跳向终点。
    motion = null;
    panning = e.button !== 0;
    anchorDrag();
  }

  function onPointerMove(e: PointerEvent) {
    if (!drag.move(e)) return;
    const dx = drag.dx - grab.dx;
    const dy = drag.dy - grab.dy;
    if (panning) {
      const slack = reduced?.matches ? 0 : PAN_SLACK;
      panX = rubberBand(grab.panX + dx * grab.units, -PAN_LIMIT, PAN_LIMIT, slack);
      panY = rubberBand(grab.panY - dy * grab.units, -PAN_LIMIT, PAN_LIMIT, slack);
    } else {
      yaw = grab.yaw + dx * YAW_PER_PX;
      // 在极点之前开始减速，避免绕过 90° 后上下翻转。顶视起拖也不跳。
      const edge = Math.max(PITCH_LIMIT - 0.1, Math.abs(grab.pitch));
      const raw = grab.pitch + dy * PITCH_PER_PX;
      pitch = !reduced?.matches && edge < PITCH_LIMIT
        ? rubberBand(raw, -edge, edge, PITCH_LIMIT - edge)
        : clamp(raw, -PITCH_LIMIT, PITCH_LIMIT);
      if (zoom === 1) frameHeight = Math.max(frameHeight, fitHeight(yaw, pitch, autoOrbit));
    }
    requestDraw();
  }

  function cancelDrag() {
    if (!drag.active) return;
    drag.end();
    containPan();
    requestDraw();
  }

  function onPointerUp(e: PointerEvent) {
    if (!drag.owns(e)) return;
    if (e.type !== 'pointerup') return cancelDrag();
    onPointerMove(e);
    const moved = drag.moved;
    const v = drag.velocity();
    const rawPitch = grab.pitch + (drag.dy - grab.dy) * PITCH_PER_PX;
    drag.end();
    if (!moved && !panning) selectAt(e);
    if (!moved || reduced?.matches) {
      containPan();
      requestDraw();
      return;
    }

    // 角度最多续转约 45°，平移最多续行四分之一屏，快速甩动也能看清模型。
    const travel = frameHeight / zoom * 0.25;
    const speedLimit = Math.min(8, travel * 10);
    // 在阻尼区按映射的局部斜率交接速度，避免松手后突然穿过软边界。
    const slope = (value: number, limit: number, slack: number) =>
      slack > 0 ? Math.max(0, 1 - Math.max(0, Math.abs(value) - limit) / slack) ** 2 : 1;
    const edge = Math.max(PITCH_LIMIT - 0.1, Math.abs(grab.pitch));
    const tiltSpeed = v.y * PITCH_PER_PX * slope(pitch, edge, PITCH_LIMIT - edge);
    const panSpeed = (value: number, speed: number) => panning
      ? clamp(speed * grab.units * slope(value, PAN_LIMIT, PAN_SLACK), -speedLimit, speedLimit)
      : 0;
    const velocity = {
      yaw: panning ? 0 : clamp(v.x * YAW_PER_PX, -10, 10),
      pitch: panning ? 0 : clamp(tiltSpeed, -5, 5),
      x: panSpeed(panX, v.x),
      y: panSpeed(panY, -v.y)
    };
    const projectPan = (position: number, speed: number) =>
      clamp(position + clamp(project(0, speed), -travel, travel), -PAN_LIMIT, PAN_LIMIT);
    const endPitch = panning ? pitch : clamp(rawPitch, -PITCH_LIMIT, PITCH_LIMIT);
    moveTo(
      yaw + clamp(project(0, velocity.yaw), -Math.PI / 4, Math.PI / 4),
      clamp(endPitch + clamp(project(0, velocity.pitch), -0.4, 0.4), -PITCH_LIMIT, PITCH_LIMIT),
      projectPan(panX, velocity.x), projectPan(panY, velocity.y), velocity
    );
  }

  function onWheel(e: WheelEvent) {
    e.preventDefault();
    if (!camera || !renderer) return;
    const rect = renderer.domElement.getBoundingClientRect();
    if (!rect.height || !e.deltaY) return;
    motion = null;
    const prev = zoom;
    zoom = clamp(zoom * Math.pow(1.12, -Math.sign(e.deltaY)), 0.2, 64);
    const delta = frameHeight / rect.height * (1 / zoom - 1 / prev);
    panX += (e.clientX - rect.left - rect.width / 2) * delta;
    panY -= (e.clientY - rect.top - rect.height / 2) * delta;
    containPan();
    if (drag.active) anchorDrag();
    requestDraw();
  }

  function onKey(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey || e.isComposing || drag.active) return;
    const dx = Number(e.key === 'ArrowRight') - Number(e.key === 'ArrowLeft');
    const dy = Number(e.key === 'ArrowDown') - Number(e.key === 'ArrowUp');
    if (e.key === 'Home') {
      setView('reset');
    } else if (e.key === '+' || e.key === '=' || e.key === '-') {
      motion = null;
      containPan();
      zoom = clamp(zoom * (e.key === '-' ? 1 / 1.12 : 1.12), 0.2, 64);
      requestDraw();
    } else if (dx || dy) {
      containPan();
      if (e.shiftKey) {
        const step = 0.08 * frameHeight / zoom;
        moveTo(yaw, pitch, clamp(panX + dx * step, -PAN_LIMIT, PAN_LIMIT),
          clamp(panY - dy * step, -PAN_LIMIT, PAN_LIMIT));
      } else {
        moveTo(yaw + dx * Math.PI / 12, clamp(pitch + dy * Math.PI / 12, -PITCH_LIMIT, PITCH_LIMIT), panX, panY);
      }
    } else return;
    e.preventDefault();
  }

  // 坐标按 y 排序。只绘制可见实例，避免裁剪面上残留邻层的面，
  // 也让拾取和渲染使用完全相同的方块集合。
  function applyLayer(mode: LayerMode, index: number) {
    if (building) return;
    if (selectionBox) selectionBox.visible = false;
    clearSelection();
    const y = Math.max(0, Math.min(layerCount - 1, Math.floor(index)));
    let visible = 0;
    if (sampledCoords) {
      const coords = sampledCoords;
      for (const group of groups) {
        const lowerBound = (layer: number) => {
          let lo = 0, hi = group.indices.length;
          while (lo < hi) {
            const mid = (lo + hi) >>> 1;
            if (coords[group.indices[mid] * 3 + 1] < layer) lo = mid + 1;
            else hi = mid;
          }
          return lo;
        };
        const first = mode === 'single' ? lowerBound(y) : 0;
        const end = mode === 'all' ? group.indices.length : lowerBound(y + 1);
        visible += end - first;
        for (const mesh of group.meshes) {
          const count = end - first;
          // 空层与紧邻的非空层可能有相同的起始下标，仍需更新对应矩阵。
          if (group.first !== first || (first > 0 && count !== mesh.count)) {
            const attr = mesh.instanceMatrix;
            const updated = first ? end : group.indices.length;
            attr.array.set(group.matrices.subarray(first * 16, updated * 16));
            attr.clearUpdateRanges();
            if (updated > first) {
              attr.addUpdateRange(0, (updated - first) * 16);
              attr.needsUpdate = true;
            }
          }
          mesh.count = count;
        }
        group.first = first;
      }
    }
    blocksShown = visible;
    if (boundsBox) boundsBox.visible = highlightSelection && mode === 'all';
    requestDraw();
  }

  function selectAt(e: PointerEvent) {
    if (!THREE || !renderer || !camera || !sampledPositions || !sampledCoords || building) return;
    requestDraw();
    const rect = renderer.domElement.getBoundingClientRect();
    pointer.x = ((e.clientX - rect.left) / rect.width) * 2 - 1;
    pointer.y = -((e.clientY - rect.top) / rect.height) * 2 + 1;
    raycaster.setFromCamera(pointer, camera);
    const hits = raycaster.intersectObjects(meshList, false);
    for (const hit of hits) {
      if (typeof hit.instanceId !== 'number') continue;
      const group: TypeGroup | undefined = hit.object?.userData?.group;
      if (!group) continue;
      const id = group.indices[group.first + hit.instanceId];
      if (id === undefined) continue;
      const x = sampledPositions[id * 3];
      const sy = sampledPositions[id * 3 + 1];
      const z = sampledPositions[id * 3 + 2];
      const coordX = sampledCoords[id * 3] * cellSize;
      const coordY = sampledCoords[id * 3 + 1] * cellSize;
      const coordZ = sampledCoords[id * 3 + 2] * cellSize;
      selectedName = data?.palette?.[group.pid] || 'minecraft:unknown';
      selectedCoords = `${coordX}, ${coordY}, ${coordZ}`;
      if (selectionBox) {
        selectionBox.visible = true;
        selectionBox.position.set(x, sy, z);
        if (data) selectionBox.scale.set(
          Math.min(cellSize, data.width - coordX) / cellSize,
          Math.min(cellSize, data.height - coordY) / cellSize,
          Math.min(cellSize, data.length - coordZ) / cellSize
        );
      }
      return;
    }
    if (selectionBox) selectionBox.visible = false;
    clearSelection();
  }

  function clearSelection() {
    selectedName = '';
    selectedCoords = '';
  }

  function clearModel() {
    if (!modelRoot || !THREE) return;
    drag.end();
    motion = null;
    if (selectionBox) {
      modelRoot.remove(selectionBox);
      selectionBox.geometry?.dispose?.();
      selectionBox.material?.dispose?.();
      selectionBox = null;
    }
    if (boundsBox) {
      modelRoot.remove(boundsBox);
      boundsBox.geometry?.dispose?.();
      boundsBox.material?.dispose?.();
      boundsBox = null;
    }
    for (const group of groups) {
      for (const mesh of group.meshes) {
        modelRoot.remove(mesh);
        mesh.dispose();
      }
      for (const geo of group.geometry) geo.dispose?.();
      for (const mat of group.materials) mat.dispose?.();
    }
    groups = [];
    meshList = [];
    allMaterials = [];
    sampledPositions = null;
    sampledCoords = null;
    requestDraw();
    blocksShown = 0;
    progress = 0;
    textureWarning = '';
    clearSelection();
  }

  function nextFrame(): Promise<void> {
    return new Promise((resolve) => requestAnimationFrame(() => resolve()));
  }

  function loadThreeTexture(T: ThreeModule, url: string): Promise<any> {
    const hit = sharedTextures.get(url);
    if (hit) return hit;
    const p = new Promise<any>((resolve) => {
      const loader = new T.TextureLoader();
      loader.load(
        url,
        (tex) => {
          tex.colorSpace = T.SRGBColorSpace;
          tex.magFilter = T.NearestFilter;
          tex.minFilter = T.NearestMipmapLinearFilter;
          tex.generateMipmaps = true;
          // 流水、岩浆等动画图集沿纵向排列。静态预览仅取第一帧。
          const { width, height } = tex.image;
          if (height > width && height % width === 0) {
            tex.repeat.y = width / height;
            tex.offset.y = 1 - tex.repeat.y;
          }
          tex.wrapS = T.ClampToEdgeWrapping;
          tex.wrapT = T.ClampToEdgeWrapping;
          tex.needsUpdate = true;
          resolve(tex);
        },
        undefined,
        () => {
          const data = new Uint8Array([255, 47, 160, 255]);
          const tex = new T.DataTexture(data, 1, 1, T.RGBAFormat);
          tex.needsUpdate = true;
          resolve(tex);
        }
      );
    });
    if (sharedTextures.size >= 1024) sharedTextures.clear();
    sharedTextures.set(url, p);
    return p;
  }

  function materialFlags(id: string) {
    const path = id.replace('minecraft:', '');
    const water = path === 'water' || path === 'bubble_column';
    const transparent = water || /glass|^ice$|slime_block|honey_block|portal|^beacon$/.test(path);
    return {
      transparent,
      alphaTest: transparent ? 0.015 : 0.3,
      opacity: water ? 0.76 : 1,
      depthWrite: !transparent,
      color: water ? 0x538aee : 0xffffff
    };
  }

  function stateProps(stateId: string): Record<string, string> {
    const out: Record<string, string> = {};
    const start = stateId.indexOf('[');
    if (start < 0) return out;
    const raw = stateId.slice(start + 1).replace(/\]$/, '');
    for (const part of raw.split(',')) {
      const [k, v] = part.split('=');
      if (k && v) out[k.trim()] = v.trim();
    }
    return out;
  }

  function shapeOf(stateId: string): string {
    const id = baseBlockId(stateId);
    const path = id.replace('minecraft:', '');
    if (path.endsWith('_wall_sign')) return 'wall_sign';
    if (path.endsWith('_sign')) return 'sign';
    if (path === 'chest' || path === 'trapped_chest') return 'chest';
    if (path.endsWith('_stairs')) return 'stairs';
    if (path.endsWith('_slab')) return 'slab';
    if (path.endsWith('_door') && !path.endsWith('_trapdoor')) return 'door';
    if (path.endsWith('_trapdoor')) return 'trapdoor';
    if (path.endsWith('_carpet') || path.endsWith('_moss_carpet')) return 'carpet';
    if (path === 'snow' || path.endsWith('_snow')) return 'snow';
    if (
      /(_sapling|_flower|_tulip|_orchid|_dandelion|_poppy|_bush|_fern|short_grass|tall_grass|_mushroom|wheat|carrots|potatoes|beetroots|kelp|seagrass|vine)/.test(
        path
      )
    ) {
      return 'cross';
    }
    return 'cube';
  }

  function buildGeometry(T: ThreeModule, shape: string, props: Record<string, string>): any[] {
    const mk = (w: number, h: number, d: number, x = 0, y = 0, z = 0, ry = 0) => {
      const geo = new T.BoxGeometry(w, h, d);
      if (ry) geo.rotateY(ry);
      geo.translate(x, y, z);
      return geo;
    };
    if (shape === 'wall_sign') return [mk(1, 0.5, 0.125, 0, 0, 0.4375)];
    if (shape === 'sign') return [mk(1, 0.5, 0.125, 0, 0.25), mk(0.125, 0.5, 0.125, 0, -0.25)];
    if (shape === 'chest') return [mk(0.875, 0.875, 0.875, 0, -0.0625), mk(0.125, 0.25, 0.0625, 0, 0, -0.46875)];
    if (shape === 'slab') {
      const type = props.type || '';
      if (type === 'double') return [mk(1, 1, 1)];
      const top = type === 'top' || props.half === 'top';
      return [mk(1, 0.5, 1, 0, top ? 0.25 : -0.25, 0)];
    }
    if (shape === 'stairs') {
      const top = props.half === 'top';
      const base = mk(1, 0.5, 1, 0, top ? 0.25 : -0.25, 0);
      const step = mk(1, 0.5, 0.5, 0, top ? -0.25 : 0.25, -0.25);
      return [base, step];
    }
    if (shape === 'door') {
      return [mk(1, 1, 0.16)];
    }
    if (shape === 'trapdoor') {
      const top = props.half === 'top';
      return [mk(1, 0.16, 1, 0, top ? 0.42 : -0.42, 0)];
    }
    if (shape === 'carpet') {
      return [mk(1, 0.0625, 1, 0, -0.46875, 0)];
    }
    if (shape === 'snow') {
      const layers = Math.max(1, Math.min(8, Number.parseInt(props.layers || '1', 10) || 1));
      const height = layers / 8;
      return [mk(1, height, 1, 0, -0.5 + height / 2, 0)];
    }
    if (shape === 'cross') {
      return [mk(1, 1, 0.06, 0, 0, 0, Math.PI / 4), mk(1, 1, 0.06, 0, 0, 0, -Math.PI / 4)];
    }
    return [mk(1, 1, 1)];
  }

  function instanceRotation(stateId: string, props: Record<string, string>): [number, number, number] {
    let rx = 0;
    let ry = 0;
    const block = baseBlockId(stateId).replace('minecraft:', '');
    const facing = props.facing;
    if (facing === 'east') ry = -Math.PI / 2;
    else if (facing === 'south') ry = Math.PI;
    else if (facing === 'west') ry = Math.PI / 2;
    if (block.endsWith('_sign') && props.rotation) ry = -Number(props.rotation) * Math.PI / 8;
    if (props.axis === 'x') return [0, 0, -Math.PI / 2];
    else if (props.axis === 'z') rx = -Math.PI / 2;
    if (props.open === 'true') {
      if (block.endsWith('_trapdoor')) {
        rx += props.half === 'top' ? -Math.PI / 2 : Math.PI / 2;
      } else if (facing || props.hinge) {
        ry += props.hinge === 'right' ? -Math.PI / 2 : Math.PI / 2;
      }
    }
    return [rx, ry, 0];
  }

  async function rebuild(d: SchematicPreview) {
    if (!THREE || !modelRoot) return;
    const gen = ++buildGen;
    building = true;
    progress = 0;
    blocksShown = 0;
    failed = '';
    downsampled = !!d.downsampled;
    textureWarning = '';
    clearModel();

    try {
      const originalW = Math.max(1, d.width);
      const originalH = Math.max(1, d.height);
      const originalL = Math.max(1, d.length);
      const cell = d.sparse ? 1 : Math.max(1, d.stride || 1);
      cellSize = cell;
      layerCount = Math.max(1, d.grid_height);
      const T = THREE;
      const scale = 2.2 / Math.max(1, originalW, originalH, originalL);
      extents = [originalW * scale, originalH * scale, originalL * scale];
      modelRoot.scale.setScalar(scale);
      modelRoot.position.set(0, -extents[1] / 2, 0);
      modelRoot.visible = false;
      setView('reset');

      let pos: Float64Array;
      let outPids: Uint16Array;
      let coords: Int32Array;
      let out = 0;

      if (d.sparse) {
        const posRaw = atob(d.sparse_positions || '');
        const pidRaw = atob(d.sparse_pids || '');
        const count = Math.floor(posRaw.length / 6);
        if (pidRaw.length < count * 2 || posRaw.length % 6) throw new Error('投影坐标数据不完整');
        if (count === 0) {
          building = false;
          blocksShown = 0;
          return;
        }
        const pBytes = new Uint8Array(posRaw.length);
        for (let i = 0; i < posRaw.length; i++) pBytes[i] = posRaw.charCodeAt(i);
        const pidBytes = new Uint8Array(pidRaw.length);
        for (let i = 0; i < pidRaw.length; i++) pidBytes[i] = pidRaw.charCodeAt(i);
        const pView = new DataView(pBytes.buffer);
        const pidView = new DataView(pidBytes.buffer);
        pos = new Float64Array(count * 3);
        outPids = new Uint16Array(count);
        coords = new Int32Array(count * 3);
        for (let i = 0; i < count; i++) {
          const x = pView.getUint16(i * 6, true);
          const y = pView.getUint16(i * 6 + 2, true);
          const z = pView.getUint16(i * 6 + 4, true);
          coords[i * 3] = x;
          coords[i * 3 + 1] = y;
          coords[i * 3 + 2] = z;
          // CPU 端使用 f64 相对坐标；渲染前才转为 GPU 矩阵，避免远距离精度问题
          pos[i * 3] = x - originalW / 2 + 0.5;
          pos[i * 3 + 1] = y + 0.5;
          pos[i * 3 + 2] = z - originalL / 2 + 0.5;
          outPids[i] = pidView.getUint16(i * 2, true);
          out++;
        }
      } else {
        const w = Math.max(1, Math.floor(d.grid_width));
        const h = Math.max(1, Math.floor(d.grid_height));
        const l = Math.max(1, Math.floor(d.grid_length));
        const cells = w * h * l;
        const raw = atob(d.blocks || '');
        if (raw.length < cells * 2) throw new Error('投影方块数据不完整');
        const bytes = new Uint8Array(raw.length);
        for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
        const view = new DataView(bytes.buffer);
        const pids = new Uint16Array(cells);
        let nonAir = 0;
        for (let i = 0; i < cells; i++) {
          const v = view.getUint16(i * 2, true);
          pids[i] = v;
          if (v !== 0) nonAir++;
        }
        if (gen !== buildGen || disposed) return;
        if (nonAir === 0) {
          building = false;
          blocksShown = 0;
          return;
        }
        // 后端已经按空间合并超限投影，前端不能再按遍历顺序丢弃实例。
        const maxCount = nonAir;
        pos = new Float64Array(maxCount * 3);
        outPids = new Uint16Array(maxCount);
        coords = new Int32Array(maxCount * 3);
        for (let y = 0; y < h; y++) {
          for (let z = 0; z < l; z++) {
            const row = (y * l + z) * w;
            for (let x = 0; x < w; x++) {
              const p = pids[row + x];
              if (p === 0) continue;
              coords[out * 3] = x;
              coords[out * 3 + 1] = y;
              coords[out * 3 + 2] = z;
              pos[out * 3] = x * cell - originalW / 2 + Math.min(cell, originalW - x * cell) / 2;
              pos[out * 3 + 1] = y * cell + Math.min(cell, originalH - y * cell) / 2;
              pos[out * 3 + 2] = z * cell - originalL / 2 + Math.min(cell, originalL - z * cell) / 2;
              outPids[out] = p;
              out++;
              if (out >= maxCount) break;
            }
            if (out >= maxCount) break;
          }
          if (out >= maxCount) break;
        }
      }

      if (gen !== buildGen || disposed) return;
      sampledPositions = pos;
      sampledCoords = coords;

      // 异步加载当前版本原版/资源包贴图；失败只标记缺失，不中断预览
      textureLoading = true;
      const ids = Array.from(new Set(outPids), (pid) => d.palette[pid]).filter(Boolean);
      const textureSets = await loadBlockTextures(version, ids);
      if (gen !== buildGen || disposed) return;
      textureLoading = false;
      const missingCount = ids.filter((id) => textureSets.get(id)?.missing !== false).length;
      if (missingCount > 0) {
        textureWarning = `${missingCount} 种方块状态缺少本地贴图，已显示统一占位图`;
      }

      // 预加载所有贴图图片，之后按方块类型创建材质
      const urls = new Set<string>();
      for (const id of ids) {
        const set = textureSets.get(id);
        if (!set || set.missing || !set.images.length) {
          urls.add(missingTextureUrl());
        } else {
          for (const image of set.images) urls.add(textureUrlFromBase64(image));
        }
      }
      const textureMap = new Map<string, any>();
      await Promise.all(
        [...urls].map(async (url) => {
          textureMap.set(url, await loadThreeTexture(T, url));
        })
      );
      if (gen !== buildGen || disposed) return;

      const byPid = new Map<number, number[]>();
      for (let i = 0; i < out; i++) {
        const pid = outPids[i];
        if (!pid) continue;
        let list = byPid.get(pid);
        if (!list) {
          list = [];
          byPid.set(pid, list);
        }
        list.push(i);
      }


      for (const [pid, indices] of byPid) {
        if (gen !== buildGen || disposed) return;
        const stateId = d.palette[pid] || 'minecraft:unknown';
        const baseId = baseBlockId(stateId);
        const set: BlockTextureSet = textureSets.get(stateId) ?? {
          id: stateId,
          images: [],
          faces: [0, 0, 0, 0, 0, 0],
          missing: true
        };
        const props = stateProps(stateId);
        // 优先采用当前版本和资源包定义的真实模型。合并后的单元用整格表示。
        const model = cell === 1 ? buildBlockModel(T, stateId, set) : null;
        const shape = cell === 1 ? shapeOf(stateId) : 'cube';
        const geometries = model ? [model.geometry] : buildGeometry(T, shape, props);
        const flags = materialFlags(baseId);
        const faceImages = model?.images ?? set.faces;
        const materials = faceImages.map((index) => {
          const image = set.images[index];
          const url = image ? textureUrlFromBase64(image) : missingTextureUrl();
          return new T.MeshLambertMaterial({
            ...flags,
            map: textureMap.get(url),
            vertexColors: !!model,
            side: !model && shape === 'cross' ? T.DoubleSide : T.FrontSide,
            wireframe
          });
        });
        // 模型自带 blockstate 旋转，不能再按 facing 旋转第二次。
        const [rx, ry, rz] = model || cell > 1 ? [0, 0, 0] : instanceRotation(stateId, props);
        const group: TypeGroup = {
          pid,
          stateId,
          indices,
          first: 0,
          matrices: new Float32Array(indices.length * 16),
          meshes: [],
          materials,
          geometry: geometries
        };
        const count = indices.length;
        for (const geometry of geometries) {
          const mesh = new T.InstancedMesh(geometry, materials, count);
          mesh.instanceMatrix.setUsage(T.DynamicDrawUsage);
          mesh.count = 0;
          mesh.frustumCulled = false;
          mesh.userData.group = group;
          mesh.userData.rotation = [rx, ry, rz];
          group.meshes.push(mesh);
          meshList.push(mesh);
          modelRoot.add(mesh);
        }
        allMaterials.push(...materials);
        groups.push(group);
      }

      // 分帧填充实例矩阵，避免大投影卡住 UI
      const matrix = new T.Matrix4();
      const quat = new T.Quaternion();
      const euler = new T.Euler();
      const position = new T.Vector3();
      const size = new T.Vector3(1, 1, 1);
      let lastYield = performance.now();
      let done = 0;
      for (const group of groups) {
        const [rx, ry, rz] = group.meshes[0]?.userData?.rotation ?? [0, 0, 0];
        euler.set(rx, ry, rz, 'YXZ');
        quat.setFromEuler(euler);
        let cursor = 0;
        while (cursor < group.indices.length) {
          if (gen !== buildGen || disposed) return;
          const startCursor = cursor;
          const end = Math.min(group.indices.length, cursor + 6000);
          for (; cursor < end; cursor++) {
            const id = group.indices[cursor];
            position.set(pos[id * 3], pos[id * 3 + 1], pos[id * 3 + 2]);
            if (cell > 1) {
              size.set(
                Math.min(cell, originalW - coords[id * 3] * cell),
                Math.min(cell, originalH - coords[id * 3 + 1] * cell),
                Math.min(cell, originalL - coords[id * 3 + 2] * cell)
              );
            }
            matrix.compose(position, quat, size).toArray(group.matrices, cursor * 16);
          }
          done += end - startCursor;
          blocksShown = done;
          progress = out > 0 ? done / out : 1;
          if (performance.now() - lastYield > 10) {
            await nextFrame();
            if (gen !== buildGen || disposed) return;
            lastYield = performance.now();
          }
        }
        for (const mesh of group.meshes) {
          mesh.instanceMatrix.array.set(group.matrices);
          mesh.instanceMatrix.needsUpdate = true;
          mesh.count = group.indices.length;
          // 所有切层都在原包围球内，无需随滑块反复计算。
          mesh.boundingSphere = new T.Sphere(
            new T.Vector3(0, originalH / 2, 0),
            Math.hypot(originalW, originalH, originalL) / 2 + 2
          );
        }
      }
      if (gen !== buildGen || disposed) return;
      blocksShown = out;
      progress = 1;
      building = false;
      modelRoot.visible = true;

      // 包围盒与选框
      const boxGeo = new T.BoxGeometry(originalW, originalH, originalL);
      boundsBox = new T.LineSegments(
        new T.EdgesGeometry(boxGeo),
        new T.LineBasicMaterial({ color: 0x3886c9, transparent: true, opacity: 0.48 })
      );
      boundsBox.position.set(0, originalH / 2, 0);
      boundsBox.visible = highlightSelection && layerMode === 'all';
      boxGeo.dispose();
      modelRoot.add(boundsBox);

      const selGeo = new T.BoxGeometry(cell * 1.04, cell * 1.04, cell * 1.04);
      selectionBox = new T.LineSegments(
        new T.EdgesGeometry(selGeo),
        new T.LineBasicMaterial({ color: 0xffe08a })
      );
      selectionBox.visible = false;
      selGeo.dispose();
      modelRoot.add(selectionBox);

      applyLayer(layerMode, layerIndex);
    } catch (e) {
      if (gen === buildGen) {
        failed = e instanceof Error ? e.message : String(e);
        building = false;
        textureLoading = false;
      }
    }
  }

  export function setView(view: ViewPreset) {
    if (!camera) return;
    drag.end();
    if (view === 'reset') {
      // 平面像素画应从有图案的一侧直接看，避免初始画面只剩一条线。
      const [w, h, l] = extents;
      if (l * 12 < Math.min(w, h)) view = 'front';
      else if (w * 12 < Math.min(h, l)) view = 'side';
      else if (h * 12 < Math.min(w, l)) view = 'top';
    }
    const angles: Record<ViewPreset, [number, number]> = {
      front: [0, 0],
      side: [Math.PI / 2, 0],
      top: [0, PITCH_LIMIT],
      iso: [Math.PI / 4, ISO_PITCH],
      reset: [DEFAULT_YAW, DEFAULT_PITCH]
    };
    const [y, p] = angles[view];
    const nearest = y + Math.round((yaw - y) / (Math.PI * 2)) * Math.PI * 2;
    moveTo(nearest, p, 0, 0, undefined, true);
  }

  export function resetView() {
    setView('reset');
  }

  export function downloadScreenshot(filename = 'schematic-preview.png') {
    if (!renderer || !scene || !camera || building || failed) return;
    draw();
    const a = document.createElement('a');
    a.href = renderer.domElement.toDataURL('image/png');
    a.download = filename;
    a.click();
  }

  const statusText = $derived(
    textureLoading
      ? '正在读取本地方块贴图…'
      : building
        ? `正在构建方块 ${Math.round(progress * 100)}%`
        : blocksShown > 0
          ? `已显示 ${blocksShown.toLocaleString()} 个方块`
          : data && ready && !failed
            ? (layerMode === 'all' ? '投影中没有可显示的方块' : '当前范围没有方块')
            : ''
  );
</script>

<div class="schematic-host" bind:this={host}>
  {#if libLoading}
    <div class="preview-overlay"><span class="spin"></span> 正在加载 3D 渲染…</div>
  {:else if failed}
    <div class="preview-overlay error" role="alert">3D 预览不可用：{failed}</div>
  {:else if !data}
    <div class="preview-overlay">从左侧选择一个投影文件</div>
  {/if}

  {#if building || textureLoading}
    <div class="build-badge"><span class="spin"></span> {statusText}</div>
  {:else if statusText}
    <div class="build-badge">{statusText}</div>
  {/if}

  {#if downsampled && data}
    <div class="sample-badge">
      {data.sparse ? '非空气方块抽样' : `采样预览 1/${data.stride}`}
    </div>
  {/if}

  {#if textureWarning}
    <div class="texture-warning">{textureWarning}</div>
  {/if}

  {#if selectedName}
    <div class="selected-badge" role="status">
      <span class="selected-name">{selectedName}</span>
      <span class="selected-coords">坐标 {selectedCoords}</span>
    </div>
  {/if}
</div>

<style>
  .schematic-host {
    position: relative;
    width: 100%;
    height: 100%;
    min-height: 0;
    cursor: grab;
    background: transparent;
    overflow: hidden;
  }
  .schematic-host:active { cursor: grabbing; }
  .preview-overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--text-dim);
    font-size: 12px;
    pointer-events: none;
  }
  .preview-overlay.error { color: var(--warn); }
  .build-badge,
  .sample-badge,
  .selected-badge,
  .texture-warning {
    position: absolute;
    z-index: 2;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border-radius: var(--radius-sm);
    background: var(--surface);
    font-variant-numeric: tabular-nums;
    border: 1px solid var(--border);
    color: var(--text-dim);
    font-size: 10.5px;
    padding: 4px 8px;
    pointer-events: none;
  }
  .build-badge { left: 10px; bottom: 10px; }
  .sample-badge { right: 10px; top: 10px; }
  .texture-warning { left: 10px; bottom: 40px; max-width: calc(100% - 20px); color: var(--warn); }
  .selected-badge {
    left: 10px;
    top: 10px;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    max-width: 60%;
  }
  .selected-name {
    color: var(--text);
    font-size: 10.5px;
    font-weight: 600;
    font-family: var(--mono, monospace);
    word-break: break-all;
  }
  .selected-coords { font-family: var(--mono, monospace); font-size: 10px; }
</style>
