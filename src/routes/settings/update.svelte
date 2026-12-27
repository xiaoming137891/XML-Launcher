<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import Confirm from '$lib/components/Confirm.svelte';
  import { slideSwitch } from '$lib/fluid-controls';
  import { goto } from '$app/navigation';
  import { gameChannels, gameDownloadUrl, gameUpdates, setGameReminder, dismissGameReminder } from '$lib/gameUpdates';
  import { open } from '@tauri-apps/plugin-dialog';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import MyCard from '$lib/components/MyCard.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import ProgressBar from '$lib/components/ProgressBar.svelte';
  import { call, CMD, fmtSize } from '$lib/api';
  import { APP_NAME, APP_VERSION } from '$lib/version';
  import { hint } from '$lib/stores/hint';
  import {
    updates, loadUpdateConfig, saveUpdateConfig, checkForUpdate,
    downloadUpdate, installUpdate, publishUpdate
  } from '$lib/stores/updates.svelte';

  let readingVersion = $state(false);
  const busy = $derived(readingVersion || Boolean(updates.task));
  const latest = $derived(updates.latest);
  const progress = $derived(updates.progress);
  let repository = $derived(updates.config?.repository ?? '');
  let mirror = $derived(updates.config?.mirror ?? '');
  let autoCheck = $derived(updates.config?.auto_check ?? true);
  const dirty = $derived(
    repository.trim() !== updates.config?.repository ||
    mirror.trim() !== updates.config?.mirror ||
    autoCheck !== updates.config?.auto_check
  );
  const hasUpdateAction = $derived(!dirty && !updates.noRelease && latest?.available && updates.task !== 'checking');
  let confirmInstall = $state(false);
  let confirmPublish = $state(false);
  let path = $state('');
  let version = $state('');
  let versionError = $state('');
  let notes = $state('');
  let token = $state('');

  function visit(url: string) {
    if (!url.startsWith('https://github.com/')) return;
    openUrl(url).catch(() => hint('error', `无法打开浏览器，请手动访问 ${url}`));
  }

  async function save() {
    if (!await saveUpdateConfig(repository.trim(), autoCheck, mirror.trim())) return false;
    repository = updates.config?.repository ?? '';
    mirror = updates.config?.mirror ?? '';
    hint('success', '已保存更新设置');
    return true;
  }

  async function check() {
    if (dirty && !await save()) return;
    await checkForUpdate();
  }

  async function pickExe() {
    if (busy) return;
    readingVersion = true;
    try {
      const picked = await open({
        title: '选择要发布的 XML.exe',
        multiple: false,
        directory: false,
        filters: [{ name: '启动器', extensions: ['exe'] }]
      });
      if (typeof picked !== 'string') return;
      path = picked;
      version = '';
      versionError = '';
      updates.publishedUrl = '';
      const result = await call<string>(CMD.updateBuildVersion, { path });
      if (result.code === 200 && result.data) version = result.data;
      else versionError = result.msg || '无法读取程序版本，请重新选择 XML.exe。';
    } catch {
      hint('error', '无法打开文件选择窗口');
    } finally {
      readingVersion = false;
    }
  }

  async function preview() {
    if (busy || !version || !path || !updates.config?.can_publish) return;
    if (dirty && !await save()) return;
    confirmPublish = true;
  }

  function publish() {
    confirmPublish = false;
    const repo = updates.config?.repository;
    if (!repo || !version || !path || busy || dirty) return;
    void publishUpdate({ repository: repo, path, version, notes: notes.trim(), token: token.trim() });
    token = '';
  }
</script>

