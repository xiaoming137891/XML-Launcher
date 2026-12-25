<script lang="ts">
  import { selection as slideSelection } from '$lib/selection';
  import { onDestroy, onMount, tick } from 'svelte';
  import { arrowFocus } from '$lib/motion';
  import MyCard from '$lib/components/MyCard.svelte';
  import HomeSettings from './HomeSettings.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import { hint } from '$lib/stores/app';

  type UiCategory = 'glass' | 'solid';
  type UiMode = 'system' | 'light' | 'dark';
  type FillMode = 'cover' | 'contain' | 'stretch' | 'tile';

  interface IconSlot {
    key: string;
    label: string;
    group: string;
  }

  const ICON_SLOTS: IconSlot[] = [
    { key: 'avatar', label: '标题栏标志', group: '标题栏' },
    { key: 'primary', label: '主按钮图标', group: '按钮' },
    { key: 'side1', label: '启动游戏', group: '导航栏' },
    { key: 'side2', label: '资源下载', group: '导航栏' },
    { key: 'side3', label: '版本选择', group: '导航栏' },
    { key: 'side4', label: '版本设置', group: '导航栏' },
    { key: 'side5', label: '联机', group: '导航栏' },
    { key: 'side6', label: '日志帮助', group: '导航栏' },
    { key: 'side7', label: '皮肤', group: '导航栏' },
    { key: 'side8', label: '启动器设置', group: '导航栏' },
    { key: 'tab1', label: '账号', group: '设置选项卡' },
    { key: 'tab2', label: 'Java', group: '设置选项卡' },
    { key: 'tab3', label: '启动', group: '设置选项卡' },
    { key: 'tab4', label: '更新', group: '设置选项卡' },
    { key: 'tab5', label: '个性化', group: '设置选项卡' },
    { key: 'tab6', label: '关于', group: '设置选项卡' }
  ];

  const FILL_MODES: Array<{ key: FillMode; label: string }> = [
    { key: 'cover', label: '铺满' },
    { key: 'contain', label: '适应' },
    { key: 'stretch', label: '拉伸' },
    { key: 'tile', label: '平铺' }
  ];

  const FONT_OPTIONS = [
    { value: '', label: '默认（微软雅黑）' },
    { value: '"Microsoft YaHei", "Microsoft YaHei UI", "PingFang SC", sans-serif', label: '微软雅黑' },
    { value: 'SimSun, "Songti SC", serif', label: '宋体' },
    { value: 'KaiTi, "Kaiti SC", serif', label: '楷体' },
    { value: 'Consolas, "Courier New", monospace', label: '等宽字体' }
  ];

  const WEIGHT_OPTIONS = [
    { value: 300, label: '细体 300' },
    { value: 400, label: '常规 400' },
    { value: 500, label: '中等 500' },
    { value: 600, label: '半粗 600' },
    { value: 700, label: '加粗 700' }
  ];

  let api: any = null;
  // 整体替换配置对象，使用 raw 避免对大量图片字符串做深层代理
  let theme = $state.raw<any>(null);
  let ready = $state(false);
  let glassSupported = $state(true);
  let activeCategory = $state<UiCategory>('glass');
  let mode = $state<UiMode>('system');
  let presets = $state<{ glass: any[]; solid: any[] }>({ glass: [], solid: [] });
  let templates = $state<any[]>([]);
  let templateName = $state('');
  let previewText = $state('');
  let loadError = $state('');
  let saving = $state(false);
  let confirmReset = $state(false);
  let templateToDelete = $state<{ id: string; name: string } | null>(null);

  let bgInput = $state<HTMLInputElement | null>(null);
  let iconInput = $state<HTMLInputElement | null>(null);
  let pendingIconSlot = '';

  let canvasEl = $state<HTMLCanvasElement | null>(null);
  let ctx: CanvasRenderingContext2D | null = null;
  let drawPointer: number | null = null;
  let previousPoint: { x: number; y: number } | undefined;
  let brushColor = $state('#4a9eff');
  let brushSize = $state(6);
  let eraser = $state(false);
  let drawSelect = $state('side1');
  let undoStack: ImageData[] = [];
  let undoCount = $state(0);

  const resolvedMode = $derived.by(() => {
    if (mode === 'light' || mode === 'dark') return mode;
    try {
      return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
    } catch {
      return 'dark';
    }
  });

  const activePresets = $derived(activeCategory === 'glass' ? presets.glass : presets.solid);

  const solidBaseValue = $derived.by(() => {
    if (!theme) return '#ffffff';
    if (theme.solid.customBase && theme.solid.base) return theme.solid.base;
    const p = presets.solid.find((x) => x.id === theme.preset);
    if (!p) return '#ffffff';
    return resolvedMode === 'light' ? p.light.panel : p.dark.panel;
  });

  function currentPreset() {
    return activePresets.find((x) => x.id === theme?.preset) || null;
  }

  const autoTextColor = $derived.by(() => {
    const p = currentPreset();
    if (!p) return '#e6e6f2';
    return resolvedMode === 'light' ? p.light.text : p.dark.text;
  });

  const autoDimColor = $derived.by(() => {
    const p = currentPreset();
    if (!p) return '#9a9ab0';
    return resolvedMode === 'light' ? p.light.dim : p.dark.dim;
  });

  const autoPrimary = $derived.by(() => {
    const p = currentPreset();
    if (!p) return '#4a9eff';
    return resolvedMode === 'light' ? p.light.primary : p.dark.primary;
  });

  const bgColorValue = $derived.by(() => {
    if (!theme) return '#1e1e2e';
    if (theme.background.customColor && theme.background.color) return theme.background.color;
    const p = currentPreset();
    if (!p) return '#1e1e2e';
    return resolvedMode === 'light' ? p.light.base : p.dark.base;
  });

  const textColorValue = $derived(theme?.typography?.textColor || autoTextColor);
  const dimColorValue = $derived(theme?.typography?.dimColor || autoDimColor);
  const navTextValue = $derived(theme?.navigation?.textColor || textColorValue);
  const navDimValue = $derived(theme?.navigation?.dimColor || dimColorValue);
  const navActiveValue = $derived(theme?.navigation?.activeColor || autoPrimary);
  const accentValue = $derived(theme?.navigation?.accentColor || autoPrimary);

  onMount(async () => {
    api = (window as any).XiaomingTheme;
    if (!api) {
      loadError = '外观模块未加载，请重启启动器。';
      return;
    }
    try {
      await api.ready;
      syncFromApi();
    } catch {
      loadError = '读取外观配置失败，请重新打开个性化设置。';
      return;
    }
    ready = true;
    await tick();
    initCanvas();

    // 旧配置升级：已经有背景图片但从未指定文字颜色时，按图片亮度自动修正一次
    if (
      theme.background.image &&
      !theme.typography.textColor &&
      !theme.typography.dimColor &&
      !theme.navigation.textColor &&
      !theme.navigation.dimColor
    ) {
      await computeAutoContrast();
    }
  });

  onDestroy(stopDrawing);

  function syncFromApi() {
    theme = api.getConfig();
    activeCategory = theme.category;
    mode = theme.mode;
    presets = api.getPresets();
    templates = api.getTemplates();
    glassSupported = api.isGlassSupported();
  }

  function cloneTheme(): any {
    const c = theme;
    return {
      ...c,
      background: { ...c.background },
      glass: { ...c.glass },
      solid: { ...c.solid },
      icons: { ...c.icons },
      templates: c.templates
    };
  }

  function commit(next: any) {
    theme = api.apply(next);
    templates = api.getTemplates();
    activeCategory = theme.category;
    mode = theme.mode;
  }

  function labelOf(slot: string): string {
    return ICON_SLOTS.find((s) => s.key === slot)?.label || '图标';
  }

  function inputValue(e: Event): string {
    return (e.currentTarget as HTMLInputElement).value;
  }

  function numberValue(e: Event): number {
    return Number((e.currentTarget as HTMLInputElement).value);
  }

  function pct(value: number): string {
    return `${Math.round(value * 100)}%`;
  }

  function presetSwatch(p: any): string {
    return resolvedMode === 'light' ? p.light.panel : p.dark.panel;
  }

  function selectCategory(category: UiCategory) {
    if (category === activeCategory) return;
    theme = api.setCategory(category);
    templates = api.getTemplates();
    activeCategory = theme.category;
    mode = theme.mode;
  }

  function selectPreset(id: string) {
    theme = api.applyPreset(activeCategory, id);
    templates = api.getTemplates();
    mode = theme.mode;
  }

  function selectMode(next: UiMode) {
    theme = api.setMode(next);
    mode = theme.mode;
  }

  function updateGlass(key: string, value: number | string) {
    const next = cloneTheme();
    next.glass[key] = value;
    next.enabled = true;
    commit(next);
  }

  function updateSolid(key: string, value: number | string | boolean) {
    const next = cloneTheme();
    next.solid[key] = value;
    next.enabled = true;
    commit(next);
  }

  function setSolidBase(color: string) {
    const next = cloneTheme();
    next.solid.base = color;
    next.solid.customBase = true;
    next.enabled = true;
    commit(next);
  }

  function resetSolidBase() {
    const next = cloneTheme();
    next.solid.customBase = false;
    next.solid.base = '';
    commit(next);
  }

  /* ---------------- 全局背景 ---------------- */
  async function importBackground(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    try {
      // 只有用户主动点击导入时才读取文件，不会扫描磁盘
      const data = await api.readImage(file, {
        maxSize: 1920,
        mime: 'image/jpeg',
        quality: 0.86,
        limitBytes: api.maxImageBytes.background
      });
      // 用户还没有手动指定文字颜色时，根据新背景自动选择深色/浅色文字
      const autoText =
        !theme.typography.textColor &&
        !theme.typography.dimColor &&
        !theme.navigation.textColor &&
        !theme.navigation.dimColor;
      theme = api.setBackground(data, theme.background.fill);
      if (autoText) await computeAutoContrast();
      hint('success', '背景图片已应用');
    } catch (err) {
      hint('error', err instanceof Error ? err.message : String(err));
    }
  }

  function removeBackground() {
    theme = api.setBackground('', theme.background.fill);
    hint('info', '已移除背景图片');
  }

  function selectFill(fill: FillMode) {
    theme = api.setFill(fill);
  }

  function setBackgroundColor(color: string) {
    theme = api.setBackgroundColor(color);
  }

  function resetBackgroundColor() {
    theme = api.resetBackgroundColor();
    hint('info', '背景颜色已恢复为当前预设');
  }

  /* ---------------- 文字与小 UI 样式 ---------------- */
  function updateTypography(key: string, value: string | number) {
    theme = api.updateTypography({ [key]: value });
  }

  function updateNavigation(key: string, value: string | number) {
    theme = api.updateNavigation({ [key]: value });
  }

  function hexLuminance(hex: string): number {
    const h = String(hex || '').replace('#', '');
    if (h.length !== 6) return 0.5;
    const parts = [0, 2, 4].map((i) => {
      const v = parseInt(h.slice(i, i + 2), 16) / 255;
      return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * parts[0] + 0.7152 * parts[1] + 0.0722 * parts[2];
  }

  /** 计算背景图片的平均亮度，只处理用户已经导入的图片 */
  function imageLuminance(src: string): Promise<number> {
    return new Promise((resolve) => {
      const img = new Image();
      img.onload = () => {
        try {
          const canvas = document.createElement('canvas');
          canvas.width = 32;
          canvas.height = 32;
          const c = canvas.getContext('2d');
          if (!c) return resolve(0.5);
          c.drawImage(img, 0, 0, 32, 32);
          const data = c.getImageData(0, 0, 32, 32).data;
          let sum = 0;
          let count = 0;
          for (let i = 0; i < data.length; i += 4) {
            if (data[i + 3] < 24) continue;
            const r = data[i] / 255;
            const g = data[i + 1] / 255;
            const b = data[i + 2] / 255;
            sum += 0.2126 * r + 0.7152 * g + 0.0722 * b;
            count++;
          }
          resolve(count ? sum / count : 0.5);
        } catch {
          resolve(0.5);
        }
      };
      img.onerror = () => resolve(0.5);
      img.src = src;
    });
  }

  async function computeAutoContrast(): Promise<boolean> {
    let luma = hexLuminance(bgColorValue);
    if (theme.background.image) luma = await imageLuminance(theme.background.image);
    const dark = luma > 0.55;
    theme = api.updateTypography({
      textColor: dark ? '#1b2331' : '#eef2fb',
      dimColor: dark ? '#59657a' : '#aab4ca'
    });
    theme = api.updateNavigation({ textColor: '', dimColor: '', activeColor: '' });
    return dark;
  }

  async function autoContrast() {
    const dark = await computeAutoContrast();
    hint('success', `已按背景自动切换为${dark ? '深色' : '浅色'}文字`);
  }

  function setTextTone(tone: 'dark' | 'light') {
    theme = api.updateTypography({
      textColor: tone === 'dark' ? '#1b2331' : '#eef2fb',
      dimColor: tone === 'dark' ? '#59657a' : '#aab4ca'
    });
    theme = api.updateNavigation({ textColor: '', dimColor: '', activeColor: '' });
  }

  function resetTextColors() {
    theme = api.updateTypography({ textColor: '', dimColor: '' });
    theme = api.updateNavigation({ textColor: '', dimColor: '', activeColor: '' });
    hint('info', '文字颜色已恢复为跟随预设');
  }

  /* ---------------- 自定义图标 ---------------- */
  function pickIcon(slot: string) {
    pendingIconSlot = slot;
    iconInput?.click();
  }

  async function onIconFile(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file || !pendingIconSlot) return;
    const slot = pendingIconSlot;
    pendingIconSlot = '';
    try {
      const data = await api.readImage(file, {
        maxSize: 512,
        mime: 'image/png',
        limitBytes: api.maxImageBytes.icon
      });
      theme = api.setIcon(slot, data);
      hint('success', `已设置${labelOf(slot)}`);
    } catch (err) {
      hint('error', err instanceof Error ? err.message : String(err));
    }
  }

  function resetIcon(slot: string) {
    theme = api.resetIcon(slot);
    hint('info', `${labelOf(slot)}已恢复默认`);
  }

  /* ---------------- 简易画板 ---------------- */
  function initCanvas() {
    if (!canvasEl) return;
    ctx = canvasEl.getContext('2d');
    if (!ctx) {
      hint('error', '无法初始化画板，请重新打开个性化设置。');
      return;
    }
    ctx.clearRect(0, 0, canvasEl.width, canvasEl.height);
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    undoStack = [];
    undoCount = 0;
  }

  function pushUndo() {
    if (!ctx || !canvasEl) return;
    undoStack.push(ctx.getImageData(0, 0, canvasEl.width, canvasEl.height));
    if (undoStack.length > 20) undoStack.shift();
    undoCount = undoStack.length;
  }

  function startDraw(e: PointerEvent) {
    const el = canvasEl;
    if (!ctx || !el || e.button !== 0 || !e.isPrimary || drawPointer !== null) return;
    e.preventDefault();
    try {
      el.setPointerCapture(e.pointerId);
    } catch {
      return;
    }
    el.focus({ preventScroll: true });
    drawPointer = e.pointerId;
    pushUndo();
    ctx.strokeStyle = brushColor;
    ctx.globalCompositeOperation = eraser ? 'destination-out' : 'source-over';
    ctx.lineWidth = brushSize;
    moveDraw(e);
  }

  function moveDraw(e: PointerEvent) {
    const el = canvasEl;
    if (!ctx || !el || drawPointer !== e.pointerId) return;
    const rect = el.getBoundingClientRect();
    if (!rect.width || !rect.height) return;
    // 仅绘制本批增量，避免每次移动都重复描画整条路径。
    const points = e.getCoalescedEvents?.();
    ctx.beginPath();
    if (previousPoint) ctx.moveTo(previousPoint.x, previousPoint.y);
    for (const sample of points?.length ? points : [e]) {
      const x = (sample.clientX - rect.left) * el.width / rect.width;
      const y = (sample.clientY - rect.top) * el.height / rect.height;
      const inside = x >= 0 && y >= 0 && x <= el.width && y <= el.height;
      if (previousPoint) ctx.lineTo(x, y);
      else if (inside) {
        ctx.moveTo(x, y);
        ctx.lineTo(x + .01, y);
      }
      // 保留捕获，越界后重新落笔，不能跨过画布连出一条直线。
      previousPoint = inside ? { x, y } : undefined;
    }
    ctx.stroke();
  }

  function endDraw(e: PointerEvent) {
    if (e.pointerId !== drawPointer) return;
    if (e.type === 'pointerup') moveDraw(e);
    stopDrawing();
  }

  function stopDrawing() {
    const id = drawPointer;
    if (id === null) return;
    drawPointer = null;
    previousPoint = undefined;
    if (ctx) ctx.globalCompositeOperation = 'source-over';
    if (canvasEl?.hasPointerCapture(id)) canvasEl.releasePointerCapture(id);
  }

  function drawShortcut(e: KeyboardEvent) {
    if (e.defaultPrevented || e.isComposing || !canvasEl || e.target !== canvasEl) return;
    if (e.repeat && e.key === 'Escape') {
      e.preventDefault();
      return;
    }
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === 'z') {
      e.preventDefault();
      undoDraw();
    } else if (drawPointer !== null && e.key === 'Escape') {
      e.preventDefault();
      undoDraw();
    }
  }

  function undoDraw() {
    if (!ctx || undoStack.length === 0) return;
    stopDrawing();
    const image = undoStack.pop();
    if (image) ctx.putImageData(image, 0, 0);
    undoCount = undoStack.length;
  }

  function clearCanvas() {
    if (!ctx || !canvasEl) return;
    stopDrawing();
    pushUndo();
    ctx.clearRect(0, 0, canvasEl.width, canvasEl.height);
  }

  function applyDrawing(slot: string) {
    if (!canvasEl) return;
    const data = canvasEl.toDataURL('image/png');
    theme = api.setIcon(slot, data);
    hint('success', `画作已应用到${labelOf(slot)}`);
  }

  /* ---------------- 模板 ---------------- */
  function saveTemplate() {
    const name = templateName.trim();
    if (!name) {
      hint('error', '请先填写模板名称');
      return;
    }
    api.saveTemplate(name);
    theme = api.getConfig();
    templates = api.getTemplates();
    templateName = '';
    hint('success', `模板「${name}」已保存`);
  }

  function useTemplate(id: string) {
    theme = api.applyTemplate(id);
    templates = api.getTemplates();
    activeCategory = theme.category;
    mode = theme.mode;
    hint('success', '已应用外观模板');
  }

  function removeTemplate() {
    if (!templateToDelete) return;
    theme = api.deleteTemplate(templateToDelete.id);
    templateToDelete = null;
    templates = api.getTemplates();
    hint('info', '模板已删除');
  }

  /* ---------------- 恢复 / 保存 ---------------- */
  async function saveNow() {
    if (saving) return;
    saving = true;
    try {
      await api.saveNow();
      hint('success', '外观设置已保存');
    } catch {
      hint('error', '外观设置保存失败，请重试。');
    } finally {
      saving = false;
    }
  }

  function restoreOriginal() {
    theme = api.disable();
    activeCategory = theme.category;
    mode = theme.mode;
    hint('info', '已切回默认蓝白界面');
  }

  async function resetAll() {
    confirmReset = false;
    stopDrawing();
    theme = await api.reset();
    templates = api.getTemplates();
    activeCategory = theme.category;
    mode = theme.mode;
    undoStack = [];
    undoCount = 0;
    initCanvas();
    hint('success', '已恢复默认设置');
  }
