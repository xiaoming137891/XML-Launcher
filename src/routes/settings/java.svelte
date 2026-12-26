<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { onMount } from 'svelte';
  import { arrowFocus } from '$lib/motion';
  import MyCard from '$lib/components/MyCard.svelte';
  import LoadingSpinner from '$lib/components/LoadingSpinner.svelte';
  import { call, CMD } from '$lib/api';
  import { open } from '@tauri-apps/plugin-dialog';
  import type { JavaInfo, LocalVersion, Settings } from '$lib/types';
  import { settings, versions, currentVersion, hint } from '$lib/stores/app';

  let javaList = $state<JavaInfo[]>([]);
  let scanning = $state(false);
  let saving = $state(false);
  let downloading = $state(false);
  let selectedPath = $state('');
  // 显式选择自动模式也是一次编辑，异步扫描不应重新填入路径。
  let pathRevision = 0;
  function editPath(path: string) {
    pathRevision++;
    selectedPath = path;
  }
  let recommended = $state(0);

  const currentFullVersion = $derived($currentVersion || $settings?.selected_version || '');
  const currentGameVersion = $derived(
    $versions.find((v: LocalVersion) => v.name === currentFullVersion)?.game_version || ''
  );

  let lastRecommendedFor = '';
  $effect(() => {
    if (currentFullVersion && currentFullVersion !== lastRecommendedFor) {
      lastRecommendedFor = currentFullVersion;
      loadRecommended();
    }
  });

  onMount(() => {
    selectedPath = $settings?.java_path ?? '';
    scan();
  });

  async function scan() {
    scanning = true;
    try {
      const r = await call<JavaInfo[]>(CMD.scanJava);
      if (r.code === 200 && r.data) {
        javaList = r.data;
        if (!selectedPath && pathRevision === 0) {
          selectedPath = r.data.find((j) => j.major === recommended)?.path ?? r.data[0]?.path ?? '';
        }
      } else {
        hint('error', `扫描 Java 失败：${r.msg}`);
      }
    } finally {
      scanning = false;
    }
  }

  async function loadRecommended() {
    if (!currentFullVersion) return;
    const mcVersion = currentFullVersion;
    const r = await call<number>(CMD.recommendJava, { mcVersion });
    if (mcVersion === currentFullVersion && r.code === 200 && r.data) recommended = r.data;
  }

  async function ensureJava() {
    if (!currentFullVersion) {
      hint('error', '请先在主页选择一个游戏版本');
      return;
    }
    const initialRevision = pathRevision;
    downloading = true;
    hint('info', `正在检查 Java ${recommended || ''}，缺失时会自动下载…`);
    try {
      const r = await call<JavaInfo>(CMD.ensureJava, { mcVersion: currentFullVersion });
      if (r.code === 200 && r.data) {
        if (initialRevision === pathRevision) selectedPath = r.data.path;
        hint('success', `Java ${r.data.major} 已就绪`);
        await scan();
      } else {
        hint('error', `自动安装 Java 失败：${r.msg}`);
      }
    } finally {
      downloading = false;
    }
  }

  async function browse() {
    try {
      const picked = await open({
        multiple: false,
        directory: false,
        title: '选择 java.exe',
        filters: [{ name: 'Java 可执行文件', extensions: ['exe'] }]
      });
      if (typeof picked === 'string') {
        editPath(picked);
      }
    } catch (e) {
      hint('error', `选择文件失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }

  async function save() {
    const s = $settings;
    if (!s) return;
    saving = true;
    try {
      const updated: Settings = { ...s, java_path: selectedPath, auto_java: !selectedPath };
      const r = await call<Settings>(CMD.saveSettings, { settings: updated });
      if (r.code === 200 && r.data) {
        settings.set(r.data);
        hint('success', updated.java_path ? 'Java 路径已保存' : '已切换为自动选择 Java');
      } else {
        hint('error', `保存失败：${r.msg}`);
      }
    } finally {
      saving = false;
    }
  }
</script>

<div class="stack">
  <MyCard title="Java 运行时" subtitle="启动游戏和安装 Forge/NeoForge 都会使用此 Java">
    {#snippet actions()}
      <button use:glassButton class="btn btn-secondary btn-sm" onclick={ensureJava} disabled={downloading || scanning || !currentGameVersion}>
        {downloading ? '准备 Java…' : `自动安装 Java ${recommended || ''}`}
      </button>
      <button use:glassButton class="btn btn-secondary btn-sm" onclick={scan} disabled={scanning || downloading}>
        {scanning ? '扫描中…' : '重新扫描'}
      </button>
    {/snippet}

    {#if scanning && javaList.length === 0}
      <LoadingSpinner text="扫描常见 Java 安装位置…" />
    {:else if javaList.length === 0}
      <div class="empty">
        <div class="empty-title">没有检测到 Java</div>
        <div class="empty-sub">请安装 Java 17/21，或手动选择 java.exe。对应版本推荐 Java {recommended || '—'}。</div>
        <button use:glassButton class="btn btn-secondary" onclick={browse}>手动选择</button>
      </div>
    {:else}
      <div class="java-list" use:arrowFocus={'vertical'}>
        {#each javaList as j (j.path)}
          <button
            type="button"
            class="java-row"
            class:selected={selectedPath === j.path}
            aria-pressed={selectedPath === j.path}
            onclick={() => editPath(j.path)}
          >
            <span class="radio" class:on={selectedPath === j.path}></span>
            <span class="java-main">
              <span class="java-title">
                Java {j.major}
                {#if j.major === recommended}<span class="chip ok">版本推荐</span>{/if}
                <span class="chip">{j.arch}</span>
              </span>
              <span class="java-path">{j.path}</span>
            </span>
            <span class="java-ver">{j.version}</span>
          </button>
        {/each}
      </div>
    {/if}

    <div class="manual-row">
      <input class="input grow" aria-label="Java 可执行文件路径" value={selectedPath}
        oninput={(e) => editPath(e.currentTarget.value)} placeholder="自动选择（留空）或输入 java.exe 绝对路径" />
      <button use:glassButton class="btn btn-secondary" onclick={browse}>浏览…</button>
    </div>
    <div class="actions">
      <button use:glassButton={'tinted'} class="btn btn-primary" onclick={save} disabled={saving || !$settings}>{saving ? '保存中…' : '保存 Java 设置'}</button>
      <button class="btn btn-text" onclick={() => editPath('')}>恢复自动选择</button>
    </div>
    <p class="tip">
      {#if !currentGameVersion}
        请先在主页选择游戏版本，再自动安装 Java。
      {:else}
        当前游戏版本 {currentGameVersion}{recommended ? `，推荐使用 Java ${recommended}` : ''}。
      {/if}
      启动时会按版本 JSON 的 javaVersion 自动切换；没有匹配 Java 时会自动下载到
      PCLLauncherData/java，并显示在右下角下载进度中。
    </p>
  </MyCard>
</div>

<style>
  .stack { display: flex; flex-direction: column; gap: 14px; }
  .java-list { display: flex; flex-direction: column; gap: 5px; max-height: 340px; overflow: auto; }
  .java-row {
    --press-scale: .992;
    display: flex; align-items: center; gap: 10px;
    padding: 9px 10px; border-radius: 7px;
    background: var(--bg-deep); text-align: left;
    border: 1px solid transparent;
  }
  .java-row.selected { border-color: var(--primary); background: var(--pcl-active); }
  .radio {
    width: 14px; height: 14px; flex: 0 0 auto;
    border: 1px solid var(--muted); border-radius: 50%;
    position: relative;
  }
  .radio.on { border-color: var(--primary); }
  .radio.on::after { content: ''; position: absolute; inset: 3px; background: var(--primary); border-radius: 50%; }
  .java-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .java-title { font-size: var(--fs-label); font-weight: 600; display: flex; align-items: center; gap: 6px; }
  .java-path { font-size: var(--fs-caption); color: var(--text-dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; user-select: text; }
  .java-ver { font-size: var(--fs-caption); color: var(--text-dim); font-family: Consolas, monospace; }
  .chip { font-size: var(--fs-caption); padding: 1px 6px; border-radius: 999px; background: var(--pcl-hover); color: var(--text-dim); }
  .chip.ok { background: color-mix(in srgb, var(--ok) 14%, transparent); color: var(--ok); }
  .manual-row { display: flex; gap: 8px; margin-top: 12px; }
  .actions { display: flex; align-items: center; gap: 10px; margin-top: 12px; }
  .tip { color: var(--text-dim); font-size: var(--fs-caption); line-height: 1.6; margin: 10px 0 0; }
  .empty { display: flex; flex-direction: column; gap: 7px; align-items: center; padding: 30px 0; text-align: center; }
  .empty-title { font-size: 13.5px; font-weight: 600; color: var(--text); }
  .empty-sub { font-size: 12px; color: var(--text-dim); max-width: 520px; line-height: 1.6; }
</style>