{#if !updates.config}
  <MyCard title="启动器更新">
    {#if updates.error}
      <p class="error" role="alert">{updates.error}</p>
      <button use:glassButton class="btn btn-secondary" onclick={loadUpdateConfig}>重新读取</button>
    {:else}
      <p class="muted" role="status">正在读取更新设置…</p>
    {/if}
  </MyCard>
{:else}
  <MyCard title={`${APP_NAME} v${APP_VERSION}`} subtitle="GitHub Releases">
    {#snippet actions()}
      <button use:glassButton={'tinted'} class="btn" class:btn-primary={!hasUpdateAction} class:btn-secondary={hasUpdateAction} onclick={check} disabled={busy || !repository.trim()}>
        <NavIcon name="update" size={14} />
        {updates.task === 'checking' ? '检查中…' : dirty ? '保存并检查更新' : '检查更新'}
      </button>
    {/snippet}
    {#if updates.task === 'checking'}
      <p class="muted" role="status">正在检查更新…</p>
    {:else if !repository.trim()}
      <p class="muted">请在下方填写 XML 的 GitHub 仓库地址。</p>
    {:else if dirty}
      <p class="muted" role="status">更新设置已更改，保存后生效。</p>
    {:else if updates.noRelease}
      <p class="muted" role="status">仓库已连接，暂无正式版本。</p>
    {:else if latest}
      {#if latest.available}
        <div class="release">
          <div class="row gap-12">
            <strong class="title" role="status">发现新版本 v{latest.version}</strong>
            <span class="muted">完整程序 {fmtSize(latest.size)}</span>
          </div>
          {#if !updates.verified && !progress}
            <div class="row gap-12">{#if latest.delta_size}<strong>增量补丁 · {fmtSize(latest.delta_size)}</strong><span class="muted">预计节省 {((1-latest.delta_size/latest.size)*100).toFixed(1)}% 流量</span>{:else}<span class="muted">本次下载完整程序，保留游戏、服务器和设置。</span>{/if}</div>
          {/if}
          {#if latest.notes}<div class="notes">{latest.notes}</div>{/if}
          {#if progress}
            <div role="status">{progress.stage==='merge'?'正在合成并核验新版程序…':progress.stage==='patch'?'正在下载增量补丁…':progress.stage==='fallback'?'正在切换到完整包…':'正在下载完整程序…'}</div>
            <ProgressBar percent={100 * progress.received / (progress.total || latest.size)}
              label={progress.received >= progress.total && progress.total > 0
                ? '正在校验文件…'
                : `${fmtSize(progress.received)} / ${fmtSize(progress.total || latest.size)}　·　${fmtSize(progress.speed)}/s`} />
          {:else if updates.verified}
            <div class="row gap-12">
              <button use:glassButton={'tinted'} class="btn btn-primary" disabled={busy} onclick={() => (confirmInstall = true)}>
                {updates.task === 'installing' ? '正在重启…' : '安装并重启'}
              </button>
              <span class="success" role="status">文件已通过签名和完整性校验</span>
            </div>
          {:else}
            <div class="row gap-12">
              <button use:glassButton={'tinted'} class="btn btn-primary" disabled={busy} onclick={()=>downloadUpdate()}>下载更新</button>
              {#if latest.delta_size}<button use:glassButton class="btn btn-secondary" disabled={busy} onclick={()=>downloadUpdate(true)}>使用完整包</button>{/if}
              <span class="muted">下载后自动校验，由你确认安装。</span>
            </div>
          {/if}
        </div>
      {:else}
        <p class="success" role="status">当前已是最新版本。</p>
      {/if}
    {:else}
      <p class="muted">启动器会验证更新签名和文件完整性，安装前会请你确认。</p>
    {/if}
  </MyCard>

  <MyCard title="更新设置">
    <div class="fields">
      <div class="field">
        <label for="repository">仓库地址</label>
        <input id="repository" class="input grow" disabled={busy} bind:value={repository}
          spellcheck="false" placeholder="用户名/仓库名 或 GitHub 仓库链接" />
        {#if updates.config.can_publish && !repository.trim()}
          <button class="btn btn-text btn-sm" onclick={() => visit('https://github.com/new')}>
            创建公开仓库 <NavIcon name="external" size={14} />
          </button>
        {/if}
      </div>
      <div class="field">
        <label for="mirror">更新镜像</label>
        <input id="mirror" class="input grow" disabled={busy} bind:value={mirror} type="url"
          spellcheck="false" aria-describedby="mirror-help" placeholder="自动选择（可填写自定义 HTTPS 地址）" />
      </div>
      <p id="mirror-help" class="muted">留空时，XML 自动选择内置镜像和 GitHub 中较快的线路，其他仓库直连 GitHub。填写自定义镜像后优先使用该地址，失败时切回 GitHub。</p>
      <div class="row gap-12">
        <label class="row gap-8 grow">
          <input type="checkbox" role="switch" use:slideSwitch bind:checked={autoCheck} disabled={busy} /> 启动时自动检查更新
        </label>
        <button use:glassButton class="btn btn-secondary" onclick={save} disabled={busy || !dirty}>
          {updates.task === 'saving' ? '保存中…' : '保存设置'}
        </button>
      </div>
    </div>
  </MyCard>

  {#if updates.error}
    <div class="card error" role="alert">{updates.error}</div>
  {/if}

  {#if updates.config.can_publish}
    <MyCard title="发布启动器更新" collapsible collapsed>
      <div class="fields">
        <div class="field">
          <span>程序文件</span>
          <button use:glassButton class="btn btn-secondary" onclick={pickExe} disabled={busy}>选择 EXE</button>
          <span class="truncate muted" title={path}>{path || '选择新构建的 XML.exe'}</span>
        </div>
        <div class="field">
          <span>新版本号</span>
          {#if versionError}
            <span class="error" role="alert">{versionError}</span>
          {:else if version}
            <strong role="status" id="version">v{version}</strong>
          {:else}
            <span class="muted">{readingVersion ? '正在读取程序版本…' : '选择程序后自动读取'}</span>
          {/if}
        </div>
        <div class="field">
          <label for="notes">更新说明</label>
          <textarea id="notes" class="input grow" rows="3" bind:value={notes} disabled={busy}
            placeholder="将显示在 GitHub 和用户的更新提示中"></textarea>
        </div>
        <div class="field">
          <label for="token">访问令牌</label>
          <input id="token" class="input grow" type="password" autocomplete="off" spellcheck="false"
            bind:value={token} disabled={busy} placeholder="仅本次使用，留空读取 GH_TOKEN 或 GITHUB_TOKEN" />
        </div>
        <p class="muted">令牌需有目标仓库的 Contents 读写权限。请按 PCL 使用指南公开修改版源代码并保留原作者署名。</p>
        <div class="row gap-12">
          <button use:glassButton class="btn btn-secondary" onclick={preview}
            disabled={busy || !path || !repository.trim() || !version}>
            {updates.task === 'publishing' ? '正在发布…' : '预览并发布'}
          </button>
          {#if updates.publishedUrl}
            <span class="success" role="status">发布成功</span>
            <button class="btn btn-text" onclick={() => visit(updates.publishedUrl)}>
              查看已发布版本 <NavIcon name="external" size={14} />
            </button>
          {/if}
        </div>
      </div>
    </MyCard>
  {/if}
{/if}

<MyCard title="Minecraft 更新提醒" subtitle="打开启动器时检查游戏版本。首次检查只记录版本，之后有新版时在启动页提醒。">
  {#each gameChannels as channel (channel.key)}
    {@const preference = $gameUpdates[channel.key]}
    {@const id = preference.latest?.id}
    <div class="reminder">
      <label>
        <input type="checkbox" role="switch" use:slideSwitch checked={preference.enabled}
          onchange={(e) => setGameReminder(channel.key, e.currentTarget.checked)} />
        {channel.label}更新提醒
      </label>
      {#if id}
        <button class="btn btn-text btn-sm" aria-label={'查看' + channel.label + ' ' + id + ' 的下载选项'}
          onclick={async () => {
            await goto(gameDownloadUrl(id));
            dismissGameReminder(channel.key);
          }}>查看 {id}</button>
      {/if}
    </div>
  {/each}
</MyCard>

<MyCard title="原版 PCL">
  {#snippet actions()}
    <button class="btn btn-text btn-sm" onclick={() => visit('https://github.com/Meloong-Git/PCL')}>
      查看原版更新 <NavIcon name="external" size={14} />
    </button>
  {/snippet}
  <p class="muted">在浏览器中查看龙腾猫跃的原版仓库。原版与 XML 独立更新。</p>
</MyCard>

<Confirm open={confirmInstall} title="安装更新并重启？"
  description="将关闭启动器并安装 v{latest?.version}。请先保存未完成的操作。"
  confirmLabel="安装并重启" disabled={busy}
  onCancel={() => (confirmInstall = false)} onConfirm={() => { confirmInstall = false; void installUpdate(); }} />

<Modal open={confirmPublish} title="确认公开发布？" width={520} onClose={() => (confirmPublish = false)}>
  将在 GitHub 仓库 <strong>{updates.config?.repository}</strong> 公开发布 {APP_NAME} v{version}。
  <p>{path}</p>
  {#if notes.trim()}<div class="notes">{notes.trim()}</div>{/if}
  <p class="muted">将上传包含仓库地址的 XML.exe 副本和签名清单。请确认已移除敏感信息并满足 PCL 的署名和源码公开要求。</p>
  {#snippet footer()}
    <button use:glassButton class="btn btn-secondary" onclick={() => (confirmPublish = false)}>返回修改</button>
    <button use:glassButton={'tinted'} class="btn btn-primary" disabled={busy} onclick={publish}>确认发布</button>
  {/snippet}
</Modal>

<style>
  .reminder, .reminder label { display: flex; align-items: center; gap: var(--space-sm); }
  .reminder { flex-wrap: wrap; font-size: var(--fs-label); }
  .reminder label { flex: 1 0 fit-content; min-height: max(40px, 2em); cursor: pointer; }
  .reminder .btn { white-space: normal; overflow-wrap: anywhere; }
  @media (pointer: coarse) { .reminder label { min-height: 44px; } }
  .fields, .release { display: flex; flex-direction: column; gap: var(--space-md); font-size: var(--fs-label); }
  .fields { margin-top: 6px; }
  .field { display: flex; gap: 12px; align-items: center; min-width: 0; }
  .field > :first-child { flex: 0 0 max(70px, 4.5em); }
  .field textarea { height: auto; min-height: 68px; padding: 6px 9px; resize: vertical; }
  #mirror-help { margin-top: -5px; font-size: var(--fs-caption); }
  input[type='checkbox'] { margin: 0; }
  .title { font-size: var(--fs-heading); line-height: var(--lh-heading); color: var(--primary-dim); }
  .notes {
    white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; line-height: 1.7;
    background: var(--pcl-hover); padding: 10px 14px; border-radius: 4px;
  }
  .muted, .success, .error { font-size: var(--fs-label); line-height: var(--lh-body); margin: 0; }
  .muted { color: var(--text-dim); }
  .success { color: var(--ok); }
  .error { color: var(--err); overflow-wrap: anywhere; user-select: text; }
  .card.error { padding: 12px 20px; }
</style>
