<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { onDestroy } from 'svelte';
  import Modal from './Modal.svelte';
  import LoadingSpinner from './LoadingSpinner.svelte';
  import { call, CMD } from '$lib/api';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import type { Account, AccountsPayload } from '$lib/types';
  import { accounts, hint } from '$lib/stores/app';

  let { compact = false }: { compact?: boolean } = $props();
  let disposed = false;
  onDestroy(() => {
    disposed = true;
    stopTimers();
  });

  // 微软设备码
  let msOpen = $state(false);
  let msLoading = $state(false);
  let msPolling = $state(false);
  let deviceCode = $state('');
  let userCode = $state('');
  let verificationUri = $state('https://www.microsoft.com/link');
  let expiresIn = $state(900);
  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let countdownTimer: ReturnType<typeof setInterval> | null = null;
  let msError = $state('');

  async function reload() {
    const r = await call<AccountsPayload>(CMD.getAccounts);
    if (r.code === 200 && r.data) accounts.set(r.data);
  }

  function stopTimers() {
    if (pollTimer) clearInterval(pollTimer);
    if (countdownTimer) clearInterval(countdownTimer);
    pollTimer = null;
    countdownTimer = null;
  }

  async function startMicrosoftLogin() {
    msLoading = true;
    msError = '';
    try {
      const r = await call<{
        device_code: string;
        user_code: string;
        verification_uri: string;
        interval: number;
        expires_in: number;
        message: string;
      }>(CMD.msStartLogin);
      if (r.code !== 200 || !r.data) {
        hint('error', `获取设备码失败：${r.msg}`);
        return;
      }
      if (disposed) return;
      const d = r.data;
      deviceCode = d.device_code;
      userCode = d.user_code;
      verificationUri = d.verification_uri || 'https://www.microsoft.com/link';
      expiresIn = d.expires_in || 900;
      msOpen = true;
      try {
        await navigator.clipboard.writeText(d.user_code);
        hint('info', '设备码已复制到剪贴板');
      } catch {
        /* 剪贴板不可用不影响登录 */
      }
      if (disposed) return;
      openUrl(verificationUri).catch(() => {});
      const intervalMs = Math.max(1, d.interval || 5) * 1000;
      stopTimers();
      pollTimer = setInterval(pollMicrosoft, intervalMs);
      countdownTimer = setInterval(() => {
        expiresIn = Math.max(0, expiresIn - 1);
        if (expiresIn === 0) {
          stopTimers();
          msError = '设备码已过期，请重新获取';
        }
      }, 1000);
    } finally {
      msLoading = false;
    }
  }

  async function pollMicrosoft() {
    if (!deviceCode || msPolling || msError) return;
    msPolling = true;
    try {
      const r = await call<Account>(CMD.msPollLogin, { deviceCode });
      if (r.code === 200 && r.data) {
        stopTimers();
        msOpen = false;
        await reload();
        hint('success', `微软账号 ${r.data.name} 登录成功`);
      } else if (r.code === 204) {
        // authorization_pending / slow_down：继续轮询
      } else {
        const msg = r.msg || '登录失败';
        if (
          msg.includes('expired_token') ||
          msg.includes('authorization_declined') ||
          msg.includes('bad_verification_code')
        ) {
          stopTimers();
          msError = msg;
        }
        hint('error', msg);
      }
    } finally {
      msPolling = false;
    }
  }

  function closeMs() {
    stopTimers();
    msOpen = false;
    deviceCode = '';
    userCode = '';
    msError = '';
  }

  async function copyCode() {
    try {
      await navigator.clipboard.writeText(userCode);
      hint('success', '已复制设备码');
    } catch {
      hint('error', '复制失败，请手动选择复制');
    }
  }

  async function openLink() {
    openUrl(verificationUri).catch(() => hint('error', '无法打开浏览器，请手动访问链接'));
  }
</script>

<button use:glassButton={'tinted'} class="btn" class:btn-primary={!compact} class:btn-secondary={compact} class:btn-sm={compact}
  onclick={startMicrosoftLogin} disabled={msLoading}>
  {msLoading ? '获取设备码…' : '微软正版登录'}
</button>

<Modal open={msOpen} title="微软正版登录" width={520} onClose={closeMs}>
  <div class="device-login">
    <div class="step">1. 浏览器已打开微软登录页；若未打开，请访问：</div>
    <div class="link-line">
      <code>{verificationUri}</code>
      <button class="btn btn-text btn-sm" onclick={openLink}>打开</button>
    </div>
    <div class="step">2. 输入下面的设备码：</div>
    <div class="code-box">
      <span class="code">{userCode}</span>
      <button use:glassButton class="btn btn-secondary btn-sm" onclick={copyCode}>复制</button>
    </div>
    <div class="poll-state">
      {#if msError}
        <span class="err">{msError}</span>
      {:else if msPolling}
        <LoadingSpinner inline size={14} text="正在验证授权…" />
      {:else}
        <span>等待你在浏览器中完成登录 · 剩余 {Math.floor(expiresIn / 60)}:{String(expiresIn % 60).padStart(2, '0')}</span>
      {/if}
    </div>
    <p class="tip">登录需要拥有 Minecraft: Java Edition 的微软账号。授权完成后窗口会自动关闭。</p>
  </div>
  {#snippet footer()}
    <button use:glassButton class="btn btn-secondary" onclick={closeMs}>取消登录</button>
    {#if msError}
      <button use:glassButton={'tinted'} class="btn btn-primary" onclick={startMicrosoftLogin} disabled={msLoading}>重新获取设备码</button>
    {/if}
  {/snippet}
</Modal>

<style>
  .tip { color: var(--text-dim); font-size: 11.5px; margin: 9px 0 0; line-height: 1.55; }
  .device-login { display: flex; flex-direction: column; gap: 8px; }
  .step { font-size: 12.5px; color: var(--text-dim); }
  .link-line { display: flex; align-items: center; gap: 8px; }
  .link-line code { flex: 1; font-size: 12px; color: var(--primary); word-break: break-all; user-select: text; }
  .code-box {
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    padding: 11px 14px; border-radius: 8px;
    background: var(--bg-deep); border: 1px dashed rgba(74, 158, 255, 0.45);
  }
  .code { font-family: Consolas, monospace; font-size: 24px; font-weight: 700; letter-spacing: 4px; color: var(--primary); user-select: text; }
  .poll-state { font-size: 11.5px; color: var(--text-dim); min-height: 20px; display: flex; align-items: center; }
  .err { color: var(--err); }
</style>
