<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import Confirm from '$lib/components/Confirm.svelte';
  import { slideSwitch } from '$lib/fluid-controls';
  import { selection as slideSelection } from '$lib/selection';
  import { onMount, tick } from 'svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import { arrowFocus, navigatePane } from '$lib/motion';
  import Modal from '$lib/components/Modal.svelte';
  import LoadingSpinner from '$lib/components/LoadingSpinner.svelte';
  import { call, CMD } from '$lib/api';
  import { analyzeCrash, type Finding } from '$lib/crashAnalysis';
  import type { LogLine } from '$lib/types';
  import { versions, currentVersion, hint } from '$lib/stores/app';

  type Kind = 'launcher' | 'network' | 'game' | 'crash';
  const TABS: Array<{ k: Kind; icon: string; t: string; d: string }> = [
    { k: 'launcher', icon: 'file', t: '启动器日志', d: '安装、启动与错误记录' },
    { k: 'network', icon: 'globe', t: '网络日志', d: 'URL、状态码与耗时' },
    { k: 'game', icon: 'launch', t: '游戏日志', d: 'latest.log 实时输出' },
    { k: 'crash', icon: 'info', t: '崩溃报告', d: 'crash-reports 目录' }
  ];

  let tab = $state<Kind>('launcher');
  let lines = $state<LogLine[]>([]);
  let loading = $state(false);
  let error = $state('');
  let autoRefresh = $state(true);
  let autoScroll = $state(true);
  let confirmClear = $state(false);
  let crashReports = $state<string[]>([]);
  let selectedCrash = $state('');
  let crashText = $state('');
  let analysisOpen = $state(false);
  let findings = $state<Finding[]>([]);
  let analyzedSource = $state('');
  let analyzedRows = $state(0);
  let logBox: HTMLDivElement | undefined = $state();
  let inflight = false;
  let request = 0;
  let reportRequest = 0;
  let viewVersion = $state('');

  const defaultVersion = $derived($currentVersion || $versions[0]?.name || '');
  const target = $derived(viewVersion || defaultVersion);

  $effect(() => {
    if (!viewVersion || !$versions.some((v) => v.name === viewVersion)) {
      viewVersion = defaultVersion;
    }
  });

  onMount(() => {
    load();
    const timer = setInterval(() => {
      if (autoRefresh && !inflight && !analysisOpen) load(true);
    }, 2200);
    return () => {
      clearInterval(timer);
      request++;
      reportRequest++;
    };
  });

  async function load(silent = false) {
    // Background polling yields to a new tab or version immediately.
    if (silent && inflight) return;
    const id = ++request;
    inflight = true;
    if (!silent) {
      loading = true;
      error = '';
    }
    try {
      if (tab === 'crash') {
        await loadCrashes(silent, id);
      } else {
        const r = await call<LogLine[]>(CMD.readLogs, {
          kind: tab,
          lines: 1200,
          version: target || null
        });
        if (id !== request) return;
        if (r.code === 200 && r.data) {
          lines = r.data;
          error = '';
          if (autoScroll) {
            await tick();
            if (id === request && logBox) logBox.scrollTop = logBox.scrollHeight;
          }
        } else if (!silent) {
          error = r.msg || '读取日志失败';
        }
      }
    } catch (e) {
      if (id === request && !silent) error = e instanceof Error ? e.message : String(e);
    } finally {
      if (id === request) {
        loading = false;
        inflight = false;
      }
    }
  }

  async function loadCrashes(silent: boolean, id: number) {
    if (!target) {
      crashReports = [];
      crashText = '';
      selectedCrash = '';
      reportRequest++;
      return;
    }
    const r = await call<string[]>(CMD.getCrashReports, { version: target });
    if (id !== request) return;
    if (r.code === 200 && r.data) {
      error = '';
      crashReports = r.data;
      if (crashReports.length === 0) {
        crashText = '';
        selectedCrash = '';
        reportRequest++;
        return;
      }
      if (!crashReports.includes(selectedCrash)) {
        selectedCrash = crashReports[crashReports.length - 1];
        crashText = '';
      }
      await readCrash();
    } else if (!silent) {
      error = r.msg || '读取崩溃报告失败';
    }
  }

  async function readCrash() {
    if (!selectedCrash) {
      crashText = '';
      return;
    }
    const id = ++reportRequest;
    const version = target;
    const r = await call<string>(CMD.readCrashReport, { path: selectedCrash });
    if (id !== reportRequest || tab !== 'crash' || target !== version) return;
    if (r.code === 200 && r.data != null) {
      crashText = r.data;
      error = '';
    }
    else {
      crashText = '';
      error = r.msg || '读取崩溃报告失败，请刷新报告列表。';
    }
  }

  function changeTab(k: Kind) {
    if (tab === k) return;
    reportRequest++;
    tab = k;
    crashText = '';
    lines = [];
    error = '';
    load();
  }

  function changeVersion(name: string) {
    // 这里只是切换日志查看对象，不应改变主页/启动使用的版本。
    reportRequest++;
    viewVersion = name;
    selectedCrash = '';
    lines = [];
    crashText = '';
    load();
  }

  function analyze() {
    const report = tab === 'crash';
    const rows = report ? crashText.split('\n') : lines.map((line) => line.text);
    analyzedRows = rows.length;
    const file = report ? selectedCrash.split(/[\\/]/).pop() : 'latest.log';
    analyzedSource = [target, file].filter(Boolean).join(' · ');
    findings = analyzeCrash(rows);
    analysisOpen = true;
  }

  function openGameLog() {
    analysisOpen = false;
    changeTab('game');
  }

  async function copy() {
    const text =
      tab === 'crash'
        ? crashText
        : lines.map((l) => `[${l.time}] [${l.level}] ${l.text}`).join('\n');
    if (!text) {
      hint('info', '没有可复制的内容');
      return;
    }
    try {
      await navigator.clipboard.writeText(text);
      hint('success', '已复制到剪贴板');
    } catch (e) {
      hint('error', `复制失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }

  async function clearLogs() {
    confirmClear = false;
    const r = await call(CMD.clearLogs);
    if (r.code === 200) {
      hint('success', '日志已清空');
      lines = [];
      await load();
    } else {
      hint('error', r.msg);
    }
  }

  function levelClass(level: string): string {
    const l = level.toUpperCase();
    if (l.includes('ERROR') || l.includes('FATAL')) return 'err';
    if (l.includes('WARN')) return 'warn';
    return '';
  }

</script>

<div class="pcl-pane">
  <nav class="log-tabs" use:slideSelection use:arrowFocus={'horizontal'} aria-label="日志分类">
    {#each TABS as t (t.k)}
      <button type="button" title={t.d} class="log-tab" class:active={tab === t.k}
        aria-pressed={tab === t.k} onclick={() => changeTab(t.k)}>
        <NavIcon name={t.icon} size={16} />{t.t}
      </button>
    {/each}
  </nav>

  <section class="card log-card" aria-label={TABS.find(t => t.k === tab)?.t}
    use:navigatePane={[TABS.findIndex(t => t.k === tab), 0]}>
    <div class="toolbar">
      {#if tab === 'game' || tab === 'crash'}
        <select class="select version" aria-label="查看版本" value={viewVersion || target}
          onchange={(e) => changeVersion(e.currentTarget.value)}>
          {#if $versions.length === 0}<option value="">未安装版本</option>{/if}
          {#each $versions as v (v.name)}<option value={v.name}>{v.name}</option>{/each}
        </select>
      {/if}
      {#if tab !== 'crash'}
        <label class="check"><input type="checkbox" role="switch" use:slideSwitch bind:checked={autoRefresh} />自动刷新</label>
        <label class="check"><input type="checkbox" role="switch" use:slideSwitch bind:checked={autoScroll} />自动滚动</label>
        <span class="label">{lines.length} 行</span>
      {/if}
      <div class="log-actions">
        {#if tab === 'game' || tab === 'crash'}
          <button use:glassButton class="btn btn-secondary btn-sm" onclick={analyze} aria-haspopup="dialog"
            disabled={loading || !!error || (tab === 'crash' ? !crashText.trim() : !lines.length || (lines.length === 1 && lines[0].text.startsWith('暂无日志内容（')))}>
            分析崩溃
          </button>
        {/if}
        <button use:glassButton class="btn-icon" title="刷新" aria-label="刷新" onclick={() => load()} disabled={loading}>
          <NavIcon name="refresh" size={16} />
        </button>
        <button use:glassButton class="btn-icon" title="复制" aria-label="复制" onclick={copy}>
          <NavIcon name="copy" size={16} />
        </button>
        {#if tab === 'launcher' || tab === 'network'}
          <button class="btn-icon clear" title="清空日志" aria-label="清空日志" onclick={() => (confirmClear = true)}>
            <NavIcon name="delete" size={16} />
          </button>
        {/if}
      </div>
    </div>

    {#if tab !== 'crash'}
      {#if loading && lines.length === 0}
        <LoadingSpinner text="读取日志…" />
      {:else if error}
        <div class="empty-state">
          <div class="error-text" role="alert">{error}</div>
          <button use:glassButton class="btn btn-secondary" onclick={() => load()}>重试</button>
        </div>
      {:else if !lines.length}
        <div class="empty-state" role="status">当前没有日志记录</div>
      {:else}
        <div class="log-box" bind:this={logBox} role="region" aria-label="日志内容">
          {#each lines as line, i (i)}
            <div class="log-line {levelClass(line.level)}">
              <span class="time">{line.time}</span>
              <span class="level">{line.level}</span>
              <span class="text">{line.text}</span>
            </div>
          {/each}
        </div>
      {/if}
    {:else if !target}
      <div class="empty-state">请先安装并选择一个版本。</div>
    {:else if loading}
      <LoadingSpinner text="读取崩溃报告…" />
    {:else if error}
      <div class="empty-state">
        <div class="error-text" role="alert">{error}</div>
        <button use:glassButton class="btn btn-secondary" onclick={() => load()}>重试</button>
      </div>
    {:else if crashReports.length === 0}
      <div class="empty-state">
        <div class="empty-icon"><NavIcon name="check" size={28} /></div>
        <div>该版本暂无崩溃报告</div>
        <button use:glassButton class="btn btn-secondary" onclick={openGameLog}>查看游戏日志</button>
      </div>
    {:else}
      <div class="toolbar">
        <select class="select grow" aria-label="崩溃报告" value={selectedCrash}
          onchange={(e) => { selectedCrash = e.currentTarget.value; crashText = ''; readCrash(); }}>
          {#each crashReports as p (p)}<option value={p}>{p.split(/[\\/]/).pop()}</option>{/each}
        </select>
      </div>
      <pre class="crash-box" role="region" aria-label="崩溃报告内容">{crashText}</pre>
    {/if}
  </section>
</div>

<Modal open={analysisOpen} title="崩溃分析" width={600} onClose={() => (analysisOpen = false)}>
  <div class="analysis-source">{analyzedSource}</div>
  <p class="analysis-note">仅在本机检查当前显示的 {analyzedRows} 行，每行最多检查前 8192 个字符。行号从当前片段的开头算起。</p>
  {#if findings.length}
    <p class="analysis-summary">找到 {findings.length} 类错误线索。建议每次只调整一项，再启动游戏验证。</p>
    {#each findings as finding (finding.title)}
      <section class="finding">
        <h3>{finding.title}</h3>
        <p>{finding.advice}</p>
        <div class="evidence">
          <span>第 {finding.row} 行</span>
          <code>{finding.excerpt}</code>
        </div>
      </section>
    {/each}
  {:else}
    <p class="analysis-summary">当前片段没有足够线索确定原因。</p>
    <p class="analysis-note">
      {#if tab === 'crash'}
        长报告只显示最后 300 行。可对照同一版本、同一时间的游戏日志，查看最早的 ERROR 或 Caused by。
      {:else}
        游戏日志只显示最近 1200 行。可查看同一版本的崩溃报告，或在完整日志中查找最早的 ERROR 和 Caused by。
      {/if}
    </p>
  {/if}
  {#snippet footer()}
    {#if tab === 'crash'}
      <button use:glassButton class="btn btn-secondary" onclick={openGameLog}>查看游戏日志</button>
    {:else}
      <button use:glassButton class="btn btn-secondary" onclick={() => { analysisOpen = false; changeTab('crash'); }}>查看崩溃报告</button>
    {/if}
    <button use:glassButton={'tinted'} class="btn btn-primary" onclick={() => (analysisOpen = false)}>完成</button>
  {/snippet}
</Modal>

<Confirm open={confirmClear} title="清空日志？"
  description="将永久删除启动器和游戏日志目录中的所有 .log 文件，包括网络日志。"
  confirmLabel="清空日志"
  onCancel={() => (confirmClear = false)} onConfirm={clearLogs} />

<style>
  .log-tabs { display: flex; gap: 5px; flex-wrap: wrap; }
  .log-tab {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 32px;
    padding: 0 12px;
    border-radius: 6px;
    font-size: var(--fs-body);
    color: var(--text);
  }
  .log-tab:hover, .log-tab.active { color: var(--primary); background: var(--content-solid); }
  .log-tab.active { box-shadow: var(--shadow-1); font-weight: 600; }
  .log-card {
    font-variant-numeric: tabular-nums;
    flex: 1;
    min-height: 220px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .toolbar { display: flex; align-items: center; gap: 16px; flex-wrap: wrap; padding: var(--space-md) var(--panel-pad); }
  .toolbar + .toolbar { padding-top: 0; }
  .version { width: 160px; max-width: 100%; }
  .check { display: flex; align-items: center; gap: 5px; font-size: var(--fs-label); }
  .label { font-size: var(--fs-caption); color: var(--text-dim); }
  .log-actions { display: flex; align-items: center; gap: var(--space-sm); margin-left: auto; }
  .analysis-source { color: var(--text); font-weight: 600; }
  .analysis-note { font-size: var(--fs-label); line-height: var(--lh-body); color: var(--muted); margin: 4px 0; }
  .analysis-summary { margin: var(--space-md) 0 0; }
  .finding { margin-top: var(--space-lg); }
  .finding h3 { font-size: var(--fs-heading); line-height: var(--lh-heading); margin: 0; }
  .finding p { margin: var(--space-sm) 0; }
  .evidence {
    padding: var(--space-sm) var(--space-md);
    font-size: var(--fs-label);
    background: var(--content-solid);
    color: var(--muted);
    border: 1px solid var(--border);
    border-radius: var(--radius-sm);
  }
  .evidence code { display: block; color: var(--text); white-space: pre-wrap; overflow-wrap: anywhere; }
  .clear:hover { color: var(--err); }
  .log-box, .crash-box {
    flex: 1;
    min-height: 0;
    overflow: auto;
    border-top: 1px solid var(--border);
    padding: var(--space-md) var(--panel-pad);
    margin: 0;
    font-family: Consolas, "Cascadia Mono", monospace;
    font-size: var(--fs-label);
    line-height: 1.65;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .log-box:focus-visible, .crash-box:focus-visible { outline: 2px solid var(--focus); outline-offset: -2px; }
  .log-line { display: flex; gap: var(--space-md); padding-block: 2px; line-height: var(--lh-body); }
  .time { color: var(--text-dim); flex: 0 0 auto; }
  .level { flex: 0 0 52px; color: var(--primary); }
  .text { flex: 1; }
  .log-line.warn .level, .log-line.warn .text { color: var(--warn); }
  .log-line.err .level, .log-line.err .text, .error-text { color: var(--err); }
  .empty-state {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 9px;
    color: var(--text-dim);
    font-size: var(--fs-body);
  }
  .empty-icon { color: var(--ok); }
</style>
