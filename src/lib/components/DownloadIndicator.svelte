<script lang="ts">
  import { onMount, onDestroy, tick } from 'svelte';
  import { call, CMD, fmtSize, onEvent } from '$lib/api';
  import { surface } from '$lib/motion';
  import NavIcon from './NavIcon.svelte';
  import type { ProgressPayload } from '$lib/types';

  interface DownloadItem {
    stage: string;
    label: string;
    done: number;
    total: number;
    name: string;
    percent: number;
    status: 'active' | 'done' | 'error';
  }

  const LABELS: Record<string, string> = {
    'pack-files': '整合包文件清单',
    meta: '版本元数据',
    client: '客户端 jar',
    library: '依赖库',
    'loader-lib': '加载器依赖',
    'asset-index': '资源索引',
    asset: '游戏资源',
    'asset-verify': '资源校验',
    'library-verify': '依赖校验',
    verify: '完整性校验',
    loader: '加载器',
    java: 'Java 运行时',
    mod: 'Mod',
    modpack: '整合包',
    'installer-lib': '安装器依赖'
  };

  interface Transfer {
    id: string;
    stage: string;
    done: number;
    total: number;
    completedBytes: number;
    totalBytes: number;
    speed: number;
    sources: string[];
    concurrency: number;
    external: boolean;
    status: 'active' | 'paused' | 'cancelled';
  }
  type TransferEvent = Transfer | { id: string; status: 'finished' };
  let transfers = $state<Transfer[]>([]);
  let error = $state(false);
  let items = $state<DownloadItem[]>([]);
  async function control(id:string,action:string) {
    const r = await call(CMD.controlDownload,{id,action});
    if (r.code !== 200) message = r.msg;
  }
  function finish() {
    if (!active || transfers.length) return;
    active = false;
    message = '下载完成';
    items = items.map(x => ({...x,status:'done'}));
    if (hideTimer) clearTimeout(hideTimer);
    hideTimer = setTimeout(() => { if (!open && !active) visible = false; },6000);
  }
  let open = $state(false);
  const panelId = $props.id();
  let trigger = $state<HTMLButtonElement>();
  let collapse = $state<HTMLButtonElement>();
  let active = $state(false);
  let visible = $state(false);
  let message = $state('');
  let hideTimer: ReturnType<typeof setTimeout> | null = null;
  let unlisten: Array<() => void> = [];

  const current = $derived(items[items.length - 1] ?? null);
  const failed = $derived(!active && (error || current?.status === 'error'));
  const history = $derived(items.filter(item => !transfers.some(t => t.stage === item.stage)).reverse());
  // A batch with an unknown size cannot be added to a byte-weighted total.
  const bySize = $derived(transfers.length > 0 && transfers.every(t => t.totalBytes > 0));
  const activePercent = $derived.by(() => {
    if (!transfers.length) return current?.percent ?? 0;
    const completed = transfers.reduce((n, t) => n + (bySize ? t.completedBytes : t.done), 0);
    const total = transfers.reduce((n, t) => n + (bySize ? t.totalBytes : t.total), 0);
    return percentOf(completed, total);
  });
  const progressLabel = $derived(!transfers.length && !current ? '准备中…' : `${bySize ? '按大小' : '按文件数'} · ${activePercent}%`);

  function percentOf(done: number, total: number) {
    return total > 0 ? Math.floor(clampPercent(100 * done / total)) : 0;
  }

  function remainingTime(task: Transfer) {
    const remaining = task.totalBytes - task.completedBytes;
    if (task.status !== 'active' || !(task.speed > 0) || !(remaining > 0)) return '';
    const seconds = Math.ceil(remaining / task.speed);
    if (seconds < 60) return `约剩 ${seconds} 秒`;
    if (seconds < 3600) return `约剩 ${Math.ceil(seconds / 60)} 分钟`;
    return `约剩 ${(seconds / 3600).toFixed(1)} 小时`;
  }

  function latestFile(task: Transfer) {
    // The legacy file-completion event carries a stage, not a batch id.
    if (!task.done || transfers.some(t => t.id !== task.id && t.stage === task.stage)) return '';
    return items.find(i => i.stage === task.stage && i.total === task.total)?.name;
  }

  function clampPercent(percent: number) {
    return Number.isFinite(percent) ? Math.max(0, Math.min(percent, 100)) : 0;
  }

  function closePanel() {
    open = false;
    trigger?.focus({ preventScroll: true });
  }

  async function togglePanel(event: MouseEvent) {
    if (open) return closePanel();
    open = true;
    if (event.detail === 0) {
      await tick();
      if (open) collapse?.focus({ preventScroll: true });
    }
  }

  function onKeyDown(event: KeyboardEvent) {
    if (!open || event.key !== 'Escape' || event.isComposing || event.defaultPrevented) return;
    if (document.querySelector('[aria-modal="true"]')) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    closePanel();
  }

  function onApiError(e: Event) {
    if (!active) return;
    const msg = (e as CustomEvent<string>).detail || '下载失败';
    active = transfers.length > 0;
    error = true;
    message = msg;
    items = items.map((x, i) =>
      i === items.length - 1 ? { ...x, status: 'error' as const } : x
    );
  }

  onMount(async () => {
    window.addEventListener('pcc-download-error', onApiError);
    window.addEventListener('pcc-download-finished', finish);
    unlisten.push(await onEvent<TransferEvent>('transfer-status', (t) => {
      if (t.status === 'finished') {
        transfers = transfers.filter(job => job.id !== t.id);
        return;
      }
      if (hideTimer) clearTimeout(hideTimer);
      if (!active) {
        items = [];
        message = '';
      }
      active = visible = true;
      error = false;
      // Retain order so a speed update cannot move the pause button under the pointer.
      const index = transfers.findIndex(job => job.id === t.id);
      if (index < 0) transfers.push(t);
      else transfers[index] = t;
    }));
    unlisten.push(
      await onEvent<ProgressPayload>('download-progress', (p) => {
        if (hideTimer) {
          clearTimeout(hideTimer);
          hideTimer = null;
        }
        visible = true;
        active = true;
        const label = LABELS[p.stage] ?? p.stage;
        const percent = percentOf(p.done, p.total);
        const idx = items.findIndex((x) => x.stage === p.stage);
        const next: DownloadItem = {
          stage: p.stage,
          label,
          done: p.done,
          total: p.total,
          name: p.name,
          percent,
          status: 'active'
        };
        if (idx >= 0) {
          items = [...items.filter((_,i) => i !== idx), next];
        } else {
          items = [...items.slice(-11), next];
        }
      })
    );
    unlisten.push(
      await onEvent<{ stage: string; msg: string }>('download-state', (p) => {
        message = p.msg || '';
        visible = true;
        if (p.stage !== 'done' && p.stage !== 'error') {
          if (hideTimer) clearTimeout(hideTimer);
          if (!active) items = [];
          error = false;
          active = true;
        }
        if (p.stage === 'done') {
          if (transfers.length) return;
          error = false;
          active = false;
          items = items.map((x) => ({ ...x, status: x.status === 'error' ? 'error' : 'done' }));
          if (hideTimer) clearTimeout(hideTimer);
          hideTimer = setTimeout(() => {
            if (!open) visible = false;
          }, 6000);
        } else if (p.stage === 'error') {
          active = transfers.length > 0;
          error = true;
          items = items.map((x,i) => ({ ...x, status: i === items.length - 1 ? 'error' : 'done' }));
        }
      })
    );
  });

  onDestroy(() => {
    unlisten.forEach((u) => u());
    if (typeof window !== 'undefined') {
      window.removeEventListener('pcc-download-error', onApiError);
      window.removeEventListener('pcc-download-finished', finish);
    }
    if (hideTimer) clearTimeout(hideTimer);
  });

  function clearAll() {
    items = [];
    error = false;
    active = false;
    visible = false;
    open = false;
    message = '';
  }

  function formatCount(it: DownloadItem): string {
    if (it.total <= 0) return '准备中…';
    return `${it.done}/${it.total}`;
  }
