<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import {
    DragTrack, RELEASE_MS, UI_MS, clamp, inverseRubberBand, project, rubberBand, spring
  } from '$lib/gesture';
  import { defaultSkinDataUrl } from '$lib/skin-utils';

  import type { SkinAppearance, SkinVoxelStatus } from '$lib/skin-scene';
  import type { SkinModel, SkinModelChoice } from '$lib/skin-pixels';

  type SkinScene = ReturnType<typeof import('$lib/skin-scene').createSkinScene>;

  interface Props {
    skin?: string;
    cape?: string;
    model?: SkinModelChoice;
    autoRotate?: boolean;
    voxelized?: boolean;
    preserveOuter?: boolean;
    onModel?(model: SkinModel): void;
    onVoxelStatus?(status: SkinVoxelStatus | null): void;
  }

  let {
    skin = '', cape = '', model = 'classic', autoRotate = true,
    voxelized = false, preserveOuter = false, onModel, onVoxelStatus
  }: Props = $props();

  let host = $state<HTMLDivElement | null>(null);
  let loading = $state(true);
  let failed = $state('');
  let scene = $state.raw<SkinScene>();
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

  $effect(() => {
    autoRotateOn = !reduced.current && autoRotate;
    if (reduced.current && scene) {
      // 复位是明确选择的目标，惯性则停在当前角度。
      if (motion?.duration === UI_MS) sampleMotion(motion.duration);
      else scene.rotation.x = clamp(scene.rotation.x, -PITCH, PITCH);
      motion = undefined;
    }
    lastFrame = 0;
    invalidate();
  });

  $effect(() => {
    if (!scene) return;
    const load = new AbortController();
    const appearance: SkinAppearance = {
      skin: skin || defaultSkinDataUrl(),
      cape, model, preserveOuter
    };
    void updateAppearance(scene, appearance, load.signal);
    return () => load.abort();
  });

  $effect(() => {
    if (scene) scene.setVoxelized(voxelized);
    else if (failed && voxelized) onVoxelStatus?.('unavailable');
  });

  onMount(async () => {
    const elHost = host;
    if (!elHost) return;
    try {
      const { createSkinScene } = await import('$lib/skin-scene');
      if (disposed) return;
      const preview = createSkinScene({
        distance: HOME.distance,
        pixelRatio: Math.min(window.devicePixelRatio || 1, 2),
        onVoxelStatus(status) {
          onVoxelStatus?.(status);
          invalidate();
        }
      });
      scene = preview;
      preview.rotation.set(HOME.pitch, HOME.yaw, 0);
      Object.assign(preview.canvas.style, {
        width: '100%', height: '100%', display: 'block', touchAction: 'none'
      });
      elHost.appendChild(preview.canvas);
      attachControls(elHost, preview.canvas);
    } catch (error) {
      failed = error instanceof Error ? error.message : String(error);
      loading = false;
    }
  });

  onDestroy(() => {
    disposed = true;
    listeners.abort();
    drag.end();
    if (raf) cancelAnimationFrame(raf);
    resizeObserver?.disconnect();
    scene?.dispose();
  });

  function attachControls(elHost: HTMLElement, el: HTMLCanvasElement) {
    resizeObserver = new ResizeObserver(() => resize());
    resizeObserver.observe(elHost);
    resize();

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
    if (!disposed && scene && !document.hidden && !raf) raf = requestAnimationFrame(draw);
  }

  function sampleMotion(elapsed: number) {
    if (!motion || !scene) return;
    scene.rotation.y = motion.yaw(elapsed);
    scene.rotation.x = clamp(motion.pitch(elapsed), -PITCH - EXTRA, PITCH + EXTRA);
    if (motion.distance) scene.camera.position.z = motion.distance(elapsed);
    if (elapsed >= motion.duration) motion = undefined;
  }

  function draw(now: number) {
    raf = 0;
    if (disposed || document.hidden || !scene) return;
    const rotating = autoRotateOn && !drag.active && !loading && !failed;
    if (motion) sampleMotion(Math.max(0, now - motion.start));
    else if (rotating && lastFrame) scene.rotation.y += 0.00036 * Math.min(now - lastFrame, 64);
    lastFrame = now;
    scene.draw();
    if (motion || rotating) invalidate();
  }

  function prevent(e: Event) {
    e.preventDefault();
  }

  function resize() {
    if (!host || !scene) return;
    scene.setSize(Math.max(1, host.clientWidth), Math.max(1, host.clientHeight));
    invalidate();
  }

  function onPointerDown(e: PointerEvent) {
    if (!scene || e.button !== 0 || !drag.begin(e)) return;
    motion = undefined;
    startYaw = scene.rotation.y;
    startPitch = inverseRubberBand(scene.rotation.x, -PITCH, PITCH, EXTRA);
    lastFrame = 0;
  }

  function onPointerMove(e: PointerEvent) {
    if (!scene || !drag.move(e)) return;
    scene.rotation.y = startYaw + drag.dx * YAW_PER_PX;
    const slack = reduced.current ? 0 : EXTRA;
    scene.rotation.x = rubberBand(startPitch + drag.dy * PITCH_PER_PX, -PITCH, PITCH, slack);
    invalidate();
  }

  function cancelDrag() {
    if (!scene || !drag.active) return;
    drag.end();
    scene.rotation.x = clamp(scene.rotation.x, -PITCH, PITCH);
    resume();
  }

  function onPointerUp(e: PointerEvent) {
    if (!scene || !drag.owns(e)) return;
    if (e.type !== 'pointerup') return cancelDrag();
    onPointerMove(e);
    const velocity = drag.moved && !reduced.current ? drag.velocity() : { x: 0, y: 0 };
    drag.end();

    // 限制短促甩动的总转角，防止高速输入使模型连续转圈。
    const { x: pitch, y: yaw } = scene.rotation;
    const vy = clamp(velocity.x * YAW_PER_PX, -12, 12);
    // 俯仰已经受阻时，弹簧继承屏幕上实际显示的速度。
    const excess = Math.max(0, Math.abs(pitch) - PITCH);
    const slope = (1 - excess / EXTRA) ** 2;
    const vp = clamp(velocity.y * PITCH_PER_PX, -4, 4) * slope;
    const endYaw = clamp(project(yaw, vy), yaw - Math.PI / 2, yaw + Math.PI / 2);
    const endPitch = clamp(project(pitch, vp), -PITCH, PITCH);
    if (reduced.current) {
      scene.rotation.x = endPitch;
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
    if (!scene) return;
    // 滚轮接管缩放，不影响当前旋转。
    if (motion) motion.distance = undefined;
    scene.camera.position.z = clamp(scene.camera.position.z + delta, 2.6, 6.2);
    invalidate();
  }

  function onWheel(e: WheelEvent) {
    e.preventDefault();
    zoom(e.deltaY * 0.0018);
  }

  function onKey(e: KeyboardEvent) {
    if (!scene || drag.active || e.altKey || e.ctrlKey || e.metaKey || e.isComposing) return;
    switch (e.key) {
      case 'Home': resetView(); break;
      case '+': case '=': zoom(-0.25); break;
      case '-': zoom(0.25); break;
      case 'ArrowLeft': case 'ArrowRight': case 'ArrowUp': case 'ArrowDown': {
        motion = undefined;
        const dy = e.key === 'ArrowUp' ? -1 : e.key === 'ArrowDown' ? 1 : 0;
        const dx = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
        scene.rotation.y += dx * Math.PI / 12;
        scene.rotation.x = clamp(scene.rotation.x + dy * 0.1, -PITCH, PITCH);
        invalidate();
        break;
      }
      default: return;
    }
    e.preventDefault();
  }

  async function updateAppearance(preview: SkinScene, appearance: SkinAppearance, signal: AbortSignal) {
    loading = true;
    failed = '';
    try {
      const resolved = await preview.setAppearance(appearance, signal);
      if (resolved && !disposed && !signal.aborted) onModel?.(resolved);
    } catch (error) {
      if (!disposed && !signal.aborted) failed = error instanceof Error ? error.message : String(error);
    } finally {
      if (!disposed && !signal.aborted) {
        loading = false;
        invalidate();
      }
    }
  }

  export function resetView() {
    if (!scene) return;
    drag.end();
    const { x: pitch, y: yaw } = scene.rotation;
    const turn = Math.PI * 2;
    const nearest = HOME.yaw + Math.round((yaw - HOME.yaw) / turn) * turn;
    motion = {
      start: performance.now(),
      duration: UI_MS,
      yaw: spring(yaw, nearest, 0, 'ui'),
      pitch: spring(pitch, HOME.pitch, 0, 'ui'),
      distance: spring(scene.camera.position.z, HOME.distance, 0, 'ui')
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
