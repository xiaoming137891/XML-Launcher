<script lang="ts">
  import MyCard from '$lib/components/MyCard.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import MicrosoftLogin from '$lib/components/MicrosoftLogin.svelte';
  import AccountAvatar from '$lib/components/AccountAvatar.svelte';
  import { call, CMD } from '$lib/api';
  import type { Account, AccountsPayload } from '$lib/types';
  import { accounts, hint } from '$lib/stores/app';

  let name = $state('');
  let adding = $state(false);
  let removing = $state<Account | null>(null);

  const list = $derived($accounts.accounts);

  async function reload() {
    const r = await call<AccountsPayload>(CMD.getAccounts);
    if (r.code === 200 && r.data) accounts.set(r.data);
  }

  async function addOffline() {
    if (adding) return;
    const n = name.trim();
    if (!n) {
      hint('error', '请输入玩家名');
      return;
    }
    adding = true;
    try {
      const r = await call<Account>(CMD.addOfflineAccount, { name: n });
      if (r.code === 200 && r.data) {
        await call(CMD.selectAccount, { id: r.data.id });
        name = '';
        await reload();
        hint('success', `离线账号 ${r.data.name} 已添加`);
      } else {
        hint('error', r.msg);
      }
    } finally {
      adding = false;
    }
  }

  async function selectAccount(a: Account) {
    const r = await call(CMD.selectAccount, { id: a.id });
    if (r.code === 200) {
      await reload();
      hint('success', `已切换到 ${a.name}`);
    } else {
      hint('error', r.msg);
    }
  }

  async function removeAccount() {
    const a = removing;
    if (!a) return;
    const r = await call(CMD.removeAccount, { id: a.id });
    if (r.code === 200) {
      removing = null;
      await reload();
      hint('success', `已删除账号 ${a.name}`);
    } else {
      hint('error', r.msg);
    }
  }

</script>

<div class="stack">
  <MyCard title="已登录账号" subtitle="点击账号即可切换">
    {#snippet actions()}
      <MicrosoftLogin compact />
    {/snippet}

    {#if list.length === 0}
      <div class="empty">
        <div class="empty-title">还没有账号</div>
        <div class="empty-sub">添加离线账号即可开始游戏；正版账号请使用微软登录</div>
      </div>
    {:else}
      <div class="account-list">
        {#each list as a (a.id)}
          <div class="account-row" class:selected={a.id === $accounts.selected}>
            <button class="account-main" aria-pressed={a.id === $accounts.selected} onclick={() => selectAccount(a)}>
              <AccountAvatar account={a} size={40} />
              <span class="account-info">
                <span class="account-name">
                  {a.name}
                  {#if a.id === $accounts.selected}<span class="chip ok">当前</span>{/if}
                </span>
                <span class="account-kind">{a.kind === 'microsoft' ? '微软正版' : '离线账号'} · {a.uuid}</span>
              </span>
            </button>
            <button class="btn btn-danger btn-sm" aria-label={`删除账号 ${a.name}`} onclick={() => (removing = a)}>删除</button>
          </div>
        {/each}
      </div>
    {/if}
  </MyCard>

  <MyCard title="添加离线账号" subtitle="仅本地生成 UUID，适合单机与原版服务器">
    <form class="offline-row" onsubmit={(e) => { e.preventDefault(); void addOffline(); }}>
      <input
        class="input grow"
        placeholder="玩家名（1-16 个字符）"
        maxlength="16"
        bind:value={name}
        aria-label="离线玩家名"
        readonly={adding}
      />
      <button class="btn btn-primary" type="submit" disabled={adding || !name.trim()}>
        {adding ? '添加中…' : '添加账号'}
      </button>
    </form>
    <p class="tip">离线账号无法进入开启了正版验证的服务器。</p>
  </MyCard>
</div>

<Modal open={removing !== null} title="删除账号" width={420} onClose={() => (removing = null)}>
  <p class="danger-text">
    确认删除账号 <b>{removing?.name}</b>？账号令牌会从本地移除，不影响游戏存档。
  </p>
  {#snippet footer()}
    <button class="btn btn-secondary" onclick={() => (removing = null)}>取消</button>
    <button class="btn btn-danger" onclick={removeAccount}>确认删除</button>
  {/snippet}
</Modal>

<style>
  .stack { display: flex; flex-direction: column; gap: 14px; }
  .empty { display: flex; flex-direction: column; gap: 6px; align-items: center; padding: 30px 0; }
  .empty-title { font-size: var(--fs-body); line-height: var(--lh-heading); font-weight: 600; color: var(--text); }
  .empty-sub { font-size: 12px; color: var(--text-dim); }
  .account-list { display: flex; flex-direction: column; gap: 6px; }
  .account-row {
    display: flex; align-items: center; gap: 8px;
    padding: 8px; border-radius: 8px;
    background: var(--bg-deep);
    border: 1px solid transparent;
  }
  .account-row.selected { border-color: var(--primary); background: var(--pcl-active); }
  .account-main { --press-scale: .992; display: flex; align-items: center; gap: 10px; flex: 1; min-width: 0; text-align: left; }
  .account-info { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .account-name { font-size: var(--fs-body); line-height: var(--lh-heading); font-weight: 600; display: flex; align-items: center; gap: 6px; }
  .account-kind { font-size: var(--fs-caption); color: var(--text-dim); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .offline-row { display: flex; gap: 8px; }
  .tip { color: var(--text-dim); font-size: var(--fs-caption); margin: 9px 0 0; line-height: 1.55; }
  .chip { font-size: var(--fs-caption); padding: 1px 6px; border-radius: 999px; background: var(--pcl-hover); color: var(--text-dim); }
  .chip.ok { background: color-mix(in srgb, var(--ok) 14%, transparent); color: var(--ok); }
  .danger-text { color: var(--err); font-size: 13px; line-height: 1.7; margin: 0; }
</style>
