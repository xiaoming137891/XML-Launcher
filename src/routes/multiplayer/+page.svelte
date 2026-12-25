<script lang="ts">
  import { selection as slideSelection } from '$lib/selection';
  import { onMount } from 'svelte';
  import { page } from '$app/state';
  import { afterNavigate, goto } from '$app/navigation';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import { arrowFocus, navigatePane } from '$lib/motion';
  import MyCard from '$lib/components/MyCard.svelte';
  import GameRoom from './GameRoom.svelte';
  import LoadingSpinner from '$lib/components/LoadingSpinner.svelte';
  import { call, CMD, fmtSize } from '$lib/api';
  import type {
    DownloadInfo,
    LanWorld,
    P2pInfo,
    ShareInfo
  } from '$lib/types';
  import { versions, currentVersion, settings, hint } from '$lib/stores/app';

  const rooms = [
    { tab: 'create', icon: 'createRoom', title: '创建房间', description: '开放单人世界，生成好友邀请码' },
    { tab: 'join', icon: 'joinRoom', title: '加入房间', description: '使用邀请码、扫描局域网或手动连接' }
  ];
  const transfer = { tab: 'transfer', icon: 'transfer', title: 'P2P 文件传输' };
  const options = [...rooms, transfer];
  const tab = $derived(options.find((item) => item.tab === page.url.searchParams.get('tab'))?.tab);

  // ---------- P2P / 局域网 ----------
  let p2p = $state<P2pInfo | null>(null);
  let p2pLoading = $state(false);
  let nodeStarting = $state(false);
  let showAdapterPicker = $state(false);
  let scanning = $state(false);
  let scanResult = $state<'idle' | 'empty' | 'found' | 'error'>('idle');
  let scanError = $state('');
  let worlds = $state<LanWorld[]>([]);
  let manual = $state('');
  let gamePort = $state('');
  let lanCollapsed = $state(true);
  const validPort = $derived(/^\d{1,5}$/.test(gamePort) && Number(gamePort) > 0 && Number(gamePort) <= 65535);

  // ---------- P2P 文件传输 ----------
  let shareInfo = $state<ShareInfo | null>(null);
  let shareBusy = $state(false);
  let shareError = $state('');
  let receiveCode = $state('');
  let receiveBusy = $state(false);
  let receiveResult = $state<DownloadInfo | null>(null);
  let receiveError = $state('');

  const target = $derived($currentVersion || $versions[0]?.name || '');
  const p2pEnabled = $derived($settings?.p2p_enabled !== false);

  async function loadP2p() {
    p2pLoading = true;
    try {
      const r = await call<P2pInfo>(CMD.getP2pInfo);
      if (r.code === 200 && r.data) p2p = r.data;
      else hint('error', `读取 P2P 地址失败：${r.msg}`);
    } finally {
      p2pLoading = false;
    }
  }

  async function ensureNode() {
    if (nodeStarting || p2p?.node_running) return;
    if (!p2pEnabled) {
      hint('info', 'P2P 功能已在“设置 → 启动”中关闭');
      return;
    }
    nodeStarting = true;
    try {
      const r = await call(CMD.p2pStart);
      if (r.code === 200) {
        await loadP2p();
      } else {
        hint('error', `P2P 节点启动失败：${r.msg}`);
      }
    } finally {
      nodeStarting = false;
    }
  }

  async function chooseAdapter(name: string) {
    const r = await call(CMD.setP2pAdapter, { adapter: name });
    if (r.code === 200) {
      showAdapterPicker = false;
      hint('success', `已选择网卡 ${name}`);
      await loadP2p();
    } else {
      hint('error', `保存网卡选择失败：${r.msg}`);
    }
  }

  async function pickAndShare() {
    shareError = '';
    shareInfo = null;
    const picked = await openDialog({
      multiple: false,
      directory: false,
      title: '选择要通过 P2P 发送的文件'
    });
    const path = Array.isArray(picked) ? picked[0] : picked;
    if (!path) return;
    shareBusy = true;
    try {
      const r = await call<ShareInfo>(CMD.p2pShareFile, { path });
      if (r.code === 200 && r.data) {
        shareInfo = r.data;
      } else {
        shareError = r.msg || '生成分享码失败';
      }
    } finally {
      shareBusy = false;
    }
  }

  async function receiveFile() {
    receiveError = '';
    receiveResult = null;
    receiveBusy = true;
    try {
      const r = await call<DownloadInfo>(CMD.p2pReceiveFile, { code: receiveCode.trim() });
      if (r.code === 200 && r.data) {
        receiveResult = r.data;
        hint('success', `文件已保存：${r.data.name}`);
      } else {
        receiveError = r.msg || '接收失败';
      }
    } finally {
      receiveBusy = false;
    }
  }

  async function openDownloads() {
    const r = await call(CMD.p2pOpenDownloads);
    if (r.code !== 200) hint('error', r.msg);
  }

  async function revealFile(path: string) {
    const r = await call(CMD.openPath, { path });
    if (r.code !== 200) hint('error', r.msg);
  }

  async function scan() {
    if (scanning) return;
    scanning = true;
    try {
      const r = await call<LanWorld[]>(CMD.scanLanWorlds);
      if (r.code === 200 && r.data) {
        worlds = r.data;
        scanResult = worlds.length ? 'found' : 'empty';
      } else {
        worlds = [];
        scanResult = 'error';
        scanError = r.msg || '请检查网络连接后重新扫描。';
      }
    } finally {
      scanning = false;
    }
  }

  async function copyText(text: string, label = '地址') {
    if (!text) {
      hint('error', `${label}为空`);
      return;
    }
    try {
      await navigator.clipboard.writeText(text);
      hint('success', `已复制${label}`);
    } catch {
      hint('error', '复制失败');
    }
  }

  afterNavigate(({ from }) => {
    if (from?.url.pathname !== '/multiplayer' || tab) return;
    const previous = options.find(item => item.tab === from.url.searchParams.get('tab'));
    if (previous) document.querySelector<HTMLAnchorElement>('.room-card[href="/multiplayer?tab=' + previous.tab + '"]')?.focus();
  });

  onMount(() => {
    if (!p2pEnabled) lanCollapsed = false;
    void loadP2p();
  });
