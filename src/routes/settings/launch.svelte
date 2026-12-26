<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { slideSwitch } from '$lib/fluid-controls';
  import { selection as slideSelection } from '$lib/selection';
  import { onMount } from 'svelte';
  import { refreshVersions } from '$lib/version-selection';
  import { arrowFocus } from '$lib/motion';
  import MyCard from '$lib/components/MyCard.svelte';
  import { call, CMD } from '$lib/api';
  import { open } from '@tauri-apps/plugin-dialog';
  import type { DownloadEngineInfo, GpuPreference, GpuStatus, Settings } from '$lib/types';
  import { currentVersion, versions, settings, hint, sourceEpoch } from '$lib/stores/app';

  type MemoryEstimate = { available_mb: number; memory_mb: number; enabled_mods: number };
  type Collector = NonNullable<Settings['gc_preset']>;
  const collectors = [
    { value: 'custom', title: '自定义', detail: '使用下方 JVM 参数指定的回收器，留空由 Java 决定。' },
    { value: 'default', title: 'Java 默认', detail: '由 Java 决定回收器，启动时忽略附加参数中的回收器选择。' },
    { value: 'g1', title: 'G1', detail: '均衡模式，启动时替换附加参数中的回收器选择。' },
    { value: 'zgc', title: 'ZGC', detail: '低延迟模式，使用 64 位 Java 17 或更新版本，其他版本改用 G1。' }
  ] as const;
  const windowModes = [
    { value: 'custom', title: '指定尺寸' },
    { value: 'follow', title: '跟随启动器' },
    { value: 'full', title: '全屏' }
  ] as const;

  let memory = $state(4096);
  let autoMemory = $state(false);
  let collector = $state<Collector>('custom');
  let preview = $state<MemoryEstimate | null>(null);
  let previewBusy = $state(false);
  let previewError = $state('');
  let refreshCount = $state(0);
  const versionName = $derived($currentVersion || $settings?.selected_version || '');
  const versionProfile = $derived($versions.find((v) => v.name === versionName)?.profile);
  const displayMemory = $derived(autoMemory && preview ? preview.memory_mb : memory);
  let gameArgs = $state('');
  let firstLaunchChinese = $state(false);
  let priority = $state('normal');
  let visibility = $state('stay');
  let gameDir = $state('');
  let defaultDir = $state('');
  let bookmarks = $state<Record<string, string>>({});
  let label = $state('');
  const folderPath = $derived(gameDir.trim() || ($settings?.game_dir ? '' : defaultDir));
  const savedPath = $derived(Object.keys(bookmarks).find(path => path.toLowerCase() === folderPath.toLowerCase()));
  $effect(() => { label = savedPath ? bookmarks[savedPath] : ''; });

  function saveBookmark() {
    if (!folderPath || !label.trim()) return;
    bookmarks[savedPath || folderPath] = label.trim();
  }
  let source = $state<'auto' | 'official' | 'mirror'>('auto');
  let width = $state(854);
  let height = $state(480);
  let windowMode = $state<(typeof windowModes)[number]['value']>('custom');
  let jvmArgs = $state('');
  let directoryError = $state('');
  let saving = $state(false);
  let transferring = $state(false);
  let beforeImport = $state<ReturnType<typeof portableFields> | null>(null);
  let p2pEnabled = $state(true);
  let aria2Enabled = $state(true);
  let aria2Path = $state('');
  let downloadLimit = $state(0);
  let downloadConcurrency = $state(0);
  const invalidLimit = $derived(!Number.isInteger(downloadLimit) || downloadLimit < 0 || downloadLimit > 1048576);
  const invalidConcurrency = $derived(!Number.isInteger(downloadConcurrency) || downloadConcurrency < 0 || downloadConcurrency > 64);
  let limitField: HTMLInputElement;
  let concurrencyField: HTMLInputElement;
  let engineInfo = $state<DownloadEngineInfo | null>(null);
  let gpuPreference = $state<GpuPreference>('auto');
  let gpuStatus = $state<GpuStatus | null>(null);
  let gpuBusy = $state(false);
  let scanningGpu = $state(false);
  let gpuRefresh: Settings | null = null;
  let gpuError = $state('');
  let engineError = $state('');

  const GPU_OPTIONS: Array<{ value: GpuPreference; title: string; desc: string }> = [
    { value: 'auto', title: '自动', desc: '由 Windows 与 WebView2 决定' },
    { value: 'discrete', title: '独立显卡', desc: '高性能，适合大型投影' },
    { value: 'integrated', title: '集成显卡', desc: '低功耗，省电与续航优先' }
  ];

  onMount(async () => {
    const s = $settings;
    if (s) apply(s);
    const r = await call<string>(CMD.getGameDir);
    if (r.code === 200 && r.data) defaultDir = r.data;
    else directoryError = r.msg || '无法读取默认目录，请手动选择游戏目录。';
    await Promise.all([loadEngineInfo(), loadGpuStatus()]);
  });

  function normalizeGpu(value: string | undefined): GpuPreference {
    return value === 'discrete' || value === 'integrated' ? value : 'auto';
  }

  function gpuLabel(value: string): string {
    return value === 'discrete' ? '独立显卡' : value === 'integrated' ? '集成显卡' : '自动';
  }

  async function loadGpuStatus() {
    if (scanningGpu) return;
    scanningGpu = true;
    const beforeScan = gpuStatus;
    gpuError = '';
    try {
      const r = await call<GpuStatus>(CMD.getGpuStatus);
      // 单独应用显卡设置可能早于本次检测结束，不能回写旧状态。
      if (gpuStatus !== beforeScan) return;
      if (r.code === 200 && r.data) gpuStatus = r.data;
      else gpuError = r.msg || '无法读取显卡信息，请重新检测。';
    } finally {
      scanningGpu = false;
    }
  }

  async function applyGpuOnly() {
    if (gpuBusy) return;
    gpuBusy = true;
    try {
      const r = await call<GpuStatus>(CMD.applyGpuRendering, { preference: gpuPreference });
      if (r.code === 200 && r.data) {
        gpuStatus = r.data;
        gpuError = '';
        const s = await call<Settings>(CMD.getSettings);
        if (s.code === 200 && s.data) {
          gpuRefresh = s.data;
          settings.set(s.data);
        }
        hint(
          'success',
          r.data.restart_required
            ? 'GPU 渲染偏好已保存，重启启动器后完全生效'
            : 'GPU 渲染偏好已应用'
        );
      } else {
        hint('error', `应用 GPU 设置失败：${r.msg}`);
      }
    } finally {
      gpuBusy = false;
    }
  }

  async function loadEngineInfo() {
    const r = await call<DownloadEngineInfo>(CMD.getDownloadEngineInfo);
    if (r.code === 200 && r.data) {
      engineInfo = r.data;
      engineError = '';
    } else {
      engineError = r.msg || '无法读取下载引擎信息。';
    }
  }

  async function browseAria2() {
    try {
      const picked = await open({
        multiple: false,
        directory: false,
        title: '选择 aria2c.exe',
        filters: [{ name: 'aria2', extensions: ['exe'] }]
      });
      const path = Array.isArray(picked) ? picked[0] : picked;
      if (path) aria2Path = path;
    } catch (e) {
      hint('error', `选择 aria2c.exe 失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }

  $effect(() => {
    const s = $settings;
    // 单独同步 GPU 偏好时保留其余未提交的表单输入。
    if (s && s !== gpuRefresh) apply(s);
  });

  $effect(() => {
    if (!autoMemory) return;
    const version = versionName;
    void refreshCount;
    let active = true;
    previewBusy = true;
    previewError = '';
    preview = null;
    void call<MemoryEstimate>(CMD.previewLaunchMemory, { version }).then((r) => {
      if (!active) return;
      previewBusy = false;
      if (r.code === 200 && r.data) preview = r.data;
      else previewError = r.msg || '读取可用内存失败';
    });
    return () => { active = false; };
  });

  function apply(s: Settings) {
    beforeImport = null;
    memory = s.memory_mb || 4096;
    autoMemory = !!s.auto_memory;
    collector = s.gc_preset ?? 'custom';
    gameDir = s.game_dir || '';
    bookmarks = { ...s.named_game_dirs };
    source = (s.download_source as 'auto' | 'official' | 'mirror') || 'auto';
    width = s.window_width || 854;
    height = s.window_height || 480;
    windowMode = s.fullscreen ? 'full' : s.follow_launcher_size ? 'follow' : 'custom';
    jvmArgs = s.jvm_args || '';
    gameArgs = s.game_args || '';
    firstLaunchChinese = !!s.first_launch_chinese;
    priority = s.process_priority || 'normal';
    visibility = s.launcher_visibility || 'stay';
    p2pEnabled = s.p2p_enabled !== false;
    aria2Enabled = s.aria2_enabled !== false;
    aria2Path = s.aria2_path || '';
    downloadLimit = s.download_limit_kib ?? 0;
    downloadConcurrency = s.download_concurrency ?? 0;
    gpuPreference = normalizeGpu(s.gpu_preference);
  }

  async function browseDir() {
    try {
      const picked = await open({ directory: true, multiple: false, title: '选择 .minecraft 游戏目录' });
      if (typeof picked === 'string') gameDir = picked;
    } catch (e) {
      hint('error', `选择目录失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }

  function portableFields() {
    return {
      memory_mb: memory, auto_memory: autoMemory, gc_preset: collector,
      window_width: width, window_height: height,
      fullscreen: windowMode === 'full', follow_launcher_size: windowMode === 'follow',
      launcher_visibility: visibility, process_priority: priority
    };
  }

  function setPortableFields(p: ReturnType<typeof portableFields>) {
    memory = p.memory_mb;
    autoMemory = p.auto_memory;
    collector = p.gc_preset;
    width = p.window_width;
    height = p.window_height;
    windowMode = p.fullscreen ? 'full' : p.follow_launcher_size ? 'follow' : 'custom';
    visibility = p.launcher_visibility;
    priority = p.process_priority;
  }

  function undoImport() {
    if (!beforeImport) return;
    setPortableFields(beforeImport);
    beforeImport = null;
    hint('success', '已还原导入前的启动设置');
  }

  function validPreferences() {
    if (!Number.isInteger(memory) || memory < 512 || memory > 32768) {
      hint('error', '最大内存应在 512 至 32768 MB 之间');
      return false;
    }
    if (!Number.isInteger(width) || width < 320 || width > 16384 ||
        !Number.isInteger(height) || height < 240 || height > 16384) {
      hint('error', '请在「指定尺寸」中输入整数，宽度 320 至 16384 像素，高度 240 至 16384 像素');
      return false;
    }
    return true;
  }

  async function transfer(mode: 'import' | 'export') {
    if (transferring || saving || (mode === 'export' && !validPreferences())) return;
    transferring = true;
    const importing = mode === 'import';
    try {
      const path = importing
        ? await open({ title: '导入启动设置', multiple: false, filters: [{ name: 'XML 启动设置', extensions: ['json'] }] })
        : await open({ title: '选择保存启动设置的文件夹', multiple: false, directory: true });
      if (typeof path !== 'string') return;
      if (importing) {
        const r = await call<ReturnType<typeof portableFields>>(CMD.importLaunchPreferences, { path });
        if (r.code !== 200 || !r.data) return hint('error', '导入失败：' + r.msg);
        beforeImport ??= portableFields();
        setPortableFields(r.data);
        hint('success', '已填入启动设置，检查后点「保存启动设置」应用');
      } else {
        const r = await call<string>(CMD.exportLaunchPreferences, { directory: path, preferences: portableFields() });
        if (r.code === 200 && r.data) hint('success', '已导出 ' + r.data);
        else hint('error', '导出失败：' + r.msg);
      }
    } catch (e) {
      hint('error', '打开文件选择器失败：' + String(e));
    } finally {
      transferring = false;
    }
  }

  async function save() {
    const s = $settings;
    if (!s || saving || transferring || !validPreferences()) return;
    if (invalidLimit || invalidConcurrency) {
      (invalidLimit ? limitField : concurrencyField).focus();
      return;
    }
    saving = true;
    const sourceChanged = source !== s.download_source;
    const gpuChanged = gpuPreference !== normalizeGpu(s.gpu_preference);
    try {
      const updated: Settings = {
        ...s,
        ...portableFields(),
        game_dir: gameDir.trim(),
        named_game_dirs: { ...bookmarks },
        download_source: source,
        download_limit_kib: downloadLimit,
        download_concurrency: downloadConcurrency,
        first_launch_chinese: firstLaunchChinese,
        jvm_args: jvmArgs,
        game_args:gameArgs,
        p2p_enabled: p2pEnabled,
        aria2_enabled: aria2Enabled,
        aria2_path: aria2Path.trim(),
        gpu_preference: gpuPreference
      };
      const r = await call<Settings>(CMD.saveSettings, { settings: updated });
      if (r.code === 200 && r.data) {
        settings.set(r.data);
        if (s.game_dir !== r.data.game_dir) {
          await refreshVersions();
          const dir = await call<string>(CMD.getGameDir);
          if (dir.code === 200 && dir.data) defaultDir=dir.data;
        }
        if (sourceChanged) sourceEpoch.update((n) => n + 1);
        // 关闭 P2P 时立即停止运行中的节点。开启后进入联机页时再启动。
        if (!p2pEnabled) await call(CMD.p2pStop);
        let gpuNeedsRestart = false;
        if (gpuChanged) {
          const gr = await call<GpuStatus>(CMD.applyGpuRendering, { preference: gpuPreference });
          if (gr.code === 200 && gr.data) {
            gpuStatus = gr.data;
            gpuError = '';
            gpuNeedsRestart = gr.data.restart_required;
          } else {
            hint('error', `GPU 设置应用失败：${gr.msg}`);
          }
        }
        hint(
          'success',
          gpuNeedsRestart ? '启动设置已保存；GPU 切换将在重启启动器后完全生效' : '启动设置已保存'
        );
        const g = await call<string>(CMD.getGameDir);
        if (g.code === 200 && g.data) defaultDir = g.data;
        await loadEngineInfo();
      } else {
        hint('error', `保存失败：${r.msg}`);
      }
    } finally {
      saving = false;
    }
  }
</script>

<div class="stack">
  <MyCard title="内存与 Java 参数" subtitle="单独配置过的版本优先使用该版本的设置">
    <div class="field">
      <div class="field-head">
        <label class="check-row">
          <input type="checkbox" role="switch" use:slideSwitch bind:checked={autoMemory} />
          自动分配内存
        </label>
        <span class="value" aria-live="polite">
          {autoMemory && previewBusy ? '正在估算…' : (autoMemory && preview ? '全局估算 ' : '最大内存 ') + displayMemory + ' MB'}
        </span>
      </div>
      {#if autoMemory}
        <div class="field-head">
          <div class="hint-text" role="status">
            {#if previewError}
              <span class="error">{previewError}。无法读取时使用手动值 {memory} MB。</span>
            {:else if preview}
              可用 {preview.available_mb} MB · {versionName ? versionName + ' 启用 ' + preview.enabled_mods + ' 个 Mod' : '未选择版本，按原版估算'}。
              启动时重新计算，32 位 Java 上限 1024 MB。
              {#if preview.available_mb < 2048}<span class="error">可用内存偏低，请先关闭其他程序。</span>{/if}
            {/if}
          </div>
          <button class="btn btn-text btn-sm" disabled={previewBusy} onclick={() => refreshCount++}>重新估算</button>
        </div>
      {:else}
        <input class="range" aria-label="最大内存" aria-valuetext={`${memory} MB`} type="range" min="512" max="32768" step="512" bind:value={memory} />
        <div class="range-marks"><span>512 MB</span><span>16 GB</span><span>32 GB</span></div>
      {/if}
      {#if versionProfile?.memory_mb}<div class="hint-text">「{versionName}」已单独指定 {versionProfile.memory_mb} MB。</div>{/if}
    </div>
    <div class="field">
      <span class="field-head" id="gc-label">垃圾回收器</span>
      <div role="group" aria-labelledby="gc-label" class="seg" use:slideSelection use:arrowFocus={'horizontal'}>
        {#each collectors as item (item.value)}
          <button aria-pressed={collector === item.value} onclick={() => collector = item.value}>{item.title}</button>
        {/each}
      </div>
      <span class="hint-text" role="status">
        {collectors.find((item) => item.value === collector)?.detail}
        {#if versionProfile?.jvm_args}「{versionName}」已单独指定 JVM 参数。{/if}
      </span>
    </div>
    <div class="field">
      <label class="field-head" for="jvm-args">附加 JVM 参数</label>
      <input id="jvm-args" class="input" bind:value={jvmArgs} placeholder="-XX:+UseG1GC" />
    </div>
  </MyCard>

  <MyCard title="游戏目录" subtitle="所有版本、资产与依赖库都会放在这里">
    {#if Object.keys(bookmarks).length}
      <label class="field">常用目录
        <select class="select" aria-label="常用目录" value={savedPath || ''}
          onchange={e => { gameDir = e.currentTarget.value; }}>
          <option value="" disabled>选择目录，保存后切换</option>
          {#each Object.entries(bookmarks) as [path, title] (path)}
            <option value={path}>{title} · {path}</option>
          {/each}
        </select>
      </label>
    {/if}
    <div class="row">
      <datalist id="recent-game-dirs">
        {#each $settings?.recent_game_dirs ?? [] as recent}<option value={recent}></option>{/each}
      </datalist>
      <input class="input grow" list="recent-game-dirs" aria-label="游戏目录" bind:value={gameDir} placeholder={defaultDir || '启动器同级目录/.minecraft'} />
      <button use:glassButton class="btn btn-secondary" onclick={browseDir}>浏览文件夹</button>
    </div>
    {#if $settings?.recent_game_dirs?.length}
      <label class="field">最近使用的目录
        <select class="select" aria-label="最近使用的目录" value="" onchange={(event) => { gameDir=event.currentTarget.value;event.currentTarget.value=''; }}>
          <option value="" disabled>选择后点保存以切换</option>
          {#each $settings.recent_game_dirs as directory}<option value={directory}>{directory}</option>{/each}
        </select>
      </label>
    {/if}
    {#if !gameDir.trim() && !defaultDir && directoryError}
      <p class="tip error" role="alert">{directoryError}</p>
    {:else}
      <p class="tip">当前使用：<span class="mono">{defaultDir || '读取中…'}</span></p>
    {/if}
    {#if folderPath}
      <div class="row bookmark-row">
        <input class="input grow" aria-label="游戏目录名称" bind:value={label} maxlength="48"
          placeholder="目录名称，例如 生存服" onkeydown={e => {
            if (e.key === 'Enter' && !e.isComposing) saveBookmark();
          }} />
        <button use:glassButton class="btn btn-secondary" disabled={!label.trim() || (!!savedPath && label.trim() === bookmarks[savedPath])}
          onclick={saveBookmark}>{savedPath ? '修改名称' : '加入常用'}</button>
        {#if savedPath}<button class="btn btn-text" onclick={() => { if (savedPath) delete bookmarks[savedPath]; }}>移出常用</button>{/if}
      </div>
      <p class="tip">点「保存启动设置」应用目录更改。移出常用会保留游戏文件。</p>
    {/if}
  </MyCard>

  <MyCard title="下载与窗口" subtitle="下载源切换后，搜索页会自动清空旧结果">
    <div class="field">
      <span id="window-label" class="field-head">游戏窗口</span>
      <div role="group" aria-labelledby="window-label" class="seg" use:slideSelection use:arrowFocus={'horizontal'}>
        {#each windowModes as mode (mode.value)}
          <button aria-pressed={windowMode === mode.value} onclick={() => windowMode = mode.value}>{mode.title}</button>
        {/each}
      </div>
    </div>
    <div class="grid-2">
      <div class="field">
        <div class="field-head"><span>下载源</span></div>
        <select class="select" aria-label="下载源" bind:value={source}>
          <option value="auto">自动选源</option>
          <option value="official">仅官方源</option>
          <option value="mirror">镜像优先（BMCLAPI / MCIM）</option>
        </select>
        {#if source === 'auto'}
          <span class="hint-text">{downloadLimit > 0 ? '限速时，下载失败才会尝试备用源。' : '游戏文件有多个来源时，自动测速，持续低速时尝试换源。'}</span>
        {/if}
      </div>
      <div class="field">
        <span class="field-head">窗口尺寸（像素）</span>
        {#if windowMode === 'custom'}
          <div class="row">
            <input class="input size-input" type="number" aria-label="游戏窗口宽度（像素）" min="320" max="16384" bind:value={width} />
            <span class="label">×</span>
            <input class="input size-input" type="number" aria-label="游戏窗口高度（像素）" min="240" max="16384" bind:value={height} />
          </div>
        {:else}
          <span class="hint-text">{windowMode === 'full' ? '使用游戏全屏分辨率' : '启动时读取启动器的窗口尺寸'}</span>
        {/if}
      </div>
    </div>
    <div class="grid-2">
      <label class="field">游戏启动后
        <select class="select" bind:value={visibility}>
          <option value="stay">保持启动器窗口</option>
          <option value="minimize">最小化启动器</option>
          <option value="hide">隐藏启动器，游戏退出后恢复</option>
          <option value="hide_exit">隐藏启动器，游戏正常结束后退出</option>
        </select>
        {#if visibility === 'hide_exit'}<span class="hint-text">游戏崩溃或仍有版本在安装时将恢复启动器。</span>{/if}
      </label>
      <label class="field">游戏进程优先级
        <select class="select" bind:value={priority}>
          <option value="lower">低于正常</option><option value="normal">正常</option><option value="higher">高于正常</option>
        </select>
      </label>
    </div>
    <label class="field">附加游戏参数
      <input class="input" bind:value={gameArgs} placeholder="用空格分隔，带空格的路径请加双引号" />
    </label>
    <label class="check-row">
      <input type="checkbox" role="switch" use:slideSwitch bind:checked={firstLaunchChinese} aria-describedby="first-language-help" />
      新游戏首次启动使用简体中文
    </label>
    <p class="tip" id="first-language-help">游戏目录已有 options.txt 时，保留原来的语言和设置。</p>
  </MyCard>

  <MyCard collapsible collapsed title="GPU 渲染" subtitle="为启动器界面与投影 3D 预览选择独显或核显，切换后需要重启启动器完全生效">
    <div class="gpu-options" use:arrowFocus={'horizontal'}>
      {#each GPU_OPTIONS as opt (opt.value)}
        <button
          type="button"
          class="gpu-option"
          class:active={gpuPreference === opt.value}
          aria-pressed={gpuPreference === opt.value}
          onclick={() => (gpuPreference = opt.value)}
        >
          <span class="gpu-option-title">{opt.title}</span>
          <span class="gpu-option-desc">{opt.desc}</span>
        </button>
      {/each}
    </div>

    {#if gpuStatus}
      <div class="gpu-adapters">
        {#if gpuStatus.adapters.length}
          {#each gpuStatus.adapters as adapter (adapter.name)}
            <div class="gpu-adapter">
              <span
                class="gpu-kind"
                class:discrete={adapter.kind === 'discrete'}
                class:integrated={adapter.kind === 'integrated'}
              >
                {adapter.detail}
              </span>
              <span class="gpu-name">{adapter.name}</span>
              <span class="gpu-meta">
                {adapter.vendor}{adapter.memory_mb
                  ? ` · ${(adapter.memory_mb / 1024).toFixed(1)} GB`
                  : ''}
              </span>
            </div>
          {/each}
        {:else}
          <p class="tip">没有读取到显示适配器信息，WebView2 将使用系统默认 GPU。</p>
        {/if}
      </div>
      <p class="tip" role="status">{gpuStatus.message}</p>
      <p class="tip">
        当前进程：<span class="gpu-state">{gpuLabel(gpuStatus.active)}</span>
        · Windows 图形首选项：<span class="gpu-state">{gpuStatus.registry_ok ? '已设置' : '未设置'}</span>
      </p>
    {/if}
    {#if gpuError}
      <p class="tip error" role="alert">{gpuError}</p>
    {:else if !gpuStatus || scanningGpu}
      <p class="tip" role="status">正在检测本机显卡…</p>
    {/if}

    <div class="gpu-actions">
      <button use:glassButton class="btn btn-secondary btn-sm" onclick={applyGpuOnly} disabled={gpuBusy}>
        {gpuBusy ? '应用中…' : '立即应用 GPU 设置'}
      </button>
      <button class="btn btn-text btn-sm" onclick={loadGpuStatus} disabled={gpuBusy || scanningGpu}>{scanningGpu ? '检测中…' : '重新检测'}</button>
    </div>
  </MyCard>

  <MyCard title="下载引擎" subtitle="保存后从下一批游戏文件开始生效。启动器更新不受影响。">
    <div class="grid-2">
      <div class="field">
        <label for="download-limit">总下载限速（KiB/s）</label>
        <input id="download-limit" type="number" class="input" min="0" max="1048576" step="1"
          bind:this={limitField} bind:value={downloadLimit} aria-invalid={invalidLimit} aria-describedby="download-limit-help" />
        <span id="download-limit-help" class="hint-text" class:error={invalidLimit} aria-live="polite">
          {#if invalidLimit}请输入 0 至 1048576 的整数
          {:else if downloadLimit === 0}0 表示不限速，1024 表示每秒 1 MiB
          {:else}合计上限 {(downloadLimit / 1024).toLocaleString('zh-CN', { maximumFractionDigits: 3 })} MiB/s，填 0 取消限速{/if}
        </span>
      </div>
      <div class="field">
        <label for="download-concurrency">最大并发文件数</label>
        <input id="download-concurrency" type="number" class="input" min="0" max="64" step="1"
          bind:this={concurrencyField} bind:value={downloadConcurrency} aria-invalid={invalidConcurrency} aria-describedby="download-concurrency-help" />
        <span id="download-concurrency-help" class="hint-text" class:error={invalidConcurrency} aria-live="polite">
          {#if invalidConcurrency}请输入 0 至 64 的整数
          {:else if downloadConcurrency === 0}0 表示自动，{downloadLimit > 0 ? '限速时使用默认并发上限' : '根据网络状况调整并发数'}
          {:else}每批最多同时下载 {downloadConcurrency} 个文件，填 0 恢复自动{/if}
        </span>
      </div>
    </div>
    <label class="check-row">
      <input type="checkbox" role="switch" use:slideSwitch bind:checked={aria2Enabled} aria-describedby="aria2-policy" />
      不限速时使用 aria2 加速大文件
    </label>
    <p id="aria2-policy" class="tip" role="status">
      {#if downloadLimit > 0 && !invalidLimit}限速期间统一使用内置下载器，取消限速后恢复此设置。
      {:else}安装器、客户端、Mod 和整合包可以使用 aria2。小型资源使用内置下载器。{/if}
    </p>
    <div class="row engine-row">
      <input
        class="input grow"
        aria-label="aria2c.exe 路径"
        bind:value={aria2Path}
        placeholder="留空自动查找：启动器目录\aria2\aria2c.exe"
      />
      <button use:glassButton class="btn btn-secondary" onclick={browseAria2}>选择 aria2c.exe</button>
    </div>
    {#if engineError}
      <p class="tip error" role="alert">{engineError}</p>
    {:else if !engineInfo}
      <p class="tip" role="status">正在检测下载引擎…</p>
    {:else if engineInfo.aria2_found}
      <p class="tip">已检测到：<span class="mono">{engineInfo.detected_path}</span></p>
    {:else}
      <p class="tip">
        未检测到 aria2c.exe，将使用内置下载器。把 aria2c.exe 放到启动器目录下的
        <span class="mono">aria2\aria2c.exe</span> 即可自动识别。
      </p>
    {/if}
  </MyCard>

  <MyCard title="P2P 功能" subtitle="管理游戏联机与文件传输">
    <label class="check-row">
      <input type="checkbox" role="switch" use:slideSwitch bind:checked={p2pEnabled} />
      启用 P2P 联机与文件传输
    </label>
    <p class="tip">
      关闭并保存后，正在运行的节点会停止。重新开启并保存后，进入「联机」即可启动节点。
    </p>
  </MyCard>

  <MyCard collapsible collapsed title="迁移启动设置" subtitle="仅包含内存、垃圾回收器、窗口和进程优先级。账号、路径、自定义参数和网络设置不会迁移。">
    <div class="actions">
      <button use:glassButton class="btn btn-secondary" disabled={transferring || saving || !$settings} onclick={() => transfer('import')}>导入设置</button>
      <button use:glassButton class="btn btn-secondary" disabled={transferring || saving || !$settings} onclick={() => transfer('export')}>导出当前设置</button>
      {#if beforeImport}<button class="btn btn-text" disabled={transferring || saving} onclick={undoImport}>撤销导入</button>{/if}
    </div>
    {#if beforeImport}<p class="tip" role="status">已填入导入值，检查后点击「保存启动设置」应用。</p>{/if}
  </MyCard>

</div>
<div class="actions save-row">
  <button use:glassButton={'tinted'} class="btn btn-primary" onclick={save} disabled={saving || transferring || !$settings}>{saving ? '保存中…' : '保存启动设置'}</button>
</div>

<style>
  .bookmark-row { flex-wrap: wrap; margin-top: var(--space-sm); }
  .bookmark-row input { min-width: 10em; }
  .stack {
    display: flex;
    flex: 1;
    min-height: 0;
    flex-direction: column;
    gap: 14px;
    overflow: auto;
    margin: -4px -8px 0;
    padding: 4px 8px 12px;
    scroll-padding-block: var(--space-md);
  }
  @media (prefers-reduced-transparency: no-preference) and (prefers-contrast: no-preference) {
    .stack { mask-image: linear-gradient(var(--ink) calc(100% - var(--space-md)), transparent); }
  }
  .field { display: flex; flex-direction: column; min-width: 0; gap: 8px; margin-bottom: 14px; }
  .field:last-child { margin-bottom: 0; }
  .field-head { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; justify-content: space-between; font-size: var(--fs-label); color: var(--text-dim); }
  .field-head .check-row { margin-top: 0; }
  .value { color: var(--primary-dim); font-weight: 600; }
  .hint-text { font-size: var(--fs-caption); line-height: var(--lh-caption); color: var(--text-dim); overflow-wrap: anywhere; }
  .field-head .hint-text { flex: 1 1 16em; }
  .seg { display: flex; font-size: var(--fs-label); }
  .seg button { flex: 1; min-width: 0; padding: 4px 6px; }
  .range { width: 100%; margin-inline: 0; accent-color: var(--primary); }
  .range-marks { display: flex; justify-content: space-between; font-size: var(--fs-caption); color: var(--text-dim); }
  .row { display: flex; align-items: center; gap: 8px; }
  .tip { color: var(--text-dim); font-size: var(--fs-caption); margin: 9px 0 0; line-height: 1.55; }
  .error { color: var(--err); overflow-wrap: anywhere; }
  .mono { font-family: Consolas, monospace; color: var(--primary); user-select: text; word-break: break-all; }
  .grid-2 { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 19em), 1fr)); gap: 14px 16px; margin-bottom: 14px; }
  .grid-2 .field { margin: 0; }
  .size-input { width: min(100%, 8em); }
  .check-row { display: flex; align-items: center; gap: 8px; font-size: var(--fs-label); color: var(--text-dim); margin-top: 12px; }
  .check-row input { accent-color: var(--primary); }
  .engine-row { margin-top: 12px; }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .save-row {
    flex: none;
    align-self: flex-end;
    padding-block: var(--space-xs);
  }
  :global(.app-root:has(.download-dock)) .save-row { margin-right: 56px; }
  .label { color: var(--text-dim); font-size: var(--fs-label); }
  .gpu-options { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 11em), 1fr)); gap: 8px; }
  .gpu-option {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 11px 12px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background: var(--bg-deep);
    text-align: left;
    color: var(--text-dim);
  }
  .gpu-option:hover { border-color: var(--primary-dim); color: var(--text); }
  .gpu-option.active {
    border-color: var(--primary);
    background: var(--pcl-active);
    color: var(--text);
  }
  .gpu-option-title { font-size: var(--fs-label); font-weight: 600; }
  .gpu-option.active .gpu-option-title { color: var(--primary); }
  .gpu-option-desc { font-size: var(--fs-caption); line-height: 1.45; color: var(--text-dim); }
  .gpu-adapters { margin-top: 13px; display: flex; flex-direction: column; gap: 6px; }
  .gpu-adapter {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 9px;
    border-radius: 6px;
    background: var(--bg-deep);
    border: 1px solid var(--border);
  }
  .gpu-kind {
    flex: 0 0 auto;
    padding: 2px 6px;
    border-radius: 4px;
    font-size: var(--fs-caption);
    color: var(--text-dim);
    background: var(--pcl-hover);
  }
  .gpu-kind.discrete { color: var(--primary); background: var(--pcl-active); }
  .gpu-kind.integrated { color: var(--ok); background: color-mix(in srgb, var(--ok) 14%, transparent); }
  .gpu-name { flex: 1; min-width: 0; font-size: var(--fs-caption); color: var(--text); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .gpu-meta { flex: 0 0 auto; font-size: var(--fs-caption); color: var(--text-dim); }
  .gpu-state { color: var(--primary); }
  .gpu-actions { display: flex; align-items: center; gap: 8px; margin-top: 12px; }
</style>
