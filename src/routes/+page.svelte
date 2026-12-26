<script lang="ts">
  import { glass, glassButton } from '$lib/stores/glass';
  import type { ToolsProps } from '$lib/glass';
  import Confirm from '$lib/components/Confirm.svelte';
  import VersionIcon from '$lib/components/VersionIcon.svelte';
  import { versionSubtitle } from '$lib/version-utils';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { selection as slideSelection } from '$lib/selection';
  import { importPack } from '$lib/modpacks';
  import GameUpdateNotice from '$lib/components/GameUpdateNotice.svelte';
  import HomeNotice from '$lib/components/HomeNotice.svelte';
  import SmallAction from '$lib/components/SmallAction.svelte';
  import { home } from '$lib/stores/home';
  import { area, blocks, type Grid } from '$lib/home-grid';
  import { foldLayout } from '$lib/motion';
  import { onMount, onDestroy, tick } from 'svelte';
  import { goto } from '$app/navigation';
  import { get } from 'svelte/store';
  import { hintErrorLog } from '$lib/stores/hint';
  import { refreshVersions, selectVersion } from '$lib/version-selection';
  import ProgressBar from '$lib/components/ProgressBar.svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import MicrosoftLogin from '$lib/components/MicrosoftLogin.svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import AccountAvatar from '$lib/components/AccountAvatar.svelte';
  import VersionList from '$lib/components/VersionList.svelte';
  import VersionIconPicker from '$lib/components/VersionIconPicker.svelte';
  import { call, CMD, onEvent } from '$lib/api';
  import type { Account, GameState, LocalVersion } from '$lib/types';
  import {
    settings,
    versions,
    currentVersion,
    currentAccount,
    gameState,
    hint,
    accounts,
    progressHint,
    finishProgressHint
  } from '$lib/stores/app';

  const libraryTools: ToolsProps = {
    label: '版本库操作',
    items: [
      { id: 'modpack', label: '下载整合包', icon: 'modpack' },
      { id: 'import', label: '导入', icon: 'folder' }
    ],
    onAction(id) {
      if (id === 'modpack') void goto('/download?tab=modpack');
      if (id === 'import') void importPack();
    }
  };
  function glassTools(node: HTMLElement) {
    return $glass?.mountTools(node, libraryTools);
  }

  const versionTools: ToolsProps = {
    label: '版本操作',
    size: 'sm',
    items: [
      { id: 'choose', label: '版本选择', icon: 'version', slot: 'side3' },
      { id: 'settings', label: '版本设置', icon: 'settings', slot: 'side4' }
    ],
    onAction(id) { void goto(id === 'choose' ? '/version-manage' : '/version-setup'); }
  };
  function glassVersionTools(node: HTMLElement) {
    return $glass?.mountTools(node, versionTools);
  }
  const launchOnRight = $derived($home.layout.side === 'right');
  const homeColumns = $derived(launchOnRight ? ['library', 'launch'] : ['launch', 'library']);
  const grid = $derived($home.layout.blocks);
  function readingOrder(layout: Grid) {
    return [...blocks].sort((a, b) => layout[a].y - layout[b].y || layout[a].x - layout[b].x);
  }

  const initialAccount = get(currentAccount);
  let loginKind = $state(initialAccount?.kind === 'microsoft' ? 'microsoft' : 'offline');
  const offlineAccounts = $derived($accounts.accounts.filter((a) => a.kind === 'offline'));
  let playerName = $state(initialAccount?.kind === 'offline' ? initialAccount.name :
    get(accounts).accounts.find((a) => a.kind === 'offline')?.name ?? '');
  const profile = $derived(loginKind === 'offline'
    ? offlineAccounts.find((a) => a.name.toLowerCase() === playerName.trim().toLowerCase())
    : $currentAccount?.kind === 'microsoft' ? $currentAccount : $accounts.accounts.find((a) => a.kind === 'microsoft'));

  const visibleVersions = $derived($versions.filter(v => !v.profile?.hidden));
  const versionCount = $derived(visibleVersions.length);
  const phases = {
    profile: '检查登录方式', files: '检查游戏文件', java: '准备 Java',
    options: '配置启动参数', starting: '启动游戏进程'
  };
  const fileStages: Record<string, string> = {
    client: '下载游戏客户端', 'library-verify': '补齐依赖库',
    'asset-index': '下载资源索引', 'asset-verify': '补齐游戏资源', java: '下载 Java'
  };
  interface LaunchProgress {
    id: string; version: string; phase: keyof typeof phases | 'finished';
    stage: string; done: number; total: number; cancelling: boolean;
  }
  let pendingVersion = $state('');
  let attempt = $state<LaunchProgress | null>(null);
  let cancellingId = $state('');
  let launchButton = $state<HTMLButtonElement>();
  let cancelButton = $state<HTMLButtonElement>();
  let progressRevision = 0;
  const busy = $derived(!!pendingVersion || !!attempt);
  const cancelling = $derived(!!attempt && (attempt.cancelling || attempt.id === cancellingId));
  const phase = $derived(attempt && attempt.phase !== 'finished' ? attempt.phase : 'profile');
  const step = $derived(Object.keys(phases).indexOf(phase) + 1);
  const steps = Object.keys(phases).length;
  const phaseLabel = $derived(attempt?.stage ? (fileStages[attempt.stage] ?? phases[phase]) : phases[phase]);
  let repairing = $state(false);
  let confirmStop = $state(false);
  let support = $state<'author'|'game'|null>(null);
  let launches = $state(0);
  const authorMilestones = [10,20,40,60,80,100,120,150,200,250,300,350,400,500,600,700,800,900,1000,1200,1400,1600,1800,2000];
  const gameMilestones = [3,8,15,30,50,70,90,110,130,180,220,280,330,380,450,550,660,750,880,950,1100,1300,1500,1700,1900];
  function afterLaunch() {
    try {
      launches = (Number(localStorage.getItem('xml.launches')) || 0) + 1;
      localStorage.setItem('xml.launches',String(launches));
      if (loginKind==='microsoft' || $accounts.accounts.some(a=>a.kind==='microsoft')) localStorage.setItem('xml.licensed','yes');
      if (authorMilestones.includes(launches)) support='author';
      if (loginKind!=='microsoft' && gameMilestones.includes(launches) && !localStorage.getItem('xml.licensed')) support='game';
    } catch { /* Local preferences are optional. */ }
  }
  async function supportLink() {
    const url = support==='game'
      ? 'https://www.xbox.com/zh-cn/games/store/minecraft-java-bedrock-edition-for-pc/9nxp44l49shj'
      : 'https://meloong.com/afd/a/LTCat';
    support=null;
    try { await openUrl(url); } catch {hint('error','无法打开外部链接，请检查默认浏览器');}
  }
  let iconTarget = $state<LocalVersion | null>(null);
  let unlisten: Array<() => void> = [];

  const selectedObj = $derived(visibleVersions.find((v) => v.name === $currentVersion) ?? visibleVersions[0] ?? null);
  const selected = $derived(selectedObj?.name ?? '');
  $effect(() => {
    if (selected && selected !== $currentVersion && $versions.some(v => v.name === $currentVersion && v.profile?.hidden)) {
      void selectVersion(selected);
    }
  });
  const installing = $derived(selectedObj?.installing ?? false);
  const running = $derived($gameState.running);

  let disposed = false;
  function applyProgress(p: LaunchProgress) {
    progressRevision++;
    if (p.phase !== 'finished') {
      attempt = p;
    } else if (attempt?.id === p.id) {
      attempt = null;
      cancellingId = '';
      void pollState();
    }
  }
  async function subscribe() {
    const listeners = await Promise.all([
      onEvent<LaunchProgress>('launch-progress', applyProgress),
      onEvent<{ level: string; text: string }>('game-log', (p) => {
        if (p.level === 'ERROR') hintErrorLog(p.text);
      }),
      onEvent<{ code: number; crashed: boolean; crashReport?: string }>('game-exit', (event) => {
        if (event.crashed) {
          hint('error', event.crashReport ? '游戏崩溃，可在日志页查看崩溃报告' : '游戏异常退出');
        } else {
          hint('success', '游戏已退出');
        }
        pollState();
      })
    ]);
    if (disposed) {
      listeners.forEach((off) => off());
      return;
    }
    unlisten.push(...listeners);
    // Return to the same launch after visiting Settings or Downloads. An
    // intervening event is newer than this snapshot and must always win.
    const revision = progressRevision;
    const r = await call<LaunchProgress>(CMD.getLaunchProgress);
    if (!disposed && revision === progressRevision && r.code === 200 && r.data?.id) applyProgress(r.data);
  }

  onMount(() => {
    void pollState();
    void subscribe().then(() => call<string>(CMD.requestedInstance)).then(r => {
      if (disposed) return;
      if (r.code >= 400) { hint('error', r.msg); return; }
      if (!r.data) return;
      const requested = visibleVersions.find(v => v.name === r.data);
      if (!requested) { hint('info', '此版本已隐藏或移除，请在版本选择中确认'); return; }
      if (!busy && !running) void selectAndLaunch(requested);
    });
    const timer = setInterval(pollState, 2500);
    unlisten.push(() => clearInterval(timer));
  });

  onDestroy(() => {
    disposed = true;
    for (const u of unlisten) u();
  });

  async function pollState() {
    const s = await call<GameState>(CMD.getGameState);
    if (s.code === 200 && s.data) gameState.set(s.data);
  }

  // 只有明确启动时才把新输入的离线名加入账号列表，切换选项卡不会修改账号。
  async function prepareAccount() {
    let target = profile;
    if (!target && loginKind === 'offline') {
      const name = playerName.trim();
      if (!name) {
        if (!$currentAccount) return true; // 保留后端默认的 Player
        hint('info', '请先输入游戏用户名');
        return false;
      }
      const added = await call<Account>(CMD.addOfflineAccount, { name });
      if (added.code !== 200 || !added.data) {
        hint('error', added.msg);
        return false;
      }
      target = added.data;
      accounts.set({ ...$accounts, accounts: [...$accounts.accounts, target] });
    }
    if (!target) {
      hint('info', '请先登录微软账号');
      return false;
    }
    if (target.id === $accounts.selected) return true;
    const result = await call(CMD.selectAccount, { id: target.id });
    if (result.code !== 200) {
      hint('error', result.msg);
      return false;
    }
    accounts.set({ ...$accounts, selected: target.id });
    if ($settings) settings.set({ ...$settings, selected_account: target.id });
    return true;
  }

  async function selectAndLaunch(v: LocalVersion) {
    if (busy || repairing) return;
    if (selected !== v.name) await selectVersion(v.name);
    await launch(v.name);
  }

  async function launch(versionName?: string) {
    if (busy || repairing) return;
    const name = versionName || selected;
    const target = $versions.find((v) => v.name === name);
    if (!name || !target) {
      hint('error', '请先选择或安装一个游戏版本');
      return;
    }
    if (target.profile?.login_mode && loginKind!==target.profile.login_mode) {
      loginKind=target.profile.login_mode;
      hint('info',loginKind==='microsoft'?'此版本要求正版登录，请选择微软账号后启动':'此版本要求离线登录，请确认用户名后启动');
      return;
    }
    if (target.installing) {
      hint('info', '该版本还在下载/安装中，完成后再启动');
      return;
    }
    if (running) {
      confirmStop = true;
      return;
    }
    pendingVersion = name;
    try {
      if (!(await prepareAccount())) return;
      const r = await call<GameState>(CMD.launchGame, { version: name });
      if (r.code === 200 && r.data) {
        gameState.set(r.data);
        afterLaunch();
        hint('success', '游戏已启动，等待主菜单加载…');
      } else if (r.code === 499) {
        hint('info', '已取消启动，已完成的下载会保留');
      } else {
        hint('error', `启动失败：${r.msg}`);
      }
    } finally {
      pendingVersion = '';
    }
  }

  async function cancelLaunch() {
    if (!attempt || cancelling || phase === 'starting') return;
    const id = attempt.id;
    cancellingId = id;
    const r = await call(CMD.cancelLaunch, { id });
    if (r.code !== 200 && attempt?.id === id) {
      cancellingId = '';
      hint(r.code === 409 ? 'info' : 'error', r.msg);
    }
  }

  // Preserve a keyboard user's place when the temporary control disappears.
  $effect.pre(() => {
    if (!attempt && cancelButton && document.activeElement === cancelButton) {
      void tick().then(() => launchButton?.focus({ preventScroll: true }));
    }
  });

  async function stopGame() {
    confirmStop = false;
    const r = await call(CMD.stopGame);
    if (r.code === 200) {
      hint('success', '已发送终止指令');
      await pollState();
    } else {
      hint('error', r.msg);
    }
  }

  async function repair() {
    if (!selected) return;
    repairing = true;
    const id = progressHint('正在校验主 jar、依赖库与资源文件…');
    try {
      const r = await call(CMD.repairVersion, { version: selected });
      if (r.code === 200) {
        finishProgressHint(id, 'success', '文件校验完成');
        await refreshVersions();
      } else {
        finishProgressHint(id, 'error', `校验失败：${r.msg}`);
      }
    } finally {
      repairing = false;
    }
  }

  async function openVersionFolder() {
    if (!selected) return;
    const r = await call(CMD.openVersionFolder, { version: selected, folder: 'mods' });
    if (r.code !== 200) hint('error', r.msg);
  }