</script>

{#snippet forward()}
  <svg class="forward" width="18" height="18" viewBox="0 0 18 18" fill="none" aria-hidden="true">
    <path d="m6.5 3.5 5.5 5.5-5.5 5.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>
  </svg>
{/snippet}

{#if !tab}
  <section class="multiplayer room-select" aria-label="联机">
    <div class="room-hub">
      <header class="room-heading">
        <div class="room-intro">
          <h1>和朋友一起玩</h1>
          <div class="room-version">
            <span>{target ? `当前版本　${target}` : '尚未选择游戏版本'}</span>
          </div>
        </div>
      </header>
      <div class="room-cards">
        {#each rooms as room (room.tab)}
          <a class="room-card" href="/multiplayer?tab={room.tab}">
            <span class="room-icon"><NavIcon name={room.icon} size={25} /></span>
            <span class="room-info">
              <span class="room-title">{room.title}</span>
              <span class="room-description">{room.description}</span>
            </span>
            {@render forward()}
          </a>
        {/each}
      </div>
      <a class="room-card room-transfer" href="/multiplayer?tab={transfer.tab}">
        <span class="room-icon"><NavIcon name={transfer.icon} size={22} /></span>
        <span class="room-info">
          <span class="room-title">{transfer.title}</span>
          <span class="room-description">用分享码收发模组、地图和整合包</span>
        </span>
        {@render forward()}
      </a>
    </div>
  </section>
{:else}
  <div class="multiplayer pcl-pane" use:navigatePane={[options.findIndex(item => item.tab === tab), 0]}>
    <nav use:arrowFocus={'horizontal'} class="room-tabs" use:slideSelection aria-label="联机功能">
      <a href="/multiplayer" data-sveltekit-replacestate class="return"><NavIcon name="back" size={15} />返回联机</a>
      {#each options as item (item.tab)}
        <a href="/multiplayer?tab={item.tab}" data-sveltekit-replacestate data-sveltekit-keepfocus class:active={item.tab === tab}
          aria-current={item.tab === tab ? 'page' : undefined}>
          <NavIcon name={item.icon} size={16} />{item.title}
        </a>
      {/each}
    </nav>
    {#if tab === 'create' || tab === 'join'}
      <GameRoom creating={tab === 'create'} enabled={p2pEnabled} bind:gamePort {validPort} {copyText} refreshNode={loadP2p} />
    {/if}
    {#if tab === 'create'}
      <MyCard title="局域网直连" subtitle="双方在同一局域网或虚拟网络时，也可以直接分享游戏地址。" collapsible bind:collapsed={lanCollapsed}>
        {#snippet actions()}
          {#if !lanCollapsed}
            <button class="btn btn-secondary btn-sm" onclick={loadP2p} disabled={p2pLoading}>
              <NavIcon name="refresh" size={13} />刷新地址
            </button>
          {/if}
        {/snippet}

        {#if p2pLoading && !p2p}
          <LoadingSpinner text="正在读取虚拟网卡地址…" />
        {:else if p2p}
          <div class="p2p-main">
            <div class="p2p-ip-wrap">
              <div class="p2p-label">本机地址</div>
              <div class="p2p-ip mono">{p2p.preferred_ip || '未检测到可用地址'}</div>
              <div class="p2p-badge" class:ok={p2p.kind === 'virtual'} class:lan={p2p.kind === 'lan'}>
                {#if p2p.kind === 'virtual'}
                  虚拟网卡 · {p2p.virtual_adapter || 'P2P VPN'}
                {:else if p2p.kind === 'lan'}
                  局域网地址
                {:else}
                  未检测到网络地址
                {/if}
              </div>
            </div>
            <div class="p2p-copy">
              <button class="btn btn-secondary" onclick={() => copyText(p2p?.preferred_ip || '', '本机 IP')} disabled={!p2p?.preferred_ip}>
                <NavIcon name="copy" size={14} />复制 IP
              </button>
              <button class="btn btn-text" onclick={() => copyText(`${p2p?.preferred_ip || ''}:${Number(gamePort)}`, 'IP 和端口')} disabled={!p2p?.preferred_ip || !validPort}>
                复制 IP:端口
              </button>
            </div>
          </div>

          <div class="p2p-meta">
            <div class="p2p-meta-item">
              <span class="k">虚拟 IP</span>
              <span class="v mono">{p2p.virtual_ip || '未检测到'}</span>
            </div>
            <div class="p2p-meta-item">
              <span class="k">局域网 IP</span>
              <span class="v mono">{p2p.lan_ip || '未检测到'}</span>
            </div>
            <div class="p2p-meta-item">
              <span class="k">主机名</span>
              <span class="v mono">{p2p.hostname || '—'}</span>
            </div>
            <div class="p2p-meta-item">
              <label class="k" for="lan-port">游戏端口</label>
              <input class="input" id="lan-port" bind:value={gamePort} inputmode="numeric" maxlength="5" placeholder="聊天栏中的端口" />
            </div>
          </div>

          {#if p2p.needs_install}
            <div class="tip-warn adapter-warn">
              未检测到虚拟网卡。同一局域网可以直接使用本机地址。
            </div>
          {:else if p2p.needs_selection || showAdapterPicker}
            <div class="adapter-picker">
              <div class="adapter-title">检测到多个虚拟网卡，请选择用于联机的网卡：</div>
              {#each p2p.adapters.filter((a) => a.is_virtual) as a (a.name)}
                <button
                  type="button"
                  class="adapter-row"
                  class:selected={p2p.selected_adapter?.name === a.name}
                  onclick={() => chooseAdapter(a.name)}
                >
                  <span class="adapter-name">{a.name}</span>
                  <span class="adapter-ip mono">{a.ip}</span>
                  {#if p2p.selected_adapter?.name === a.name}<span class="chip ok">当前</span>{/if}
                </button>
              {/each}
            </div>
          {:else if p2p.selected_adapter}
            <div class="adapter-current">
              当前网卡：<span class="mono">{p2p.selected_adapter.name} · {p2p.selected_adapter.ip}</span>
              <button class="btn btn-text btn-sm" onclick={() => (showAdapterPicker = true)}>更换</button>
            </div>
          {/if}

          <div class="tip-block">
            <b>邀请朋友加入</b>
            <ol>
              <li>双方连接同一局域网，或加入同一虚拟局域网。</li>
              <li>请朋友在「多人游戏 → 直接连接」中填写 IP 和端口，例如 192.168.1.2:51234。</li>
              <li>请使用游戏聊天栏显示的端口，每次开放世界时可能会变化。</li>
            </ol>
            <button class="btn btn-secondary" onclick={() => goto('/')}>回到主页启动游戏</button>
          </div>
        {:else}
          <div class="empty">
            <div class="empty-icon">
              <NavIcon name="globe" size={30} />
            </div>
            <div class="empty-sub">没有读取到网络地址</div>
            <button class="btn btn-secondary btn-sm" onclick={loadP2p}>重试</button>
          </div>
        {/if}
      </MyCard>
    {:else if tab === 'transfer'}
      <MyCard title="P2P 文件传输" subtitle="接收的文件只会保存到下载目录，不会自动运行。">
        {#snippet actions()}
          <button class="btn btn-text btn-sm" onclick={openDownloads}>打开下载目录</button>
        {/snippet}

        {#if p2p?.node_running}
          <div class="p2p-node-row">
            <span class="node-dot on"></span>
            <span>P2P 节点已启动</span>
            {#if p2p.node_id}
              <span class="node-id mono">ID {p2p.node_id.slice(0, 12)}…</span>
            {/if}
          </div>
        {:else}
          <div class="transfer-offline">
            {#if p2pEnabled}
              <span>P2P 节点尚未启动。</span>
              <button class="btn btn-secondary btn-sm" onclick={ensureNode} disabled={nodeStarting}>
                {nodeStarting ? '启动中…' : '启动 P2P 节点'}
              </button>
            {:else}
              <span>文件传输已关闭，可在启动设置中开启 P2P。</span>
              <a class="btn btn-secondary btn-sm" href="/settings?tab=launch">前往启动设置</a>
            {/if}
          </div>
        {/if}

        <div class="transfer-grid">
          <div class="transfer-block">
            <div class="transfer-title">发送文件</div>
            <div class="transfer-sub">支持任意文件：Mod、整合包、地图、材质包等。</div>
            <button class="btn btn-secondary" onclick={pickAndShare} disabled={shareBusy || !p2p?.node_running}>
              {shareBusy ? '正在生成…' : '选择文件并生成分享码'}
            </button>
            {#if shareError}
              <div role="alert" class="transfer-error">{shareError}</div>
            {/if}
            {#if shareInfo}
              <div class="share-box">
                <div role="status" class="share-file">
                  {shareInfo.name} · {fmtSize(shareInfo.size)}
                </div>
                <textarea class="input share-code" aria-label="发送文件的分享码" readonly value={shareInfo.code} rows="4"></textarea>
                <div class="share-actions">
                  <button class="btn btn-secondary btn-sm" onclick={() => copyText(shareInfo?.code || '', '分享码')}>
                    复制分享码
                  </button>
                  <span class="share-tip">把分享码发给好友，对方可在「接收文件」中使用。</span>
                </div>
              </div>
            {/if}
          </div>

          <div class="transfer-block">
            <div class="transfer-title">接收文件</div>
            <div class="transfer-sub">粘贴好友发来的分享码，文件会保存到 P2P 下载目录。</div>
            <textarea
              class="input receive-code"
              bind:value={receiveCode}
              aria-label="接收文件的分享码"
              placeholder="粘贴好友发来的分享码"
              rows="4"
            ></textarea>
            <button
              class="btn btn-secondary"
              onclick={receiveFile}
              disabled={receiveBusy || !receiveCode.trim() || !p2p?.node_running}
            >
              {receiveBusy ? '正在接收…' : '接收文件'}
            </button>
            {#if receiveBusy}
              <LoadingSpinner text="正在通过 P2P 接收文件…" />
            {/if}
            {#if receiveError}
              <div role="alert" class="transfer-error">{receiveError}</div>
            {/if}
            {#if receiveResult}
              <div role="status" class="receive-result">
                已保存：<span class="mono">{receiveResult.name}</span>
                （{fmtSize(receiveResult.size)}）
                <div class="receive-actions">
                  <button class="btn btn-text btn-sm" onclick={() => revealFile(receiveResult?.path || '')}>打开所在目录</button>
                  <button class="btn btn-text btn-sm" onclick={openDownloads}>打开下载目录</button>
                </div>
              </div>
            {/if}
          </div>
        </div>

        <div class="tip-block">
          传输时双方都需要保持在线。无法直连时会自动使用 iroh 中继，接收后会校验文件完整性。
        </div>
      </MyCard>
    {:else if tab === 'join'}
      <MyCard title="局域网世界" subtitle="请先连接到房主所在的局域网或虚拟局域网。">
        {#snippet actions()}
          <button class="btn btn-secondary" onclick={scan} disabled={scanning}>
            <NavIcon name="search" size={14} />{scanning ? '扫描中…' : '扫描局域网世界'}
          </button>
        {/snippet}

        <div role="status" aria-live="polite">
          {#if scanning}
            <LoadingSpinner text="正在监听局域网广播…" />
          {:else if worlds.length === 0}
            <div class="empty">
              <div class="empty-icon">
                <NavIcon name="globe" size={30} />
              </div>
              {#if scanResult === 'error'}
                <div class="empty-sub">扫描失败</div>
                <div class="empty-tip">{scanError}</div>
              {:else if scanResult === 'empty'}
                <div class="empty-sub">没有发现可加入的世界</div>
                <div class="empty-tip">请房主在游戏中选择「对局域网开放」，然后重新扫描。</div>
              {:else}
                <div class="empty-sub">点击「扫描局域网世界」查找房间</div>
                <div class="empty-tip">已有服务器地址？可在下方手动输入。</div>
              {/if}
            </div>
          {:else}
            <div class="world-list">
              {#each worlds as w (w.address)}
                <div class="world-row">
                  <div class="world-icon">
                    <NavIcon name="globe" size={18} />
                  </div>
                  <div class="world-main">
                    <div class="world-title truncate">{w.motd}</div>
                    <div class="world-address">{w.address}</div>
                  </div>
                  <button class="btn btn-secondary btn-sm" onclick={() => copyText(w.address, '房间地址')}>复制地址</button>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </MyCard>

      <MyCard title="手动加入" subtitle="复制地址后，在游戏的「多人游戏」中选择「直接连接」。">
        <form class="manual-row" onsubmit={(e) => { e.preventDefault(); if (manual.trim()) void copyText(manual.trim(), '服务器地址'); }}>
          <input class="input grow" bind:value={manual} aria-label="服务器地址" placeholder="例如 127.0.0.1:25565" />
          <button class="btn btn-secondary" disabled={!manual.trim()} type="submit">复制地址</button>
        </form>
        <div class="manual-actions">
          <button class="btn btn-secondary" onclick={() => goto('/')}>回到主页启动游戏</button>
          <button class="btn btn-text" onclick={() => goto('/version-manage')}>选择版本</button>
        </div>
        <div class="tip-block">
          <div class="target-line">
            当前启动版本：<span class="mono">{target || '未选择'}</span>
          </div>
        </div>
      </MyCard>
    {/if}
  </div>
{/if}

<style>
  .multiplayer {
    --accent: var(--primary-dim);
    --soft: color-mix(in srgb, var(--primary) 10%, var(--content-solid));
    --line: var(--border);
    --panel: var(--bg-deep);
    color: var(--text);
    font-size: var(--fs-body);
    line-height: var(--lh-body);
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
  .room-select {
    display: flex;
    flex: 1;
    min-height: 0;
    min-width: 0;
    padding: clamp(18px, 4vw, 48px);
    overflow: auto;
  }
  .room-hub {
    width: min(100%, 712px);
    margin: auto;
    min-width: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
  }
  .room-heading {
    padding: 0 var(--space-sm);
    margin-bottom: 4px;
  }
  :global(html[data-ui-enabled="true"]) .room-heading {
    padding: 8px 24px;
    background: var(--panel);
    border-radius: 18px;
    margin-bottom: 0;
  }
  .room-intro { min-width: 0; }
  h1 { font-size: 2.1em; font-weight: 650; line-height: var(--lh-title); letter-spacing: var(--tracking-title); margin: 0; }
  .room-version {
    display: flex; align-items: center; gap: 9px;
    margin-top: .85em; font-size: 1em; color: var(--text);
  }
  #lan-port { width: 100%; }
  .room-cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 21em), 1fr));
    gap: 16px;
  }
  .room-card {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 1.2em 12px;
    min-width: 0;
    padding: 1.65em 1.8em;
    background: var(--content-solid);
    border-radius: 18px;
    color: var(--text);
    border: 1px solid transparent;
    box-shadow: var(--shadow-1);
    --press-scale: .985;
  }
  .room-icon {
    color: var(--accent); background: var(--soft);
    width: 46px; height: 46px; border-radius: 13px;
    display: grid; place-items: center;
  }
  .room-info { grid-column: 1 / -1; display: grid; gap: .36em; min-width: 0; }
  .room-title { font-size: 1.36em; line-height: 1.35; font-weight: 600; }
  .room-description { color: var(--muted); }
  .forward { grid-column: 2; grid-row: 1; color: var(--muted); }
  .room-transfer {
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 16px; padding-block: 1.18em;
  }
  .room-transfer .room-icon { height: 38px; width: 46px; background: transparent; }
  .room-transfer .room-info { grid-column: 2; display: flex; align-items: baseline; flex-wrap: wrap; gap: .25em 1.15em; }
  .room-transfer .room-title { font-size: 1.1em; }
  .room-transfer .forward { grid-column: 3; }
  .room-card:hover, .room-card:focus-visible {
    border-color: var(--accent);
    box-shadow: var(--shadow-2);
  }
  .room-card:is(:hover, :focus-visible) :is(.room-title, .forward) { color: var(--accent); }
  .room-card:active, .room-tabs a:active { background: var(--soft); }
  .multiplayer a:focus-visible, .multiplayer :is(button, input, textarea):focus-visible {
    outline: 3px solid var(--accent);
    outline-offset: 3px;
  }
  .room-tabs {
    display: flex;
    gap: 5px;
    align-items: center;
    flex-wrap: wrap;
    align-self: flex-start;
    background: var(--content-solid);
    border-radius: 13px;
    padding: 6px;
  }
  .room-tabs a {
    display: flex; align-items: center; gap: 7px; min-height: 36px;
    padding: .42em .85em; border-radius: 8px; color: var(--text);
  }
  .room-tabs a:hover { background: var(--panel); }
  .room-tabs a.active { font-weight: 600; background: var(--soft); color: var(--accent); }
  .room-tabs .return { color: var(--accent); }
  .multiplayer :global(.my-card .head) { flex-wrap: wrap; gap: 6px; padding: 12px 20px; }
  .multiplayer :global(.my-card .title-wrap) { flex: 1 1 19em; padding: 0; }
  .multiplayer :global(.my-card .titles) { gap: 4px; }
  .multiplayer :global(.my-card .t) { font-size: 1.14em; }
  .multiplayer :global(.my-card .s) { font-size: 1em; }
  .multiplayer :global(.my-card .body.padded) { padding: 6px 20px 20px; }
  .multiplayer .btn, .multiplayer .input {
    height: auto; min-height: 34px; padding: .4em .8em; font-size: 1em;
    border-radius: 8px; white-space: normal;
  }
  .multiplayer .btn-secondary { border-color: var(--line); color: var(--accent); background: var(--soft); }
  .multiplayer .btn-secondary:hover:not(:disabled) { border-color: currentColor; }
  .multiplayer .input { border-color: var(--muted); }
  .multiplayer .input::placeholder { opacity: 1; }
  .multiplayer .input.grow { flex: 1 1 12em; }
  .multiplayer .manual-row, .multiplayer .manual-actions, .multiplayer .world-row,
  .multiplayer .transfer-offline, .multiplayer .adapter-row { flex-wrap: wrap; }
  @media (max-width: 680px) {
    .room-card { grid-template-columns: auto minmax(0, 1fr) auto; padding: 1.1em; gap: 14px; }
    .room-card .room-info { grid-column: 2; }
    .room-card .forward { grid-column: 3; }
    .room-hub, .room-cards { gap: 12px; }
    .room-cards { grid-template-columns: minmax(0, 1fr); }
    .room-tabs { align-self: stretch; }
    .multiplayer.pcl-pane { padding: 14px; }
  }
  @media (max-width: 480px) {
    .room-icon, .room-transfer .room-icon { width: 36px; height: 36px; }
    .room-card { padding: 16px; gap: 10px; }
  }
  @media (prefers-reduced-motion: reduce) {
    .multiplayer .btn:active:not(:disabled) { transform: none; }
    .room-card { transition: none; }
  }
  @media (prefers-reduced-transparency: reduce), (prefers-contrast: more), (forced-colors: active) {
    .room-card, .room-tabs { border: 1px solid currentColor; box-shadow: none; }
    .room-tabs a.active { text-decoration: underline; text-underline-offset: .25em; }
    .multiplayer .room-description { color: var(--text); }
    .multiplayer :global(.my-card) { backdrop-filter: none !important; }
  }
  @media (forced-colors: active) {
    .room-card:focus-visible, .room-tabs a:focus-visible { outline-color: Highlight; }
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: .95em;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--bg);
    color: var(--text-dim);
  }
  .chip.ok { background: color-mix(in srgb, var(--ok) 14%, transparent); color: var(--ok); }
  .p2p-main { display: flex; align-items: center; justify-content: space-between; gap: 16px; flex-wrap: wrap; }
  .p2p-label { font-size: .95em; color: var(--text-dim); }
  .p2p-ip-wrap { min-width: 0; }
  .p2p-ip { font-size: 1.7em; font-weight: 700; color: var(--primary); margin-top: 4px; letter-spacing: 0.3px; }
  .p2p-badge {
    display: inline-block; margin-top: 6px; padding: 2px 8px;
    border-radius: 999px; font-size: .95em;
    color: var(--warn); background: color-mix(in srgb, var(--warn) 12%, transparent); border: 1px solid color-mix(in srgb, var(--warn) 30%, transparent);
  }
  .p2p-badge.ok { color: var(--ok); background: color-mix(in srgb, var(--ok) 14%, transparent); border-color: color-mix(in srgb, var(--ok) 32%, transparent); }
  .p2p-badge.lan { color: var(--primary); background: color-mix(in srgb, var(--primary) 12%, transparent); border-color: color-mix(in srgb, var(--primary) 30%, transparent); }
  .p2p-copy { display: flex; align-items: center; gap: 8px; }
  .p2p-meta {
    display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 8px;
    margin-top: 14px;
  }
  .p2p-meta-item {
    padding: 8px 10px; border-radius: 7px; background: var(--bg-deep);
    display: flex; flex-direction: column; gap: 3px; min-width: 0;
  }
  .p2p-meta-item .k { font-size: .95em; color: var(--text-dim); }
  .p2p-meta-item .v { font-size: .95em; overflow-wrap: anywhere; user-select: text; }
  .p2p-node-row {
    display: flex; align-items: center; gap: 8px; flex-wrap: wrap;
    margin-bottom: 10px; padding: 8px 10px; border-radius: 7px;
    background: var(--bg-deep); font-size: .95em; color: var(--text-dim);
  }
  .node-dot { width: 7px; height: 7px; border-radius: 50%; background: var(--text-dim); }
  .node-dot.on { background: var(--ok); box-shadow: 0 0 6px color-mix(in srgb, var(--ok) 60%, transparent); }
  .node-id { font-size: .95em; color: var(--text-dim); }
  .adapter-warn { margin-top: 10px; font-size: .95em; line-height: 1.6; color: var(--warn); }
  .adapter-picker {
    margin-top: 10px; padding: 10px; border-radius: 8px;
    background: var(--bg-deep); border: 1px solid var(--border);
  }
  .adapter-title { font-size: .95em; color: var(--text-dim); margin-bottom: 7px; }
  .adapter-row {
    width: 100%; display: flex; align-items: center; gap: 10px;
    padding: 8px 9px; border-radius: 6px; text-align: left;
    color: var(--text-dim); border: 1px solid transparent;
  }
  .adapter-row:hover { background: var(--bg); color: var(--text); }
  .adapter-row.selected { border-color: color-mix(in srgb, var(--primary) 40%, transparent); background: color-mix(in srgb, var(--primary) 8%, transparent); }
  .adapter-name { flex: 1; font-size: .95em; color: var(--text); }
  .adapter-ip { font-size: .95em; }
  .adapter-current { margin-top: 9px; font-size: .95em; color: var(--text-dim); display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .transfer-offline {
    display: flex; align-items: center; gap: 10px; flex-wrap: wrap;
    padding: 9px 11px; margin-bottom: 12px; border-radius: 7px;
    background: color-mix(in srgb, var(--warn) 8%, transparent); border: 1px solid color-mix(in srgb, var(--warn) 22%, transparent);
    font-size: .95em; color: var(--warn);
  }
  .transfer-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 15px; }
  .transfer-block {
    min-width: 0; display: flex; flex-direction: column; gap: 8px;
    padding: 12px; border-radius: 8px; background: var(--bg-deep);
    border: 1px solid var(--border);
  }
  .transfer-title { font-size: .95em; font-weight: 600; }
  .transfer-sub { font-size: .95em; color: var(--text-dim); line-height: 1.55; }
  .transfer-error { font-size: .95em; color: var(--err); line-height: 1.5; }
  .share-code, .receive-code {
    width: 100%; min-height: 86px; padding: 8px 10px; resize: vertical; font-family: Consolas, monospace;
    font-size: .95em; line-height: 1.5; color: var(--text-dim);
  }
  .share-file { font-size: .95em; color: var(--primary); word-break: break-all; }
  .share-actions { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .share-tip { font-size: .95em; color: var(--text-dim); }
  .receive-result {
    font-size: .95em; color: var(--text-dim); line-height: 1.6;
    padding: 8px 10px; border-radius: 7px; background: color-mix(in srgb, var(--ok) 8%, transparent);
    border: 1px solid color-mix(in srgb, var(--ok) 20%, transparent);
  }
  .receive-actions { display: flex; gap: 8px; flex-wrap: wrap; margin-top: 5px; }
  .world-list { display: flex; flex-direction: column; gap: 7px; max-height: 340px; overflow: auto; }
  .world-row {
    display: flex; align-items: center; gap: 10px;
    padding: 9px 10px; border-radius: 7px; background: var(--bg-deep);
  }
  .world-icon { font-size: 20px; width: 28px; text-align: center; }
  .world-main { flex: 1; min-width: 0; }
  .world-title { font-size: .95em; font-weight: 600; }
  .world-address { font-size: .95em; color: var(--text-dim); font-family: Consolas, monospace; margin-top: 2px; }
  .manual-row { display: flex; gap: 8px; }
  .manual-actions { display: flex; align-items: center; gap: 10px; margin-top: 12px; }
  .tip-block {
    margin-top: 14px; padding: 12px; border-radius: 8px;
    background: var(--bg-deep); font-size: .95em; color: var(--text-dim); line-height: 1.7;
  }
  .tip-block b { color: var(--text); }
  .tip-block ol { margin: 7px 0 8px; padding-left: 18px; }
  .tip-warn { margin-top: 8px; color: var(--warn); }
  .mono { font-family: Consolas, monospace; color: var(--primary); }
  .empty { display: flex; flex-direction: column; gap: 6px; align-items: center; text-align: center; padding: 28px 0; }
  .empty-icon { font-size: 26px; opacity: 0.8; }
  .empty-sub { font-size: .95em; color: var(--text); }
  .empty-tip { font-size: .95em; color: var(--text-dim); line-height: 1.6; }
  @media (max-width: 900px) {
    .transfer-grid { grid-template-columns: 1fr; }
  }
</style>