</script>

<svelte:window onkeydowncapture={onKeyDown} />

{#if visible}
  <div class="download-dock" class:failed>
    {#if open}
      <section id={panelId} class="panel floating-surface" aria-label="下载任务" transition:surface={'dock'}>
        <div class="panel-head">
          <div>
            <div class="panel-title">下载任务</div>
            <div class="panel-sub">
              {#if !active}{failed ? '下载失败' : '最近完成的下载'}
              {:else}
                {#if transfers.length > 1}{transfers.length} 批 · {/if}{progressLabel}
              {/if}
            </div>
          </div>
          <button class="btn-icon" type="button" bind:this={collapse} onclick={closePanel} aria-label="收起">
            <NavIcon name="close" size={13} />
          </button>
        </div>

        {#if message}<div class="state-msg" role={failed ? 'alert' : 'status'}>{message}</div>{/if}

        <div class="item-list">
          {#each transfers as task (task.id)}
            {@const label = LABELS[task.stage] ?? task.stage}
            {@const known = task.totalBytes > 0}
            {@const count = `${task.done} / ${task.total} 个文件`}
            {@const ratio = known ? `${fmtSize(task.completedBytes)} / ${fmtSize(task.totalBytes)}` : count}
            {@const percent = known ? percentOf(task.completedBytes, task.totalBytes) : percentOf(task.done, task.total)}
            {@const eta = remainingTime(task)}
            {@const name = latestFile(task)}
            <div class="transfer" role="group" aria-label={label}>
              <div class="task-head">
                <b>{label}</b>
                <span class="speed" title={task.status === 'active' && task.speed > 0 ? '最近 3 秒的平均下载速度' : undefined}>
                  {#if task.status === 'cancelled'}正在取消…
                  {:else if task.status === 'paused'}已暂停
                  {:else if known && task.completedBytes >= task.totalBytes}正在处理…
                  {:else if task.speed > 0}{fmtSize(task.speed)}/s
                  {:else}等待数据…{/if}
                </span>
              </div>
              <div class="task-head transfer-info">
                <span>{ratio}</span>
                <span>{percent}%</span>
              </div>
              <div class="track" role="progressbar" aria-label={label}
                aria-valuenow={percent} aria-valuetext={`${percent}%，${ratio}`}>
                <span class="bar" style:transform={`scaleX(${percent / 100})`}></span>
              </div>
              <div class="transfer-info">
                {#if known}{count} · {:else if task.completedBytes > 0}已处理 {fmtSize(task.completedBytes)} · {/if}
                并发上限 {task.concurrency}{eta ? ` · ${eta}` : ''}
              </div>
              {#if name}<div class="transfer-info truncate" title={name}>最近完成 · {name}</div>{/if}
              {#if task.sources.length}
                <div class="transfer-info sources">{task.external && task.sources.length > 1 ? '可用下载源' : '下载源'} · {task.sources.join('、')}</div>
              {/if}
              {#if task.external}
                <div class="transfer-info">暂停后，aria2 会完成正在下载的文件。取消会停止本批下载。</div>
              {/if}
              {#if task.status !== 'cancelled'}
                <div class="controls">
                  <button class="btn btn-secondary btn-sm" type="button" onclick={() => control(task.id, task.status === 'paused' ? 'resume' : 'pause')}>{task.status === 'paused' ? '继续' : '暂停'}</button>
                  <button class="btn btn-text" type="button" onclick={() => control(task.id, 'cancel')}>取消本批下载</button>
                </div>
              {/if}
            </div>
          {/each}
          {#if !history.length && !transfers.length && !message}<div class="empty">暂无下载任务</div>{/if}
          {#each history as it (it.stage)}
            <div class="task" class:done={it.status === 'done'} class:error={it.status === 'error'}>
              <div class="task-head">
                <span class="task-label">
                  <NavIcon name={it.status === 'done' ? 'check' : it.status === 'error' ? 'stop' : 'download'} size={14} />
                  {it.label}
                </span>
                <span class="task-count">{formatCount(it)}</span>
              </div>
              <div class="task-name truncate" title={it.name}>{it.name || '等待文件…'}</div>
              <div class="track" role="progressbar" aria-label={it.label}
                aria-valuenow={it.total > 0 ? it.percent : undefined}>
                <span class="bar" style:transform={`scaleX(${it.percent / 100})`}></span>
              </div>
            </div>
          {/each}
        </div>
        {#if !active}
          <button class="btn btn-text clear" type="button" onclick={clearAll}>清空记录</button>
        {/if}
      </section>
    {/if}

    <button
      class="dock-btn"
      type="button"
      bind:this={trigger}
      onclick={togglePanel}
      title={active ? `下载任务 · ${progressLabel}` : '下载任务'}
      aria-label={(open ? '收起下载进度' : '打开下载进度') + (active ? `，${progressLabel}` : '')}
      aria-expanded={open}
      aria-controls={open ? panelId : undefined}
    >
      {#if active}
        <span class="dock-track" aria-hidden="true">
          <span class="dock-progress" style:transform={`scaleY(${activePercent / 100})`}></span>
        </span>
      {/if}
      <NavIcon name="downloads" size={active ? 15 : 18} />
      {#if active}<span class="dock-pct">{activePercent}%</span>{/if}
      {#if transfers.length > 1 || (!active && items.length > 1)}
        <span class="dock-badge">{transfers.length || items.length}</span>
      {/if}
    </button>
  </div>
{/if}

<style>
  .transfer { --task-color: var(--primary); padding: var(--space-md); font-variant-numeric: tabular-nums; font-size: var(--fs-label); }
  .transfer + .transfer { border-top: 1px solid var(--border); }
  .transfer .track { height: 5px; margin-block: var(--space-sm); border-radius: var(--radius-sm); }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-sm); margin-top: var(--space-sm); }
  .transfer-info { font-size: var(--fs-caption); color: var(--muted); line-height: var(--lh-caption); margin-top: var(--space-xs); }
  .sources { overflow-wrap: anywhere; user-select: text; }
  .speed { color: var(--primary); font-weight: 600; }
  .download-dock {
    --dock-size: 40px;
    --dock-gap: 12px;
    position: fixed;
    right: 15px;
    bottom: 15px;
    z-index: 8500;
    display: flex;
    align-items: flex-end;
    gap: var(--dock-gap);
    font-variant-numeric: tabular-nums;
    pointer-events: none;
  }
  :global(.app-root:has(.detail-footer, .download-pane.configuring)) .download-dock { bottom: 90px; }
  .dock-btn {
    pointer-events: auto;
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 1px;
    width: var(--dock-size);
    height: var(--dock-size);
    border-radius: 50%;
    background: var(--action);
    color: var(--on-action);
    box-shadow: var(--shadow-2);
  }
  .dock-btn::after { content: ''; position: absolute; inset: -10px; border-radius: 50%; }
  .dock-btn:focus-visible { outline-color: currentColor; outline-offset: -4px; }
  @media (hover: hover) and (prefers-reduced-motion: no-preference) {
    .dock-btn:hover:not(:active) { transform: scale(1.04); }
  }
  .failed .dock-btn { background: var(--hint-error); }
  /* 固定外圆，仅缩放内部填充，保留圆外的任务数量徽标。 */
  .dock-track {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    overflow: hidden;
    pointer-events: none;
  }
  .dock-progress {
    display: block;
    height: 100%;
    background: color-mix(in srgb, currentColor 16%, transparent);
    transform-origin: center bottom;
    transition: transform var(--dur-fast) var(--ease-out);
  }
  .dock-pct { font-size: 10px; line-height: 12px; }
  .dock-badge {
    position: absolute;
    top: -4px;
    right: -4px;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 9px;
    background: var(--content-solid);
    box-shadow: var(--shadow-1);
    color: var(--primary);
    font-size: 10px;
    line-height: 16px;
  }
  .panel {
    width: clamp(360px, 26em, 480px);
    max-width: calc(100vw - 85px);
    max-height: min(68vh, 520px);
    transform-origin: calc(100% + var(--dock-gap) + var(--dock-size) / 2) calc(100% - var(--dock-size) / 2);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .panel:not([inert]) { pointer-events: auto; }
  .panel-head { display: flex; align-items: center; justify-content: space-between; padding: var(--space-md) var(--panel-pad); border-bottom: 1px solid var(--divider); }
  .panel-title { font-size: var(--fs-heading); font-weight: 600; line-height: var(--lh-heading); letter-spacing: var(--tracking-title); }
  .panel-sub { margin-top: 3px; font-size: var(--fs-caption); color: var(--muted); }
  .state-msg {
    flex: none;
    max-height: 100px;
    overflow: auto;
    padding: 8px 18px;
    background: var(--bg);
    font-size: var(--fs-label);
    line-height: var(--lh-body);
    color: var(--primary);
    overflow-wrap: anywhere;
    user-select: text;
  }
  .failed .state-msg { color: var(--err); }
  .item-list { min-height: 0; overflow: auto; overscroll-behavior: contain; padding: 4px 10px; }
  .task { padding: 9px; border-radius: var(--radius-sm); --task-color: var(--primary); }
  .task:hover { background: var(--bg); }
  .task.done { --task-color: var(--ok); }
  .task.error { --task-color: var(--err); }
  .task-head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-xs) var(--space-sm); overflow-wrap: anywhere; }
  .task-label { display: flex; align-items: center; gap: 8px; font-size: var(--fs-body); color: var(--task-color); }
  .task-count { font-size: var(--fs-caption); color: var(--muted); }
  .task-name { font-size: var(--fs-caption); color: var(--muted); margin: 4px 0 7px 22px; }
  .track { height: 2px; background: var(--border); overflow: hidden; }
  .bar {
    display: block;
    height: 100%;
    background: var(--task-color);
    transform-origin: left center;
    transition: transform var(--dur-fast) var(--ease-out);
  }
  .empty { padding: 26px; text-align: center; color: var(--text-dim); font-size: var(--fs-label); }
  .clear { align-self: flex-end; margin: 0 12px 10px 0; }
</style>