</script>

{#snippet accountPanel()}
    <div class="login-kinds" use:slideSelection>
      <button class:chosen={loginKind === 'microsoft'} aria-pressed={loginKind === 'microsoft'}
        disabled={busy} onclick={() => (loginKind = 'microsoft')}>
        <NavIcon name="microsoft" size={16} />正版
      </button>
      <button class:chosen={loginKind === 'offline'} aria-pressed={loginKind === 'offline'}
        disabled={busy} onclick={() => (loginKind = 'offline')}>
        <NavIcon name="offline" size={14} />离线
      </button>
    </div>
    <div class="login" class:identity={!busy && (loginKind === 'offline' || !!profile)}>
      {#if busy}
        <div class="launching">
          <div class="stage" role="status" aria-atomic="true">
            <small>第 {step} / {steps} 步</small>
            <strong>{cancelling ? '正在取消启动…' : phaseLabel}</strong>
          </div>
          {#if attempt && attempt.total > 0}
            <ProgressBar percent={100 * attempt.done / attempt.total} label={`${attempt.done} / ${attempt.total} 个文件`} />
          {:else}
            <div class="steps" aria-hidden="true">
              {#each Object.keys(phases) as key, i (key)}
                <span class:complete={i + 1 < step} class:current={i + 1 === step}></span>
              {/each}
            </div>
          {/if}
          {#if attempt && phase !== 'starting'}
            <button use:glassButton class="btn btn-secondary" onclick={cancelLaunch} bind:this={cancelButton}
              aria-disabled={cancelling}>取消启动</button>
          {/if}
        </div>
      {:else if loginKind === 'microsoft' && !profile}
        <MicrosoftLogin compact />
      {:else}
        <button class="avatar" onclick={() => goto('/skin')} aria-label="皮肤与披风" title="皮肤与披风">
          <AccountAvatar account={profile ?? null} size={48} />
        </button>
        {#if loginKind === 'offline'}
          <input class="input player" aria-label="游戏用户名" placeholder="游戏用户名" list="players"
            bind:value={playerName} maxlength="16" spellcheck="false" autocomplete="off"
            onkeydown={(e) => { if (e.key === 'Enter' && !e.isComposing && selected) void launch(); }} />
          <datalist id="players">
            {#each offlineAccounts as user (user.id)}<option value={user.name}></option>{/each}
          </datalist>
        {:else}
          <div class="player-name truncate">{profile?.name}</div>
        {/if}
      {/if}
      {#if !busy}
        <button class="btn btn-text manage-account" onclick={() => goto('/settings?tab=account')}>
          <NavIcon name="account" size={13} />账号管理
        </button>
      {/if}
    </div>
{/snippet}

{#snippet launchPanel()}
    <div class="launch-actions">
      {#if selectedObj && !running}
        <div class="current">
          <span>当前版本</span>
          <div class="current-version">
            <VersionIcon loader={selectedObj.loader} kind={selectedObj.kind} icon={selectedObj.icon} size={32} />
            <div class="metadata">
              <strong class="truncate" title={selected}>{selected}</strong>
              <span title={versionSubtitle(selectedObj)}>{versionSubtitle(selectedObj)}</span>
            </div>
          </div>
        </div>
      {/if}
      {#if running}
        <button class="btn btn-danger launch" onclick={() => (confirmStop = true)}>
          终止游戏
          <span class="truncate">{$gameState.version} · PID {$gameState.pid}</span>
        </button>
      {:else if selectedObj}
        <button use:glassButton={'tinted'} class="btn btn-primary launch" bind:this={launchButton}
          disabled={repairing || (!busy && (installing || (loginKind === 'microsoft' && !profile)))}
          aria-disabled={busy}
          onclick={() => launch()} title={attempt?.version || pendingVersion || selected}>
          {busy ? cancelling ? '正在取消…' : '正在启动…' : installing ? '安装中…' : '启动游戏'}
          {#if busy}<span class="truncate">{attempt?.version || pendingVersion || selected}</span>{/if}
        </button>
      {:else}
        <button use:glassButton={'tinted'} class="btn btn-primary launch" onclick={() => goto('/download')}>
          下载游戏
          <span>{$versions.length ? '现有版本均已隐藏' : '尚未安装游戏版本'}</span>
        </button>
      {/if}
      {#if $glass && selectedObj}
        <div class="version-buttons" use:glassVersionTools></div>
      {:else if $glass}
        <SmallAction label="版本选择" icon="version" slot="side3" onclick={() => void goto('/version-manage')} />
      {:else}
        <div class="version-buttons">
          <button class="btn btn-secondary" onclick={() => goto('/version-manage')}>
            <span data-icon-slot="side3"></span>版本选择
          </button>
          {#if selectedObj}
            <button class="btn btn-secondary" onclick={() => goto('/version-setup')}>
              <span data-icon-slot="side4"></span>版本设置
            </button>
          {/if}
        </div>
      {/if}
    </div>
{/snippet}

{#snippet libraryPanel()}
  <section class="pcl-pane" aria-label="主页" style:grid-area={grid && area(grid.library)}>
    <header class="library-head" use:foldLayout={false}>
      <div>
        <h1>{versionCount ? '我的版本' : '开始游戏'}</h1>
        <p>{versionCount ? '单击选择版本，双击启动游戏' : '下载 Minecraft，或导入已有整合包。'}</p>
      </div>
      {#if $glass}
        <div class="library-tools" use:glassTools></div>
      {:else}
        <div class="library-tools">
          {#each libraryTools.items as item (item.id)}
            <button class="btn btn-secondary" onclick={() => libraryTools.onAction(item.id)}>
              <NavIcon name={item.icon} size={16} />{item.label}
            </button>
          {/each}
        </div>
      {/if}
      <GameUpdateNotice />
    </header>
    <HomeNotice />
    {#if !versionCount && $versions.length}
      <MyCard title="版本已隐藏"><button use:glassButton class="btn btn-secondary" onclick={() => goto('/version-manage')}>查看全部版本</button></MyCard>
    {:else if !versionCount}
      <MyCard title="安装第一个版本" padded={false}>
        <div class="first-steps">
          <button onclick={() => goto('/download')}><NavIcon name="download" />安装原版或加载器<span>Forge、NeoForge、Fabric、Quilt</span></button>
          <button onclick={() => goto('/settings?tab=launch')}><NavIcon name="folder" />选择游戏目录<span>使用已有的 .minecraft 文件夹</span></button>
        </div>
      </MyCard>
    {/if}
    {#if running}
      <MyCard title="游戏运行中">
        {#snippet actions()}<button class="btn btn-text" onclick={() => goto('/logs')}>查看日志</button>{/snippet}
        <div class="tip">{$gameState.version} · PID {$gameState.pid} · 启动于 {$gameState.started_at}</div>
      </MyCard>
    {/if}
    {#if versionCount}
      <VersionList
        versions={visibleVersions}
        selected={selected}
        onSelect={(v) => selectVersion(v.name)}
        onLaunch={selectAndLaunch}
        onChangeIcon={(v) => (iconTarget = v)}
        selectedTools={() => [
          { id: 'check', icon: 'check', label: '检查完整性', disabled: repairing || running || busy || installing, run: repair },
          { id: 'folder', icon: 'folder', label: '打开 Mod 文件夹', run: openVersionFolder }
        ]}
      />
    {/if}
  </section>
{/snippet}

{#if grid}
  <div class="pcl-split home-grid">
    {#each readingOrder(grid) as id (id)}
      {#if id === 'library'}
        {@render libraryPanel()}
      {:else}
        <aside class="pcl-sidebar launch-left" aria-label={id === 'account' ? '账号' : '启动区'}
          style:grid-area={area(grid[id])}>
          {#if id === 'account'}{@render accountPanel()}{:else}{@render launchPanel()}{/if}
        </aside>
      {/if}
    {/each}
  </div>
{:else}
  <div class="pcl-split" style:--launch-width={$home.layout.width === null ? undefined : $home.layout.width + '%'}>
    {#each homeColumns as column (column)}
      {#if column === 'launch'}
        <aside class="pcl-sidebar launch-left" class:launchOnRight aria-label="登录与启动">
          {@render accountPanel()}
          {@render launchPanel()}
        </aside>
      {:else}
        {@render libraryPanel()}
      {/if}
    {/each}
  </div>
{/if}

<VersionIconPicker version={iconTarget} onClose={() => (iconTarget = null)} onChanged={refreshVersions} />

<Confirm open={confirmStop} title="终止游戏？" description="强制终止游戏进程会丢失尚未保存的进度。"
  confirmLabel="确认终止" onCancel={() => (confirmStop = false)} onConfirm={stopGame} />

<Modal open={!!support} title={support==='author'?'支持 PCL 原作者':'支持 Minecraft 正版'} onClose={()=>support=null}>
  <p>你已经启动了 {launches} 次游戏。{support==='author'
    ? 'XML 由 PCL 独立改编。你可以通过爱发电支持原作者龙腾猫跃，帮助 PCL 继续更新。'
    : '如果你喜欢 Minecraft，可以前往官方商店购买正版，支持游戏开发。登录一次微软正版账号后将不再提示。'}</p>
  {#snippet footer()}
    <button use:glassButton class="btn btn-secondary" onclick={()=>support=null}>以后再说</button>
    <button use:glassButton={'tinted'} class="btn btn-primary" onclick={supportLink}>{support==='author'?'赞助龙腾猫跃':'前往官方商店'}</button>
  {/snippet}
</Modal>

<style>
  .launch-left {
    flex-basis: var(--launch-width, clamp(246px, 26vw, 310px));
    padding: var(--panel-pad);
    gap: var(--panel-pad);
    align-self: flex-start;
    container-type: inline-size;
    max-height: calc(100% - var(--space-pane) - 6px);
  }
  .launch-left.launchOnRight { margin-inline: 0 var(--space-pane); }
  .launch-left > * { flex-shrink: 0; }
  .home-grid {
    display: grid;
    grid-template-columns: repeat(12, minmax(0, 1fr));
    grid-template-rows: repeat(12, minmax(0, 1fr));
    padding: 6px var(--space-pane) var(--space-pane);
    gap: var(--section-gap);
  }
  .home-grid .launch-left {
    margin: 0;
    max-height: none;
    align-self: stretch;
    justify-content: safe center;
    padding: min(var(--panel-pad), 1.15vw);
  }
  .home-grid .current { border: 0; padding-top: 0; }
  .home-grid .pcl-pane { padding: var(--space-xs); }
  .home-grid .library-head { flex: none; }
  /* Leave the focus ring and glow visible without scrolling into the canvas padding. */
  :is(.version-buttons, .library-tools):has(:global([data-xml-glass])) {
    overflow: clip;
    overflow-clip-margin: var(--space-sm);
  }
  @media (max-width: 850px) {
    .home-grid { display: flex; flex-direction: column; overflow: auto; }
    .home-grid .launch-left, .home-grid .pcl-pane { flex: none; overflow: visible; }
  }
  @container (max-width: 250px) {
    .login-kinds button { padding-inline: var(--space-xs); gap: var(--space-xs); }
  }
  .current {
    display: grid;
    gap: var(--space-sm);
    border-top: 1px solid var(--divider);
    padding-block: var(--panel-pad) var(--space-xs);
  }
  .current > span, .metadata span { color: var(--muted); font-size: var(--fs-caption); }
  .current-version { display: flex; gap: var(--space-md); align-items: center; min-width: 0; }
  .metadata { display: grid; gap: 2px; min-width: 0; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; }
  .metadata strong { font-size: var(--fs-body); font-weight: 650; }
  .library-head { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-sm); padding-inline: 3px; }
  .library-head > div:first-child { flex: 1; min-width: 12em; }
  .library-tools { display: flex; gap: var(--space-sm); align-items: center; flex-wrap: wrap; }
  .library-tools .btn { min-height: max(40px, 2em); }
  h1 { margin: 0; font-size: var(--fs-title); letter-spacing: var(--tracking-title); line-height: var(--lh-title); }
  .library-head p { margin: 4px 0 0; color: var(--muted); font-size: var(--fs-label); }
  .first-steps { display: grid; padding: 0 8px 10px; }
  .first-steps button { display: flex; align-items: center; gap: 12px; padding: 16px 10px; border-radius: var(--radius-sm); flex-wrap: wrap; }
  .first-steps button:hover { background: var(--pcl-hover); }
  .first-steps span { margin-left: auto; color: var(--muted); font-size: var(--fs-label); }
  .login-kinds, .login-kinds button, .login, .version-buttons, .launching {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
  }
  .login-kinds { border-radius: var(--radius); padding: 4px; gap: 0; background: var(--track-bg); }
  .login-kinds button {
    flex: 1;
    border-radius: var(--radius-sm);
    min-height: max(34px, calc(var(--fs-body) * 1.75));
    color: var(--primary-dim);
    padding: 0 12px;
  }
  .login-kinds button:hover { background: var(--pcl-hover); }
  .login-kinds button.chosen { color: var(--selected); font-weight: 650; }
  .login { position: relative; flex-direction: column; gap: var(--space-sm); }
  .login.identity {
    display: grid;
    grid-template-columns: 48px minmax(0,1fr);
    gap: var(--space-xs) var(--space-md);
  }
  .identity .manage-account { justify-self: start; padding-inline: 0; }
  .avatar {
    grid-row: 1 / 3;
    width: 48px; height: 48px; padding: 0;
    display: grid;
    place-items: center;
    filter: drop-shadow(0 2px 5px color-mix(in srgb, var(--primary) 20%, transparent));
  }
  @media (hover: hover) and (prefers-reduced-motion: no-preference) {
    .avatar:hover:not(:active) { transform: scale(1.045); }
  }
  .avatar :global(.acc-avatar) { border-radius: 0; overflow: visible; }
  .avatar :global(.acc-avatar)::after { inset: -4px; }
  .player { width: 100%; height: max(34px, calc(var(--fs-body) * 1.9)); }
  @media (max-width: 990px) { .launch-left { flex-basis: var(--launch-width, 236px); } }
  .login.identity:has(.player-name) { row-gap: 0; }
  @container (max-width: 12em) {
    .login.identity { grid-template-columns: minmax(0,1fr); justify-items: center; }
    .identity .manage-account { justify-self: center; }
  }
  @container (max-width: 265px) {
    .home-grid .launch-actions { gap: var(--space-xs); }
    .home-grid .current { gap: 0; padding-bottom: 0; }
    .home-grid .metadata span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    .home-grid .version-buttons button { min-width: calc(4em + 6px); font-size: var(--fs-label); }
    .home-grid .login.identity { grid-template-columns: 48px minmax(0, 1fr); justify-items: stretch; }
    .home-grid .manage-account { justify-self: start; }
  }
  .player-name { font-size: var(--fs-heading); font-weight: 600; max-width: 100%; }
  .manage-account { font-size: var(--fs-label); }
  .launch-actions { display: grid; gap: 10px; grid-template-columns: minmax(0, 1fr); }
  .launch-actions .launch { border-radius: var(--radius-sm); min-height: max(48px, 2.4em); height: auto; padding: var(--space-sm); }
  .version-buttons { flex-wrap: wrap; }
  .launch {
    flex-direction: column;
    width: 100%;
    height: var(--launch-height);
    gap: 2px;
    font-size: var(--fs-heading);
    line-height: var(--lh-heading);
    --press-scale: .985;
    min-width: 0;
  }
  .launch span {
    font-size: var(--fs-caption);
    font-weight: 400;
    font-variant-numeric: tabular-nums;
    max-width: 100%;
  }
  /* The theme's primary icon normally participates in a horizontal button.
     This two-line action needs its own slot so the version stays visible. */
  :global(html[data-ui-icon-slots~='primary']) .launch.btn-primary {
    position: relative;
    padding-inline: 40px;
  }
  :global(html[data-ui-icon-slots~='primary']) .launch.btn-primary::before {
    position: absolute;
    left: var(--space-lg);
    top: calc(50% - 8px);
  }
  :global(html[data-ui-icon-slots~='primary']) .launch.btn-primary span { max-width: 100%; }
  .version-buttons { gap: var(--space-sm); }
  .version-buttons button { flex: 1; min-height: 36px; min-width: calc(4em + 12px); padding-inline: var(--space-xs); }
  .version-buttons span { display: none; }
  :global(html[data-ui-enabled='true'][data-ui-icon-slots~='side3']) [data-icon-slot='side3'],
  :global(html[data-ui-enabled='true'][data-ui-icon-slots~='side4']) [data-icon-slot='side4'] {
    display: inline-block; width: 16px; height: 16px;
  }
  .tip { margin: 0; font-size: var(--fs-body); line-height: var(--lh-body); font-variant-numeric: tabular-nums; }
  .launching { flex-direction: column; width: 100%; gap: var(--space-md); }
  .stage { display: grid; text-align: center; gap: var(--space-xs); }
  .stage small { color: var(--muted); font-size: var(--fs-label); font-variant-numeric: tabular-nums; }
  .stage strong { color: var(--text); font-size: var(--fs-heading); line-height: var(--lh-heading); }
  .steps { display: flex; width: 100%; gap: var(--space-xs); }
  .steps span { height: 6px; flex: 1; border-radius: var(--radius-sm); background: var(--track-bg); }
  .steps .complete, .steps .current { background: var(--primary); }
  .steps .current { opacity: .55; }
  .launch-left button[aria-disabled='true'] { cursor: progress; opacity: .78; }
</style>
