<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { onMount, tick } from 'svelte';
  import { call, CMD } from '$lib/api';
  import { hint } from '$lib/stores/app';
  import { surface } from '$lib/motion';
  import MyCard from '$lib/components/MyCard.svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';

  interface Room {
    hosting: boolean;
    code: string | null;
    legacy_code: string | null;
    port: number;
    assist: 'active' | 'missing' | 'failed' | 'unavailable' | 'standard' | 'disabled';
    relays: { name: string; rtt_ms: number | null; connected: boolean }[];
    peers: { id: string; relay: boolean | null; assisted: boolean; rtt_ms: number | null }[];
  }
  const assistStatus: Record<Room['assist'], string> = {
    active: 'EasyTier 辅助组件运行中。',
    missing: '未找到 EasyTier 辅助组件，已使用 iroh 标准线路。',
    failed: 'EasyTier 辅助组件运行失败，已使用 iroh 标准线路。',
    unavailable: '未能通过免费节点建立直连，已切换到 iroh 标准线路。',
    standard: '此邀请码使用 iroh 标准线路。',
    disabled: '已关闭辅助直连，使用 iroh 标准线路。'
  };
  interface Props {
    creating: boolean;
    enabled: boolean;
    gamePort: string;
    validPort: boolean;
    copyText: (value: string, label: string) => Promise<void>;
    refreshNode: () => Promise<void>;
  }
  let { creating, enabled, gamePort = $bindable(), validPort, copyText, refreshNode }: Props = $props();
  let room = $state<Room | null>(null);
  let code = $state('');
  let assist = $state(true);
  let error = $state('');
  let busy = $state('');
  let input = $state<HTMLInputElement>();
  let copy = $state<HTMLButtonElement>();
  let revision = 0;
  let checking = false;
  const address = $derived(room ? '127.0.0.1:' + room.port : '');
  const fallback = $derived(room?.assist === 'missing' || room?.assist === 'failed' || room?.assist === 'unavailable');
  const title = $derived(room ? (room.hosting ? '房间已开放' : '已连接房主') : (creating ? '邀请朋友' : '用邀请码加入'));
  const subtitle = $derived(!enabled
    ? '邀请码需要 P2P。局域网直连仍然可用。'
    : room
      ? room.hosting ? '把邀请码私发给朋友。关闭房间或退出世界后，邀请码会失效。'
        : '复制本机地址，在游戏「多人游戏 → 直接连接」中粘贴。双方需保持启动器运行。'
      : creating
        ? '用 XML 启动游戏。在单人世界按 Esc，选择「对局域网开放」，然后输入聊天栏显示的端口。'
        : '粘贴房主发来的 XML 邀请码。连接后，在游戏中使用生成的本机地址加入。');

  async function sync() {
    if (checking || busy || !enabled || document.hidden) return;
    checking = true;
    const current = revision;
    const result = await call<Room | null>(CMD.getGameRoom);
    checking = false;
    if (current !== revision || result.code !== 200) return;
    if (room && !result.data) {
      error = room.hosting ? '世界已关闭。重新开放后，请创建新房间。' : '与房主的连接已断开，请确认房间仍开放。';
    }
    room = result.data;
    if (room?.hosting) gamePort = String(room.port);
  }

  onMount(() => {
    void sync();
    const timer = window.setInterval(sync, 2000);
    document.addEventListener('visibilitychange', sync);
    return () => {
      revision++;
      clearInterval(timer);
      document.removeEventListener('visibilitychange', sync);
    };
  });

  async function submit() {
    if (busy || !enabled || room || (creating ? !validPort : !code.trim())) return;
    revision++;
    error = '';
    busy = creating ? '正在验证世界并创建房间…'
      : assist && code.trim().startsWith('XML2-') ? '正在尝试直连，未连通会自动改用备用线路…'
      : '正在连接房主…';
    const result = creating
      ? await call<Room>(CMD.createGameRoom, { port: Number(gamePort), assist })
      : await call<Room>(CMD.joinGameRoom, { code: code.trim(), assist });
    busy = '';
    if (result.code === 200 && result.data) {
      room = result.data;
      code = '';
      hint('success', room.hosting ? '已创建房间，可复制邀请码' : '已加入房间，可复制游戏地址');
      void refreshNode();
    } else {
      error = result.msg || '连接失败，请稍后重试。';
    }
    await tick();
    (room ? copy : input)?.focus({ preventScroll: true });
  }

  async function leave() {
    if (!room || busy) return;
    revision++;
    error = '';
    busy = room.hosting ? '正在关闭房间…' : '正在离开房间…';
    const result = await call(CMD.leaveGameRoom);
    busy = '';
    if (result.code !== 200) {
      error = result.msg || '退出失败，请重试。';
      return;
    }
    hint('success', room.hosting ? '房间已关闭，邀请码已失效' : '已离开房间');
    room = null;
    await tick();
    input?.focus({ preventScroll: true });
  }
