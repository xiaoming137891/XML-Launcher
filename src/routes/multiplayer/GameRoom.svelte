<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { call, CMD } from '$lib/api';
  import { hint } from '$lib/stores/app';
  import { surface } from '$lib/motion';
  import MyCard from '$lib/components/MyCard.svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';

  interface Room {
    hosting: boolean;
    code: string | null;
    port: number;
    peers: { id: string; relay: boolean | null; rtt_ms: number | null }[];
  }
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
  let error = $state('');
  let busy = $state('');
  let input = $state<HTMLInputElement>();
  let copy = $state<HTMLButtonElement>();
  let revision = 0;
  let checking = false;
  const address = $derived(room ? '127.0.0.1:' + room.port : '');
  const title = $derived(room ? (room.hosting ? '房间已开放' : '已连接房主') : (creating ? '邀请朋友' : '用邀请码加入'));
  const subtitle = $derived(!enabled
    ? '邀请码需要 P2P。局域网直连仍然可用。'
    : room
      ? room.hosting ? '把邀请码私发给朋友。关闭房间或退出世界后，邀请码会失效。'
        : '复制本机地址，在游戏「多人游戏 → 直接连接」中粘贴。双方需保持启动器运行。'
      : creating
        ? '用 XML 启动游戏。在单人世界按 Esc，选择「对局域网开放」，填写聊天栏显示的端口。'
        : '粘贴房主私发的 XML 邀请码。加入后会生成仅本机可用的游戏地址。');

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
    busy = creating ? '正在验证世界并创建房间…' : '正在连接房主…';
    const result = creating
      ? await call<Room>(CMD.createGameRoom, { port: Number(gamePort) })
      : await call<Room>(CMD.joinGameRoom, { code: code.trim() });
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
    <a class="btn btn-secondary" href="/settings?tab=launch">前往启动设置</a>
  {:else if room}
    <div class="session" in:surface={'fold'}>
      <div class="row">
        <span class="status" role="status">
          {room.hosting ? '端口 ' + room.port + ' · 已连接 ' + room.peers.length + ' 位好友' : address}
        </span>
        <button class="btn btn-primary" bind:this={copy} disabled={!!busy}
          onclick={() => room && copyText(room.code || address, room.hosting ? '邀请码' : '游戏地址')}>
          <NavIcon name="copy" size={16} />{room.hosting ? '复制邀请码' : '复制游戏地址'}
        </button>
        <button class="btn btn-secondary" disabled={!!busy} onclick={leave}>{room.hosting ? '关闭房间' : '离开房间'}</button>
      </div>
      {#if room.hosting && room.code}
        <details>
          <summary>查看邀请码</summary>
          <code>{room.code}</code>
        </details>
      {/if}
      {#if room.peers.length}
        <ul aria-label="连接状态">
          {#each room.peers as peer (peer.id)}
            <li>
              <span>{room.hosting ? '好友' : '房主'} · {peer.id}</span>
              <span>{peer.relay === null ? '正在确认线路' : peer.relay ? '中继' : '直连'}
                {peer.rtt_ms !== null ? ' · ' + peer.rtt_ms + ' ms' : ''}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {:else}
    <form class="row" onsubmit={(event) => { event.preventDefault(); void submit(); }}>
      {#if creating}
        <label for="game-port">游戏端口</label>
        <input id="game-port" class="input" inputmode="numeric" maxlength="5" placeholder="1–65535"
          bind:value={gamePort} bind:this={input} readonly={!!busy} oninput={() => error = ''} />
      {:else}
        <label for="game-code">邀请码</label>
        <input id="game-code" class="input" placeholder="XML1-…" autocomplete="off" spellcheck="false"
          bind:value={code} bind:this={input} readonly={!!busy} oninput={() => error = ''} />
      {/if}
      <button class="btn btn-primary" type="submit" disabled={!!busy || (creating ? !validPort : !code.trim())}>
        {creating ? '创建房间' : '加入房间'}
      </button>
    </form>
    {#if creating && gamePort && !validPort}
      <p class="error" role="alert">请输入 1 到 65535 之间的游戏端口。</p>
    {/if}
  {/if}
  {#if busy}<p role="status">{busy}</p>{/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</MyCard>

<style>
  .row, li { display: flex; align-items: center; gap: var(--space-md); flex-wrap: wrap; }
  .session { display: grid; gap: var(--space-sm); }
  .status { font-size: var(--fs-heading); font-weight: 600; color: var(--ok); user-select: text; margin-right: auto; }
  .input, .btn, summary { min-height: max(40px, 2.45em); height: auto; font-size: var(--fs-body); }
  .input { flex: 1 1 10em; border-color: var(--muted); }
  .input:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
  summary { cursor: pointer; color: var(--primary-dim); width: fit-content; padding-block: .5em; }
  summary:active { opacity: .74; }
  code, li { display: flex; padding: var(--space-md); border-radius: var(--radius-sm); background: var(--bg-deep); user-select: text; }
  code { overflow-wrap: anywhere; }
  ul { display: grid; gap: var(--space-xs); padding: 0; margin: 0; list-style: none; }
  li { justify-content: space-between; font-variant-numeric: tabular-nums; }
  p { margin: var(--space-sm) 0 0; color: var(--muted); }
  .error { color: var(--err); user-select: text; }
</style>