</script>

<svelte:window onblur={stopDrawing} onkeydowncapture={drawShortcut} />

{#if ready && theme}
  <div class="stack">
    <MyCard title="实时预览" subtitle="所有修改会立即应用，无需先保存">
      <form class="preview-actions" onsubmit={(e) => { e.preventDefault(); hint('info', previewText.trim() || '这是提示样式预览'); }}>
        <span class="tag">标签</span>
        <span class="chip">状态</span>
        <button class="btn btn-secondary btn-sm" type="submit">预览提示</button>
        <button class="btn btn-text btn-sm" type="button" onclick={() => (previewText = '')} disabled={!previewText}>清空输入</button>
        <input class="input preview-input" bind:value={previewText} maxlength="120" aria-label="预览提示内容" placeholder="输入提示内容" />
      </form>
      <p class="tip" role="status">
        当前外观：
        {theme.enabled ? `${activeCategory === 'glass' ? '磨砂玻璃' : '纯色面板'} · ${resolvedMode === 'light' ? '浅色' : '深色'}` : '默认蓝白界面'}
      </p>
      {#if activeCategory === 'glass' && !glassSupported && theme.enabled}
        <p class="warn-text" role="status">
          当前 WebView2 不支持 backdrop-filter，玻璃效果已自动降级为对应的纯色面板。
        </p>
      {/if}
    </MyCard>

    <HomeSettings />
    <MyCard title="外观系列" subtitle="磨砂玻璃与纯色面板是两套相互独立的方案">
      <div class="seg category-seg" use:slideSelection use:arrowFocus={'horizontal'}>
        <button class:active={activeCategory === 'glass'} aria-pressed={activeCategory === 'glass'} onclick={() => selectCategory('glass')}>
          磨砂玻璃系列
        </button>
        <button class:active={activeCategory === 'solid'} aria-pressed={activeCategory === 'solid'} onclick={() => selectCategory('solid')}>
          纯色面板系列
        </button>
      </div>

      <div class="preset-grid" use:arrowFocus={'horizontal'}>
        {#each activePresets as p (p.id)}
          <button
            type="button"
            class="preset-card"
            class:active={theme.preset === p.id} aria-pressed={theme.preset === p.id}
            onclick={() => selectPreset(p.id)}
          >
            <span
              class="swatch"
              style={`background: linear-gradient(135deg, ${p.light.panel} 0%, ${p.light.panel} 49%, ${p.dark.panel} 51%, ${p.dark.panel} 100%)`}
            ></span>
            <span class="preset-name">{p.name}</span>
            <span class="preset-colors mono">{presetSwatch(p)}</span>
          </button>
        {/each}
      </div>

      <div class="field">
        <div class="field-head">
          <span>明暗模式</span>
          <span class="value">{resolvedMode === 'light' ? '当前浅色' : '当前深色'}</span>
        </div>
        <div class="seg" use:slideSelection use:arrowFocus={'horizontal'}>
          <button class:active={mode === 'system'} aria-pressed={mode === 'system'} onclick={() => selectMode('system')}>跟随系统</button>
          <button class:active={mode === 'light'} aria-pressed={mode === 'light'} onclick={() => selectMode('light')}>浅色</button>
          <button class:active={mode === 'dark'} aria-pressed={mode === 'dark'} onclick={() => selectMode('dark')}>深色</button>
        </div>
      </div>
    </MyCard>

    <MyCard
      title={activeCategory === 'glass' ? '玻璃效果调节' : '面板颜色调节'}
      subtitle={activeCategory === 'glass' ? '模糊、透明度、叠加色调与边框' : '底色、透明度与边框，不使用模糊'}
    >
      {#if activeCategory === 'glass'}
        <div class="field">
          <div class="field-head"><span>模糊强度</span><span class="value">{theme.glass.blur} px</span></div>
          <input
            class="range"
            type="range"
            min="0"
            max="40"
            step="1"
            aria-label="模糊强度"
            aria-valuetext={`${theme.glass.blur} px`}
            value={theme.glass.blur}
            oninput={(e) => updateGlass('blur', numberValue(e))}
          />
        </div>

        <div class="field">
          <div class="field-head"><span>面板透明度</span><span class="value">{pct(theme.glass.opacity)}</span></div>
          <input
            class="range"
            type="range"
            min="0.06"
            max="1"
            step="0.01"
            aria-label="面板透明度"
            aria-valuetext={pct(theme.glass.opacity)}
            value={theme.glass.opacity}
            oninput={(e) => updateGlass('opacity', numberValue(e))}
          />
        </div>

        <div class="grid-2">
          <div class="field">
            <div class="field-head"><span>叠加色调</span><span class="value mono">{theme.glass.tint}</span></div>
            <input
              class="color-input"
              type="color"
              aria-label="叠加色调"
              value={theme.glass.tint}
              oninput={(e) => updateGlass('tint', inputValue(e))}
            />
          </div>
          <div class="field">
            <div class="field-head"><span>色调浓度</span><span class="value">{pct(theme.glass.tintOpacity)}</span></div>
            <input
              class="range"
              type="range"
              min="0"
              max="0.9"
              step="0.01"
              aria-label="色调浓度"
              aria-valuetext={pct(theme.glass.tintOpacity)}
              value={theme.glass.tintOpacity}
              oninput={(e) => updateGlass('tintOpacity', numberValue(e))}
            />
          </div>
        </div>

        <div class="field">
          <div class="field-head"><span>边框透明度</span><span class="value">{pct(theme.glass.border)}</span></div>
          <input
            class="range"
            type="range"
            min="0"
            max="1"
            step="0.01"
            aria-label="边框透明度"
            aria-valuetext={pct(theme.glass.border)}
            value={theme.glass.border}
            oninput={(e) => updateGlass('border', numberValue(e))}
          />
        </div>

        <button class="btn btn-text" onclick={() => selectPreset(theme.preset)}>恢复当前预设参数</button>
      {:else}
        <div class="field">
          <div class="field-head">
            <span>自定义底色</span>
            <span class="value mono">{solidBaseValue}</span>
          </div>
          <div class="row">
            <input
              class="color-input"
              type="color"
              aria-label="自定义底色"
              value={solidBaseValue}
              oninput={(e) => setSolidBase(inputValue(e))}
            />
            <button class="btn btn-text" onclick={resetSolidBase}>使用预设底色</button>
          </div>
        </div>

        <div class="field">
          <div class="field-head"><span>面板透明度</span><span class="value">{pct(theme.solid.opacity)}</span></div>
          <input
            class="range"
            type="range"
            min="0.3"
            max="1"
            step="0.01"
            aria-label="面板透明度"
            aria-valuetext={pct(theme.solid.opacity)}
            value={theme.solid.opacity}
            oninput={(e) => updateSolid('opacity', numberValue(e))}
          />
        </div>

        <div class="field">
          <div class="field-head"><span>边框透明度</span><span class="value">{pct(theme.solid.border)}</span></div>
          <input
            class="range"
            type="range"
            min="0"
            max="1"
            step="0.01"
            aria-label="边框透明度"
            aria-valuetext={pct(theme.solid.border)}
            value={theme.solid.border}
            oninput={(e) => updateSolid('border', numberValue(e))}
          />
        </div>
      {/if}
    </MyCard>

    <MyCard title="文字样式" subtitle="颜色、字体、字号和字重会立即应用">
      <div class="row wrap">
        <button class="btn btn-secondary btn-sm" onclick={autoContrast}>自动匹配背景</button>
        <button class="btn btn-text" onclick={() => setTextTone('dark')}>深色文字</button>
        <button class="btn btn-text" onclick={() => setTextTone('light')}>浅色文字</button>
        <button class="btn btn-text" onclick={resetTextColors}>跟随预设</button>
      </div>

      <div class="grid-2">
        <div class="field">
          <div class="field-head"><span>文字颜色</span><span class="value mono">{textColorValue}</span></div>
          <div class="row">
            <input
              class="color-input"
              type="color"
              aria-label="文字颜色"
              value={textColorValue}
              oninput={(e) => updateTypography('textColor', inputValue(e))}
            />
            <button class="btn btn-text" onclick={() => updateTypography('textColor', '')}>跟随预设</button>
          </div>
        </div>
        <div class="field">
          <div class="field-head"><span>次要文字颜色</span><span class="value mono">{dimColorValue}</span></div>
          <div class="row">
            <input
              class="color-input"
              type="color"
              aria-label="次要文字颜色"
              value={dimColorValue}
              oninput={(e) => updateTypography('dimColor', inputValue(e))}
            />
            <button class="btn btn-text" onclick={() => updateTypography('dimColor', '')}>跟随预设</button>
          </div>
        </div>
      </div>

      <div class="grid-2">
        <div class="field">
          <div class="field-head"><span>字体</span></div>
          <select
            class="select"
            aria-label="字体"
            value={theme.typography.fontFamily}
            onchange={(e) => updateTypography('fontFamily', inputValue(e))}
          >
            {#each FONT_OPTIONS as f (f.value)}
              <option value={f.value}>{f.label}</option>
            {/each}
          </select>
        </div>
        <div class="field">
          <div class="field-head"><span>字重</span></div>
          <select
            class="select"
            aria-label="字重"
            value={theme.typography.fontWeight}
            onchange={(e) => updateTypography('fontWeight', numberValue(e))}
          >
            {#each WEIGHT_OPTIONS as w (w.value)}
              <option value={w.value}>{w.label}</option>
            {/each}
          </select>
        </div>
      </div>

      <div class="field">
        <div class="field-head"><span>基础字号</span><span class="value">{theme.typography.fontSize} px</span></div>
        <input
          class="range"
          type="range"
          min="12"
          max="22"
          step="1"
          aria-label="基础字号"
          aria-valuetext={`${theme.typography.fontSize} px`}
          value={theme.typography.fontSize}
          oninput={(e) => updateTypography('fontSize', numberValue(e))}
        />
      </div>
      <p class="tip">
        自动匹配会根据背景颜色或已导入图片的平均亮度选择深色/浅色文字；
        字号会同步影响正文、导航、设置选项卡和按钮。
      </p>
    </MyCard>

    <MyCard title="全局背景" subtitle="仅在你主动选择图片时读取本地文件">
      <input
        bind:this={bgInput}
        class="hidden-input"
        type="file"
        accept="image/*"
        onchange={importBackground}
      />
      <div class="row">
        <button class="btn btn-secondary" onclick={() => bgInput?.click()}>选择背景图片</button>
        {#if theme.background.image}
          <button class="btn btn-secondary" onclick={removeBackground}>移除背景</button>
        {/if}
      </div>

      <div class="field">
        <div class="field-head"><span>背景颜色</span><span class="value mono">{bgColorValue}</span></div>
        <div class="row">
          <input
            class="color-input"
            type="color"
            aria-label="背景颜色"
            value={bgColorValue}
            oninput={(e) => setBackgroundColor(inputValue(e))}
          />
          <button class="btn btn-text" onclick={resetBackgroundColor}>使用预设背景色</button>
        </div>
      </div>

      {#if theme.background.image}
        <div class="bg-preview" style={`background-image: url("${theme.background.image}")`}></div>
      {:else}
        <div class="bg-empty">还没有设置背景图片，当前使用纯色背景</div>
      {/if}

      <div class="field">
        <div class="field-head"><span>填充模式</span></div>
        <div class="seg fill-seg" use:slideSelection use:arrowFocus={'horizontal'}>
          {#each FILL_MODES as f (f.key)}
            <button class:active={theme.background.fill === f.key} aria-pressed={theme.background.fill === f.key} onclick={() => selectFill(f.key)}>
              {f.label}
            </button>
          {/each}
        </div>
      </div>
      <p class="tip">
        不选择图片时使用上面的纯色背景；选择图片后，颜色会作为图片加载前的底色。
        建议使用 1920×1080 以上的图片，过大的图片会自动压缩后保存。
      </p>
    </MyCard>

    <MyCard title="导航与小 UI" subtitle="导航栏、设置选项卡、首页卡片和强调色">
      <div class="grid-2">
        <div class="field">
          <div class="field-head"><span>导航文字颜色</span><span class="value mono">{navTextValue}</span></div>
          <div class="row">
            <input
              class="color-input"
              type="color"
              aria-label="导航文字颜色"
              value={navTextValue}
              oninput={(e) => updateNavigation('textColor', inputValue(e))}
            />
            <button class="btn btn-text" onclick={() => updateNavigation('textColor', '')}>跟随文字</button>
          </div>
        </div>
        <div class="field">
          <div class="field-head"><span>导航说明颜色</span><span class="value mono">{navDimValue}</span></div>
          <div class="row">
            <input
              class="color-input"
              type="color"
              aria-label="导航说明颜色"
              value={navDimValue}
              oninput={(e) => updateNavigation('dimColor', inputValue(e))}
            />
            <button class="btn btn-text" onclick={() => updateNavigation('dimColor', '')}>跟随文字</button>
          </div>
        </div>
        <div class="field">
          <div class="field-head"><span>选中文字颜色</span><span class="value mono">{navActiveValue}</span></div>
          <div class="row">
            <input
              class="color-input"
              type="color"
              aria-label="选中文字颜色"
              value={navActiveValue}
              oninput={(e) => updateNavigation('activeColor', inputValue(e))}
            />
            <button class="btn btn-text" onclick={() => updateNavigation('activeColor', '')}>跟随主色</button>
          </div>
        </div>
        <div class="field">
          <div class="field-head"><span>主题主色</span><span class="value mono">{accentValue}</span></div>
          <div class="row">
            <input
              class="color-input"
              type="color"
              aria-label="主题主色"
              value={accentValue}
              oninput={(e) => updateNavigation('accentColor', inputValue(e))}
            />
            <button class="btn btn-text" onclick={() => updateNavigation('accentColor', '')}>跟随预设</button>
          </div>
        </div>
      </div>

      <div class="field">
        <div class="field-head"><span>导航项背景浓度</span><span class="value">{pct(theme.navigation.itemBg)}</span></div>
        <input
          class="range"
          type="range"
          min="0"
          max="0.6"
          step="0.02"
          aria-label="导航项背景浓度"
          aria-valuetext={pct(theme.navigation.itemBg)}
          value={theme.navigation.itemBg}
          oninput={(e) => updateNavigation('itemBg', numberValue(e))}
        />
      </div>
      <p class="tip">
        主色会同时影响按钮、进度条、选中状态等强调元素。
        导航项背景浓度可以让设置选项卡在复杂背景下更清晰。
      </p>
    </MyCard>

    <MyCard title="自定义图标" subtitle="可单独设置，也可随时恢复默认">
      <input
        bind:this={iconInput}
        class="hidden-input"
        type="file"
        accept="image/*"
        onchange={onIconFile}
      />
      <div class="icon-grid">
        {#each ICON_SLOTS as s (s.key)}
          <div class="icon-slot">
            <div class="slot-preview">
              {#if theme.icons[s.key]}
                <img src={theme.icons[s.key]} alt="" />
              {:else}
                <span class="slot-empty">默认</span>
              {/if}
            </div>
            <div class="slot-info">
              <span class="slot-label">{s.label}</span>
              <span class="slot-group">{s.group}</span>
            </div>
            <div class="slot-actions">
              <button class="btn btn-secondary btn-sm" aria-label={`选择${s.label}`} onclick={() => pickIcon(s.key)}>选择</button>
              {#if theme.icons[s.key]}
                <button class="btn btn-text" aria-label={`将${s.label}恢复默认`} onclick={() => resetIcon(s.key)}>恢复默认</button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    </MyCard>

    <MyCard title="简易画板" subtitle="绘制头像或装饰图标，画作会作为图片保存">
      <div class="draw-layout">
        <div class="canvas-wrap">
          <canvas
            bind:this={canvasEl}
            aria-label="本地画板，按 Ctrl+Z 撤销上一笔"
            tabindex="-1"
            width="256"
            height="256"
            onpointerdown={startDraw}
            onpointermove={moveDraw}
            onpointerup={endDraw}
            onpointercancel={endDraw}
            onlostpointercapture={endDraw}
          ></canvas>
        </div>

        <div class="draw-controls">
          <div class="field">
            <div class="field-head"><span>画笔颜色</span><span class="value mono">{brushColor}</span></div>
            <input class="color-input" type="color" aria-label="画笔颜色" bind:value={brushColor} />
          </div>

          <div class="field">
            <div class="field-head"><span>笔刷大小</span><span class="value">{brushSize} px</span></div>
            <input class="range" type="range" aria-label="笔刷大小" aria-valuetext={`${brushSize} px`} min="1" max="40" step="1" bind:value={brushSize} />
          </div>

          <label class="check-row">
            <input type="checkbox" bind:checked={eraser} />
            橡皮擦
          </label>

          <div class="row">
            <button class="btn btn-secondary btn-sm" onclick={undoDraw} disabled={undoCount === 0}>撤销</button>
            <button class="btn btn-secondary btn-sm" onclick={clearCanvas}>清空</button>
          </div>

          <div class="row wrap">
            <button class="btn btn-secondary btn-sm" onclick={() => applyDrawing('avatar')}>用作头像</button>
            <button class="btn btn-secondary btn-sm" onclick={() => applyDrawing('primary')}>用作主按钮图标</button>
          </div>

          <div class="row">
            <select class="select grow" aria-label="画作应用位置" bind:value={drawSelect}>
              {#each ICON_SLOTS.filter((s) => s.key !== 'avatar' && s.key !== 'primary') as s (s.key)}
                <option value={s.key}>{s.group} · {s.label}</option>
              {/each}
            </select>
            <button class="btn btn-secondary btn-sm" onclick={() => applyDrawing(drawSelect)}>应用</button>
          </div>

          <p class="tip">画板仅在本地运行。绘制时按 Esc 取消本笔，按 Ctrl+Z 撤销。</p>
        </div>
      </div>
    </MyCard>

    <MyCard title="外观模板" subtitle="保存整套配色、背景和图标，方便随时切换">
      <form class="row" onsubmit={(e) => { e.preventDefault(); saveTemplate(); }}>
        <input class="input grow" aria-label="模板名称" bind:value={templateName} placeholder="模板名称，例如：我的冰蓝主题" />
        <button class="btn btn-secondary" type="submit">保存为模板</button>
      </form>

      {#if templates.length === 0}
        <p class="tip">还没有保存的模板。最多可以保存 12 个。</p>
      {:else}
        <div class="template-list">
          {#each templates as t (t.id)}
            <div class="template-row">
              <div class="template-info">
                <span class="template-name">{t.name}</span>
                <span class="template-time">{t.createdAt}</span>
              </div>
              <button class="btn btn-secondary btn-sm" aria-label={`应用模板 ${t.name}`} onclick={() => useTemplate(t.id)}>应用</button>
              <button class="btn btn-text" aria-label={`删除模板 ${t.name}`} onclick={() => (templateToDelete = t)}>删除</button>
            </div>
          {/each}
        </div>
      {/if}
    </MyCard>

    <div class="actions">
      <button class="btn btn-primary" onclick={saveNow} disabled={saving}>{saving ? '保存中…' : '保存外观设置'}</button>
      <button class="btn btn-secondary" onclick={restoreOriginal}>恢复原版 UI</button>
      <button class="btn btn-text" onclick={() => (confirmReset = true)}>重置外观</button>
    </div>
  </div>
  <Modal open={confirmReset} title="恢复默认外观？" onClose={() => (confirmReset = false)}>
    自定义背景、图标、模板和画板内容都会被清除，此操作无法撤销。
    {#snippet footer()}
      <button class="btn btn-secondary" onclick={() => (confirmReset = false)}>取消</button>
      <button class="btn btn-danger" onclick={resetAll}>恢复默认</button>
    {/snippet}
  </Modal>
  <Modal open={templateToDelete !== null} title="删除外观模板？" onClose={() => (templateToDelete = null)}>
    将永久删除模板「{templateToDelete?.name}」。当前外观保持不变。
    {#snippet footer()}
      <button class="btn btn-secondary" onclick={() => (templateToDelete = null)}>取消</button>
      <button class="btn btn-danger" onclick={removeTemplate}>删除模板</button>
    {/snippet}
  </Modal>
{:else if loadError}
  <div class="loading" role="alert">{loadError}</div>
{:else}
  <div class="loading" role="status">正在读取外观配置…</div>
{/if}

<style>
  .stack { display: flex; flex-direction: column; gap: 14px; }
  .loading { padding: 30px 0; text-align: center; color: var(--text-dim); font-size: 13px; }

  .preview-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .preview-input { width: 160px; height: 32px; }
  .tip { color: var(--text-dim); font-size: var(--fs-caption); margin: 9px 0 0; line-height: 1.6; }
  .warn-text {
    margin: 9px 0 0;
    font-size: var(--fs-caption);
    line-height: 1.6;
    color: var(--warn);
  }

  .field { display: flex; flex-direction: column; gap: 8px; margin-top: 14px; }
  .field:first-child { margin-top: 0; }
  .field-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: var(--fs-label);
    color: var(--text-dim);
  }
  .value { color: var(--primary); font-weight: 600; }
  .range { width: 100%; margin-inline: 0; accent-color: var(--primary); }
  .grid-2 { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }

  .seg {
    display: inline-flex;
    padding: 3px;
    gap: 3px;
    border-radius: 8px;
    background: var(--bg-deep);
    border: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .seg button {
    padding: 6px 14px;
    border-radius: 6px;
    font-size: var(--fs-label);
    color: var(--text-dim);
  }
  .seg button:hover { color: var(--text); }
  .seg button.active {
    background: var(--action);
    color: var(--on-action);
    --focus: currentColor;
  }
  .category-seg { margin-bottom: 12px; }
  .fill-seg { width: 100%; justify-content: space-between; }
  .fill-seg button { flex: 1; }

  .preset-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(130px, 1fr));
    gap: 9px;
  }
  .preset-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 9px;
    border-radius: 9px;
    text-align: left;
    background: var(--bg-deep);
    border: 1px solid var(--border);
  }
  .preset-card:hover { border-color: var(--primary-dim); }
  .preset-card.active { border-color: var(--primary); box-shadow: 0 0 0 1px var(--primary); }
  .swatch {
    height: 42px;
    border-radius: 6px;
    border: 1px solid var(--edge-light);
  }
  .preset-name { font-size: var(--fs-label); font-weight: 600; color: var(--text); }
  .preset-colors { font-size: 10px; color: var(--text-dim); }
  .mono { font-family: Consolas, monospace; }

  .color-input {
    width: 100%;
    height: 34px;
    padding: 3px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-deep);
    cursor: pointer;
  }
  .row { display: flex; align-items: center; gap: 8px; }
  .row.wrap { flex-wrap: wrap; }
  .grow { flex: 1; min-width: 0; }
  .check-row { display: flex; align-items: center; gap: 8px; font-size: var(--fs-label); color: var(--text-dim); }
  .check-row input { accent-color: var(--primary); }

  .hidden-input { display: none; }
  .bg-preview {
    margin-top: 10px;
    height: 130px;
    border-radius: 9px;
    border: 1px solid var(--border);
    background-size: cover;
    background-position: center;
    background-repeat: no-repeat;
  }
  .bg-empty {
    margin-top: 10px;
    padding: 26px 0;
    text-align: center;
    border-radius: 9px;
    border: 1px dashed var(--border);
    color: var(--text-dim);
    font-size: var(--fs-caption);
  }

  .icon-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 9px;
  }
  .icon-slot {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 9px;
    border-radius: 9px;
    background: var(--bg-deep);
    border: 1px solid var(--border);
  }
  .slot-preview {
    width: 40px;
    height: 40px;
    flex: 0 0 40px;
    border-radius: 8px;
    overflow: hidden;
    background: var(--card);
    border: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .slot-preview img { width: 100%; height: 100%; object-fit: contain; }
  .slot-empty { font-size: 10px; color: var(--text-dim); }
  .slot-info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .slot-label { font-size: var(--fs-caption); color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .slot-group { font-size: var(--fs-caption); color: var(--text-dim); }
  .slot-actions { display: flex; flex-direction: column; gap: 3px; align-items: flex-end; }

  .draw-layout { display: flex; gap: 16px; align-items: flex-start; flex-wrap: wrap; }
  .canvas-wrap {
    width: 256px;
    height: 256px;
    flex: 0 0 256px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background-color: var(--paper);
    --square: color-mix(in srgb, var(--ink) 8%, transparent);
    background-image:
      linear-gradient(45deg, var(--square) 25%, transparent 25%),
      linear-gradient(-45deg, var(--square) 25%, transparent 25%),
      linear-gradient(45deg, transparent 75%, var(--square) 75%),
      linear-gradient(-45deg, transparent 75%, var(--square) 75%);
    background-size: 16px 16px;
    background-position: 0 0, 0 8px, 8px -8px, -8px 0;
    overflow: hidden;
  }
  .canvas-wrap canvas {
    display: block;
    width: 100%;
    height: 100%;
    cursor: crosshair;
    touch-action: none;
  }
  .draw-controls { flex: 1; min-width: 240px; display: flex; flex-direction: column; gap: 10px; }
  .draw-controls .field { margin-top: 0; }

  .template-list { display: flex; flex-direction: column; gap: 7px; margin-top: 12px; }
  .template-row {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 9px 11px;
    border-radius: 8px;
    background: var(--bg-deep);
    border: 1px solid var(--border);
  }
  .template-info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .template-name { overflow-wrap: anywhere; font-size: var(--fs-label); color: var(--text); font-weight: 600; }
  .template-time { font-size: var(--fs-caption); color: var(--text-dim); }

  .actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
</style>