</script>

<MyCard {title} {subtitle}>
  {#if !enabled}
    <a use:glassButton class="btn btn-secondary" href="/settings?tab=launch">前往启动设置</a>
  {:else if room}
    <div class="session" in:surface={'fold'}>
      <div class="row session-actions">
        <div class="status" role="status">
          {#if room.hosting}
            <span>游戏端口 {room.port}</span>
            <strong>{room.peers.length ? `已连接 ${room.peers.length} 位好友` : '等待好友加入'}</strong>
          {:else}
            <span>本机游戏地址</span>
            <strong>{address}</strong>
          {/if}
        </div>
        <button use:glassButton={'tinted'} class="btn btn-primary" bind:this={copy} disabled={!!busy}
          onclick={() => room && copyText(room.code || address, room.hosting ? '邀请码' : '游戏地址')}>
          <NavIcon name="copy" size={16} />{room.hosting ? '复制邀请码' : '复制游戏地址'}
        </button>
        <button use:glassButton class="btn btn-secondary" disabled={!!busy} onclick={leave}>{room.hosting ? '关闭房间' : '离开房间'}</button>
      </div>
      {#if fallback}
        <p class="warning" role="status">{assistStatus[room.assist]}</p>
      {/if}
      {#if room.peers.length}
        <ul aria-label="连接状态">
          {#each room.peers as peer (peer.id)}
            <li class="peer">
              <span>{room.hosting ? '好友' : '房主'} · {peer.id}</span>
              <span>{peer.assisted ? '辅助直连' : peer.relay === null ? '正在确认线路' : peer.relay ? '中继' : '直连'}</span>
              <strong>游戏延迟 {peer.rtt_ms === null ? '暂无数据' : peer.rtt_ms + ' ms'}</strong>
            </li>
          {/each}
        </ul>
      {/if}
      {#if room.hosting && room.legacy_code}
        <div class="row compatibility">
          <button use:glassButton class="btn btn-secondary" disabled={!!busy} aria-describedby="legacy-help"
            onclick={() => room?.legacy_code && copyText(room.legacy_code, '兼容码')}>复制兼容码</button>
          <span id="legacy-help">发给使用 XML 0.6.1 及更早版本的好友。</span>
        </div>
      {/if}
      {#if room.hosting && room.code}
        <details>
          <summary>查看邀请码</summary>
          <code>{room.code}</code>
        </details>
      {/if}
      <details>
        <summary>线路详情</summary>
        {#if !fallback}<p>{assistStatus[room.assist]}</p>{/if}
        {#if room.relays?.length}
          <p class="probe-note">以下是本机到 iroh 公共中继的探测延迟。{room.peers.length ? '游戏延迟见上方连接状态。' : '好友加入后会显示游戏延迟。'}</p>
          <ul aria-label="公共中继探测">
            {#each room.relays as relay (relay.name)}
              <li>
                <span>{relay.name}</span>
                <span>{relay.connected ? '已连接' : '未连接'} · {relay.rtt_ms === null ? '暂无数据' : relay.rtt_ms + ' ms'}</span>
              </li>
            {/each}
          </ul>
        {:else}
          <p>公共中继探测暂无数据。</p>
        {/if}
      </details>
    </div>
  {:else}
    <form aria-busy={!!busy} onsubmit={(event) => { event.preventDefault(); void submit(); }}>
      <div class="row connect">
        {#if creating}
          <label for="game-port">游戏端口</label>
          <input id="game-port" class="input" inputmode="numeric" maxlength="5" placeholder="1–65535"
            aria-invalid={!!gamePort && !validPort} aria-describedby={gamePort && !validPort ? 'port-error' : undefined}
            bind:value={gamePort} bind:this={input} readonly={!!busy} oninput={() => error = ''} />
        {:else}
          <label for="game-code">邀请码</label>
          <input id="game-code" class="input" placeholder="XML1-… / XML2-…" autocomplete="off" spellcheck="false"
            bind:value={code} bind:this={input} readonly={!!busy} oninput={() => error = ''} />
        {/if}
        <button use:glassButton={'tinted'} class="btn btn-primary" type="submit" disabled={!!busy || (creating ? !validPort : !code.trim())}>
          {creating ? '创建房间' : '加入房间'}
        </button>
      </div>
      {#if creating && gamePort && !validPort}
        <p id="port-error" class="error" role="alert">请输入 1 到 65535 之间的游戏端口。</p>
      {/if}
      <div class="routing">
        <label class="assist">
          <input type="checkbox" bind:checked={assist} disabled={!!busy} aria-describedby="assist-help" />
          尝试国内辅助直连
        </label>
        <p id="assist-help">
          {#if !creating && code.trim().startsWith('XML1-')}
            XML1 邀请码使用 iroh 标准线路，跳过辅助直连探测。
          {:else if assist}
            通过 4 个免费入口尝试直连，加入时最多探测 12 秒。另有 4 个 iroh 海外中继备用，按玩家间的实际延迟选线。
          {:else}
            使用 iroh 标准线路，跳过辅助直连探测。
          {/if}
        </p>
      </div>
    </form>
  {/if}
  {#if busy}<p role="status">{busy}</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</MyCard>

<style>
  .row, li { display: flex; align-items: center; gap: var(--space-md); flex-wrap: wrap; }
  .session { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--space-sm); }
  .session-actions { padding-block: var(--space-xs); }
  .status {
    display: grid;
    gap: var(--space-xs);
    color: var(--muted);
    font-size: var(--fs-label);
    user-select: text;
    margin-right: auto;
  }
  .status strong { font-size: var(--fs-heading); font-weight: 650; color: var(--ok); }
  .connect { margin-block: var(--space-sm) var(--space-xs); min-height: var(--row-height); }
  .connect label { font-weight: 600; }
  .input, .btn, summary { min-height: max(40px, 2.25em); height: auto; font-size: var(--fs-body); }
  .input { flex: 1 1 12em; min-width: 0; border-color: var(--muted); }
  .input[aria-invalid='true'] { border-color: var(--err); }
  .input:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  .routing {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-xs) var(--panel-pad);
    margin-top: var(--space-md);
    padding-top: var(--space-md);
    border-top: 1px solid var(--divider);
  }
  .assist { display: flex; align-items: center; gap: var(--space-sm); cursor: pointer; min-height: max(32px, 2.25em); }
  .assist input { accent-color: var(--action); cursor: inherit; margin: 0; width: 1.2em; height: 1.2em; font-size: inherit; }
  .assist:has(input:disabled) { cursor: not-allowed; }
  .compatibility span, #assist-help, .probe-note { font-size: var(--fs-label); color: var(--muted); line-height: var(--lh-body); }
  #assist-help { margin: 0; flex: 1 1 28em; overflow-wrap: anywhere; }
  .probe-note { margin-bottom: var(--space-sm); }
  .warning { color: var(--warn); }
  summary { cursor: pointer; color: var(--primary-dim); padding-block: .5em; }
  summary:hover { text-decoration: underline; }
  summary:active { opacity: .74; }
  details { border-top: 1px solid var(--divider); }
  code, li { user-select: text; }
  code { display: block; padding: var(--panel-pad); border-radius: var(--radius-sm); background: var(--bg-deep); word-break: break-all; }
  ul { display: grid; padding: 0; margin: 0; list-style: none; }
  li {
    min-height: var(--row-height);
    justify-content: space-between;
    font-variant-numeric: tabular-nums;
    padding: var(--space-sm) 0;
  }
  li + li { border-top: 1px solid var(--divider); }
  .peer { background: var(--bg-deep); padding-inline: var(--panel-pad); }
  .peer:first-child { border-radius: var(--radius-sm) var(--radius-sm) 0 0; }
  .peer:last-child { border-bottom-left-radius: var(--radius-sm); border-bottom-right-radius: var(--radius-sm); }
  .peer span:first-child { flex: 1 1 12em; }
  .peer strong { min-width: 10em; text-align: end; font-weight: 600; }
  p { margin: var(--space-sm) 0 0; color: var(--muted); }
  .error { color: var(--err); user-select: text; }

</style>
