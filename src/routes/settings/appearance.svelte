<script lang="ts">
  import { glassButton, preparingGlass } from '$lib/stores/glass';
  import { selection as slideSelection } from '$lib/selection';
  import { slideSwitch } from '$lib/fluid-controls';
  import { onDestroy, onMount } from 'svelte';
  import { arrowFocus } from '$lib/motion';
  import MyCard from '$lib/components/MyCard.svelte';
  import SmallAction from '$lib/components/SmallAction.svelte';
  import HomeLayoutEditor from './HomeLayoutEditor.svelte';
  import HomeSettings from './HomeSettings.svelte';
  import Confirm from '$lib/components/Confirm.svelte';
  import { hint } from '$lib/stores/app';

  type UiCategory = 'glass' | 'solid';
  type UiMode = 'system' | 'light' | 'dark';
  type Density = 'compact' | 'standard' | 'comfortable';
  const densities = [
    { value: 'compact', label: '紧凑', row: 44, gap: 12 },
    { value: 'standard', label: '标准', row: 52, gap: 16 },
    { value: 'comfortable', label: '宽松', row: 60, gap: 20 }
  ] as const;
  type FillMode = 'cover' | 'contain' | 'stretch' | 'tile';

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

  let api = $state.raw<any>(null);
  // 整体替换配置对象，使用 raw 避免对大量图片字符串做深层代理
  let theme = $state.raw<any>(null);
  let ready = $state(false);
  let glassSupported = $state(true);
  let browsingCategory = $state<UiCategory>('solid');
  let activeCategory = $state<UiCategory>('glass');
  let mode = $state<UiMode>('system');
  let presets = $state<{ glass: any[]; solid: any[] }>({ glass: [], solid: [] });
  let templates = $state<any[]>([]);
  let previousTheme = $state.raw<any>(null);
  let prefersSolid = $state(false);
  let resolvedMode = $state<'light' | 'dark'>('light');
  let unsubscribe: (() => void) | undefined;
  let disposed = false;
  let templateName = $state('');
  let loadError = $state('');
  let saving = $state(false);
  let unsaved = $state(false);
  function showSaveFailure(event:Event) {event.preventDefault();unsaved=true;}
  function savedTheme(){unsaved=false;}
  let confirmReset = $state(false);
  let templateToDelete = $state<{ id: string; name: string } | null>(null);

  let bgInput = $state<HTMLInputElement | null>(null);
  const activePresets = $derived(activeCategory === 'glass' ? presets.glass : presets.solid);
  const browsingPresets = $derived(presets[browsingCategory]);
  const currentName = $derived(theme?.enabled ? currentPreset()?.name || '自定义' : '默认配色');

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

  const bgColorValue = $derived.by(() => {
    if (!theme) return '#1e1e2e';
    if (theme.background.customColor && theme.background.color) return theme.background.color;
    const p = currentPreset();
    if (!p) return '#1e1e2e';
    return resolvedMode === 'light' ? p.light.base : p.dark.base;
  });

  const textColorValue = $derived(theme?.typography?.textColor || autoTextColor);
  const dimColorValue = $derived(theme?.typography?.dimColor || autoDimColor);
  onMount(()=>{
    window.addEventListener('theme-save-error',showSaveFailure);
    window.addEventListener('theme-saved',savedTheme);
    return ()=>{
      window.removeEventListener('theme-save-error',showSaveFailure);
      window.removeEventListener('theme-saved',savedTheme);
    };
  });
  onMount(async () => {
    api = (window as any).XiaomingTheme;
    if (!api) {
      loadError = '外观模块未加载，请重启启动器。';
      return;
    }
    try {
      await api.ready;
      if (disposed) return;
      syncFromApi();
      const solid = matchMedia('(prefers-reduced-transparency: reduce), (prefers-contrast: more), (forced-colors: active)');
      const syncDisplay = () => { prefersSolid = solid.matches; };
      syncDisplay();
      solid.addEventListener('change', syncDisplay);
      const stopTheme = api.subscribe((next: any) => {
        resolvedMode = api.getResolvedMode();
        theme = next;
        activeCategory = next.category;
        mode = next.mode;
      });
      unsubscribe = () => {
        stopTheme();
        solid.removeEventListener('change', syncDisplay);
      };
    } catch {
      loadError = '读取外观配置失败，请重新打开个性化设置。';
      return;
    }
    if (theme.enabled) browsingCategory = activeCategory;
    ready = true;
  });

  onDestroy(() => {
    disposed = true;
    unsubscribe?.();
  });

  function syncFromApi() {
    theme = api.getConfig();
    activeCategory = theme.category;
    mode = theme.mode;
    resolvedMode = api.getResolvedMode();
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

  function inputValue(e: Event): string {
    return (e.currentTarget as HTMLInputElement).value;
  }

  function numberValue(e: Event): number {
    return Number((e.currentTarget as HTMLInputElement).value);
  }

  function pct(value: number): string {
    return `${Math.round(value * 100)}%`;
  }

  function rememberTheme() {
    previousTheme = { ...api.getConfig(), templates: [] };
  }

  function undoTheme() {
    if (!previousTheme) return;
    const { enabled, category, preset, glass, solid, navigation, typography } = previousTheme;
    commit({ ...cloneTheme(), enabled, category, preset, glass, solid, navigation,
      typography: { ...theme.typography, textColor: typography.textColor, dimColor: typography.dimColor }
    });
    previousTheme = null;
    hint('info', '已恢复切换前的外观');
  }

  function setDensity(density: Density) {
    if (theme.density !== density) theme = api.setPreferences({ density });
  }

  function selectPreset(id: string, category: UiCategory = activeCategory) {
    rememberTheme();
    theme = api.applyPreset(category, id);
    activeCategory = theme.category;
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
        theme.category === 'glass' &&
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

  function saveTemplate() {
    const name = templateName.trim();
    if (!name) {
      hint('error', '请先填写模板名称');
      return;
    }
    if (!api.saveTemplate(name)) {
      hint('error', '个人模板已满，请先删除一个再保存。');
      return;
    }
    theme = api.getConfig();
    templates = api.getTemplates();
    templateName = '';
    hint('success', `模板「${name}」已保存`);
  }

  function useTemplate(id: string) {
    rememberTheme();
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
    rememberTheme();
    theme = api.disable();
    activeCategory = theme.category;
    mode = theme.mode;
    hint('info', '已恢复默认配色，个人设置仍保留');
  }

  async function resetAll() {
    confirmReset = false;
    theme = await api.reset();
    previousTheme = null;
    templates = api.getTemplates();
    activeCategory = theme.category;
    mode = theme.mode;
    hint('success', '已恢复默认设置');
  }
</script>


{#snippet paletteButton(p: any, category: UiCategory)}
  {@const palette = p[resolvedMode]}
  {@const selected = theme.enabled && activeCategory === category && theme.preset === p.id}
  <button
    type="button"
    class="preset-card"
    class:active={selected}
    aria-pressed={selected}
    onclick={() => { if (!selected) selectPreset(p.id, category); }}
  >
    <span
      aria-hidden="true" class="swatch" class:glass-sample={category === 'glass'}
      style:--sample-base={palette.base}
      style:--sample-panel={palette.panel}
      style:--sample-text={palette.text}
      style:--sample-accent={palette.primary}
    >
      <span class="sample-menu"></span>
      <span class="sample-list"></span>
    </span>
    <span class="preset-name">
      {p.name}
      {#if selected}<span class="check" aria-hidden="true">✓</span>{/if}
    </span>
  </button>
{/snippet}

{#if ready && theme}
  <div class="stack">
    <MyCard title="主题配色">
      {#snippet actions()}
        <SmallAction label="撤销切换" disabled={!previousTheme} onclick={undoTheme} />
        <SmallAction label="恢复默认配色" disabled={!theme.enabled} onclick={restoreOriginal} />
      {/snippet}
      <div class="seg category-seg" role="group" aria-label="配色系列" use:slideSelection use:arrowFocus={'horizontal'}>
        <button class:active={browsingCategory === 'solid'} aria-pressed={browsingCategory === 'solid'}
          onclick={() => browsingCategory = 'solid'}>纯色</button>
        <button class:active={browsingCategory === 'glass'} aria-pressed={browsingCategory === 'glass'}
          onclick={() => browsingCategory = 'glass'}>磨砂玻璃</button>
      </div>
      <div class="preset-grid" role="group" aria-label={browsingCategory === 'glass' ? '磨砂玻璃配色' : '纯色配色'}
        use:arrowFocus={'horizontal'}>
        {#each browsingPresets as p (p.id)}
          {@render paletteButton(p, browsingCategory)}
        {/each}
      </div>
      {#if browsingCategory === 'glass'}
        {#if prefersSolid}
          <p class="tip" role="status">系统已要求减少透明度或增强对比度，面板暂时使用实色。</p>
        {:else if !glassSupported}
          <p class="tip" role="status">当前设备不支持背景模糊，面板使用实色。</p>
        {:else if theme.enabled && activeCategory === 'glass'}
          {@const transparency = Math.round((1 - theme.glass.opacity) * 100)}
          <label class="transparency">
            <span>面板透明度</span>
            <input class="range" type="range" min="0" max="94" step="1"
              aria-label="面板透明度" aria-valuetext={transparency + '%'} value={transparency}
              oninput={(e) => updateGlass('opacity', (100 - numberValue(e)) / 100)} />
            <span class="value">{transparency}%</span>
          </label>
        {:else}
          <p class="tip">选择一款磨砂配色，即可调整侧栏和卡片的透明度。</p>
        {/if}
      {/if}
      <p class="tip" role="status">
        当前为{currentName} · {resolvedMode === 'light' ? '浅色' : '深色'}。切换配色会保留背景图、图标和字体。
      </p>
    </MyCard>

    <MyCard>
      <div class="choice-grid">
        <div class="choice">
          <span id="appearance-mode">明暗模式</span>
          <div class="seg" role="group" aria-labelledby="appearance-mode" use:slideSelection use:arrowFocus={'horizontal'}>
            <button class:active={mode === 'system'} aria-pressed={mode === 'system'} onclick={() => selectMode('system')}>跟随系统</button>
            <button class:active={mode === 'light'} aria-pressed={mode === 'light'} onclick={() => selectMode('light')}>浅色</button>
            <button class:active={mode === 'dark'} aria-pressed={mode === 'dark'} onclick={() => selectMode('dark')}>深色</button>
          </div>
        </div>
        <div class="choice">
          <span id="appearance-density">界面密度</span>
          <div class="seg" role="group" aria-labelledby="appearance-density" use:slideSelection use:arrowFocus={'horizontal'}>
            {#each densities as d (d.value)}
              <button class:active={theme.density === d.value} aria-pressed={theme.density === d.value}
                title={`列表行高 ${d.row} px，面板内边距 ${d.gap} px`}
                onclick={() => setDensity(d.value)}>{d.label}</button>
            {/each}
          </div>
        </div>
      </div>
      <label class="glass-choice">
        <span>
          <span id="liquid-label">液态玻璃</span>
          <span class="tip" id="liquid-help" role="status">
            {#if theme.liquidGlass && prefersSolid}
              已保留开启偏好。为配合系统的透明度和对比度设置，暂时显示实色控件。
            {:else if theme.liquidGlass && theme.enabled && theme.typography.fontSize > 16}
              已保留开启偏好。为保证大字清晰，字号大于 16 px 时暂停玻璃效果。
            {:else if $preparingGlass}
              正在准备玻璃效果，可继续使用启动器。
            {:else}
              为导航、主按钮和工具按钮添加玻璃效果。关闭可减少显卡占用。
            {/if}
          </span>
        </span>
        <input type="checkbox" role="switch" use:slideSwitch checked={theme.liquidGlass}
          aria-labelledby="liquid-label" aria-describedby="liquid-help"
          onchange={e => theme = api.setPreferences({ liquidGlass: e.currentTarget.checked })} />
      </label>
    </MyCard>

    <MyCard title="我的模板" subtitle={`${templates.length} / ${api.maxTemplates} · 保存配色、背景、图标和字体`} collapsible collapsed>
      <form class="row" onsubmit={(e) => { e.preventDefault(); saveTemplate(); }}>
        <input class="input grow" aria-label="模板名称" bind:value={templateName} placeholder="模板名称" />
        <button use:glassButton class="btn btn-secondary" type="submit" disabled={templates.length >= api.maxTemplates}>保存为模板</button>
      </form>

      {#if templates.length === 0}
        <p class="tip">输入名称即可保存当前外观。</p>
      {:else}
        {#if templates.length >= api.maxTemplates}<p class="tip">个人模板已满。删除一个后即可继续保存。</p>{/if}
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

    <HomeLayoutEditor />
    <HomeSettings />

    <MyCard collapsible collapsed
      title={activeCategory === 'glass' ? '磨砂与边框' : '面板颜色'}
      subtitle={activeCategory === 'glass' ? '调整背景模糊、色调和面板边框' : '调整底色、不透明度和边框'}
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
          <div class="field-head"><span>面板透明度</span><span class="value">{pct(1 - theme.solid.opacity)}</span></div>
          <input
            class="range"
            type="range"
            min="0"
            max="0.7"
            step="0.01"
            aria-label="面板透明度"
            aria-valuetext={pct(1 - theme.solid.opacity)}
            value={1 - theme.solid.opacity}
            oninput={(e) => updateSolid('opacity', 1 - numberValue(e))}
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

    <MyCard title="文字样式" subtitle={`${theme.typography.fontSize} px · 字体、字重和颜色`} collapsible collapsed>
      <div class="row wrap">
        <SmallAction label="自动匹配背景" onclick={autoContrast} />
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
        自动匹配会根据背景颜色或已导入图片的平均亮度选择深色或浅色文字。
        字号会同步影响正文、导航、设置选项卡和按钮。
      </p>
    </MyCard>

    <MyCard title="全局背景" subtitle="背景色、图片和填充方式" collapsible collapsed>
      <input
        bind:this={bgInput}
        class="hidden-input"
        type="file"
        accept="image/*"
        onchange={importBackground}
      />
      <div class="row">
        <button use:glassButton class="btn btn-secondary" onclick={() => bgInput?.click()}>选择背景图片</button>
        {#if theme.background.image}
          <button use:glassButton class="btn btn-secondary" onclick={removeBackground}>移除背景</button>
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
        <div class="bg-empty">{theme.enabled && activeCategory === 'glass' && !prefersSolid && glassSupported
          ? '当前使用磨砂配色自带的渐变背景' : '当前使用纯色背景'}</div>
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
        图片加载完成前使用背景色。
        建议使用 1920×1080 以上的图片，过大的图片会自动压缩后保存。
      </p>
    </MyCard>

    {#if unsaved}<p class="save-warning" role="alert">外观未保存，请检查启动器数据目录的写入权限后重试。</p>{/if}
    <div class="actions">
      <button use:glassButton={'tinted'} class="btn btn-primary" onclick={saveNow} disabled={saving}>{saving ? '保存中…' : '保存外观设置'}</button>
      <button class="btn btn-text" onclick={() => (confirmReset = true)}>重置外观</button>
    </div>
  </div>
  <Confirm open={confirmReset} title="恢复默认外观？"
    description="自定义背景、图标和个人模板将被清除。界面密度恢复标准，液态玻璃关闭。此操作无法撤销。"
    confirmLabel="恢复默认" onCancel={() => confirmReset = false} onConfirm={resetAll} />
  <Confirm open={templateToDelete !== null} title="删除外观模板？"
    description={`将永久删除模板「${templateToDelete?.name || ''}」。当前外观保持不变。`}
    confirmLabel="删除模板" onCancel={() => templateToDelete = null} onConfirm={removeTemplate} />
{:else if loadError}
  <div class="loading" role="alert">{loadError}</div>
{:else}
  <div class="loading" role="status">正在读取外观配置…</div>
{/if}

<style>
  .stack { display: flex; flex-direction: column; gap: var(--section-gap); container-type: inline-size; }
  .loading { padding: 30px 0; text-align: center; color: var(--text-dim); font-size: var(--fs-label); }

  .tip { color: var(--text-dim); font-size: var(--fs-caption); margin: 9px 0 0; line-height: 1.6; }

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
  .transparency {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) 4ch;
    gap: var(--space-md);
    align-items: center;
    margin-top: var(--space-md);
    font-size: var(--fs-label);
  }
  .transparency .value { text-align: right; color: var(--text); font-variant-numeric: tabular-nums; }
  .transparency .range { min-width: 0; height: 24px; margin-block: 0; accent-color: var(--action); }
  :global(html[data-ui-category='glass']) .tip { color: var(--muted); }
  .grid-2 { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 19em), 1fr)); gap: var(--space-lg); }
  .grid-2 .field { margin-top: 0; min-width: 0; }
  .grid-2 + .grid-2, .row + .grid-2, .field + .grid-2 { margin-top: var(--space-lg); }
  .choice-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 17em), 1fr)); gap: var(--space-lg); }
  .choice { display: grid; gap: var(--space-sm); min-width: 0; }
  .choice > span, #liquid-label { font-size: var(--fs-body); font-weight: 600; }
  .choice .seg button { flex: 1 0 auto; }
  .glass-choice {
    display: flex;
    gap: var(--space-lg);
    align-items: center;
    justify-content: space-between;
    padding-top: var(--space-md);
    margin-top: var(--space-md);
    border-top: 1px solid var(--border);
    cursor: pointer;
  }
  .glass-choice .tip { display: block; margin: var(--space-xs) 0 0; }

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
  .seg button.active { font-weight: 650; color: var(--selected); }
  .category-seg { margin-bottom: 12px; }
  .fill-seg { width: 100%; justify-content: space-between; }
  .fill-seg button { flex: 1; }

  .preset-grid {
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: var(--space-sm);
  }
  @container (max-width: 45em) {
    .preset-grid { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  }
  @container (max-width: 25em) {
    .preset-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
  .preset-card {
    display: grid;
    align-content: start;
    gap: var(--space-sm);
    padding: 5px;
    border-radius: var(--radius-sm);
    text-align: left;
    color: var(--text);
    background: var(--panel-fill);
    border: 1px solid var(--border);
  }
  .preset-card:hover { background: var(--pcl-hover); border-color: var(--selected); }
  .preset-card.active { border-color: var(--selected); box-shadow: 0 0 0 1px var(--selected); }
  .swatch {
    display: grid;
    grid-template-columns: 24% 1fr;
    gap: 5px;
    height: 46px;
    padding: 7px;
    border-radius: calc(var(--radius-sm) - 4px);
    background: var(--sample-base);
  }
  .swatch.glass-sample {
    background: linear-gradient(125deg, var(--sample-base) 12%, var(--sample-accent) 52%, var(--sample-base) 88%);
  }
  .glass-sample :is(.sample-menu, .sample-list) {
    background: color-mix(in srgb, var(--sample-panel) 60%, transparent);
    box-shadow: inset 0 1px 0 color-mix(in srgb, var(--sample-text) 22%, transparent);
  }
  .sample-menu, .sample-list {
    display: grid;
    gap: 4px;
    align-content: center;
    padding-inline: 12%;
    border-radius: 4px;
    background: var(--sample-panel);
  }
  .sample-menu::before, .sample-menu::after, .sample-list::before, .sample-list::after {
    content: '';
    height: 4px;
    border-radius: 1px;
    background: var(--sample-accent);
  }
  .sample-menu::after, .sample-list::after { opacity: .36; }
  .sample-list::before { background: var(--sample-text); width: 68%; }
  .preset-name {
    display: flex;
    justify-content: center;
    align-items: center;
    gap: var(--space-xs);
    font-size: var(--fs-label);
    line-height: var(--lh-heading);
    font-weight: 600;
    text-align: center;
  }
  .check { color: var(--selected); font-weight: 700; }
  @media (prefers-reduced-transparency: reduce), (prefers-contrast: more), (forced-colors: active) {
    .swatch.glass-sample { background: var(--sample-base); }
    .glass-sample :is(.sample-menu, .sample-list) { background: var(--sample-panel); }

    .preset-card.active { outline: 2px solid currentColor; outline-offset: -3px; }
    .sample-menu::after, .sample-list::after { opacity: 1; }
  }

  .mono { font-family: Consolas, monospace; }

  .color-input {
    min-width: 0;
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

  .save-warning { color: var(--err); font-size: var(--fs-body); }
  .actions { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
</style>
