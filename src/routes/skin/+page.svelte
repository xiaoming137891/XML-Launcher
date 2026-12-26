<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import Confirm from '$lib/components/Confirm.svelte';
  import { slideSwitch } from '$lib/fluid-controls';
  import { selection as slideSelection } from '$lib/selection';
  import { onMount, onDestroy } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import { goto } from '$app/navigation';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  import SmallAction from '$lib/components/SmallAction.svelte';
  import AccountAvatar from '$lib/components/AccountAvatar.svelte';
  import SkinPreview from '$lib/SkinPreview.svelte';
  import { call, CMD } from '$lib/api';
  import type { AccountSkin, CapeEntry, DefaultSkin, SkinEntry } from '$lib/types';
  import { currentAccount, hint } from '$lib/stores/app';
  import { defaultSkinDataUrl, randomSkinDataUrl } from '$lib/skin-utils';
  import { createSkinThumbnails } from '$lib/skin-thumbnails';
  import type { SkinModel, SkinModelChoice } from '$lib/skin-pixels';
  import type { SkinVoxelStatus } from '$lib/skin-scene';

  type SkinMode = 'random-steve' | 'random-alex' | 'official' | 'local';

  interface LibraryItem {
    id: string;
    name: string;
    data: string;
    slimData?: string;
    model: SkinModelChoice;
    kind: 'default' | 'local';
    file?: string;
  }

  let skins = $state<SkinEntry[]>([]);
  let defaults = $state<DefaultSkin[]>([]);
  let capes = $state<CapeEntry[]>([]);
  let currentSkin = $state('');
  let cape = $state('');
  let modelChoice = $state<SkinModelChoice>('classic');
  let detectedModel = $state<SkinModel | null>(null);
  const model = $derived(modelChoice === 'auto' ? detectedModel ?? 'classic' : modelChoice);
  let mode = $state<SkinMode>('local');
  let selectedId = $state('');
  let selectedSkinFile = $state('');
  let selectedCapeFile = $state('');
  let renameValue = $state('');
  const reduced = new MediaQuery('(prefers-reduced-motion: reduce)');
  let autoRotate = $state(false);
  let voxelized = $state(false);
  let preserveOuter = $state(false);
  let voxelStatus = $state<SkinVoxelStatus | null>(null);
  let dragOver = $state(false);
  let importing = $state(false);
  let savingLibrary = $state(false);
  let applying = $state(false);
  let refreshing = $state(false);
  let accountSkin = $state<AccountSkin | null>(null);
  let preview = $state<any>(null);
  const { observe: showThumbnail, destroy: destroyThumbnails } = createSkinThumbnails();

  let mounted = false;
  let lastAccountId = '';
  let lastAnnouncedMessage = '';
  let previewRevision = 0;
  let readingSkin = $state(false);

  const account = $derived($currentAccount);
  const isMicrosoft = $derived(account?.kind === 'microsoft');
  const isRandom = $derived(mode === 'random-steve' || mode === 'random-alex');
  const libraryItems = $derived.by((): LibraryItem[] => {
    const out: LibraryItem[] = [];
    for (const d of defaults) {
      const itemModel = d.model === 'slim' ? 'slim' : 'classic';
      out.push({
        id: d.id,
        name: d.name,
        data: d.data,
        slimData: d.slim_data,
        model: itemModel,
        kind: 'default'
      });
    }
    if (defaults.length === 0) {
      const data = defaultSkinDataUrl();
      out.push({
        id: 'fallback-steve',
        name: 'Steve',
        data,
        slimData: data,
        model: 'classic',
        kind: 'default'
      });
      out.push({
        id: 'fallback-alex',
        name: 'Alex',
        data,
        slimData: data,
        model: 'slim',
        kind: 'default'
      });
    }
    for (const s of skins) {
      out.push({
        id: `local:${s.file}`,
        name: s.name || '未命名皮肤',
        data: s.data,
        model: 'auto',
        kind: 'local',
        file: s.file
      });
    }
    return out;
  });
  const selectedItem = $derived(libraryItems.find((item) => item.id === selectedId) || null);
  const canApply = $derived(
    !!account &&
      mode !== 'official' &&
      (isRandom ? !!currentSkin : !!selectedItem && !!currentSkin)
  );

  const modeLabel = $derived(
    mode === 'random-steve'
      ? '随机 Steve'
      : mode === 'random-alex'
        ? '随机 Alex'
        : mode === 'official'
          ? '正版皮肤'
          : '本地皮肤'
  );

  onMount(async () => {
    currentSkin = defaultSkinDataUrl();
    mounted = true;
    lastAccountId = account?.id ?? '';
    window.addEventListener('skin-import-path', onSkinPath);
    const revision = previewRevision;
    await Promise.all([refreshLibrary(), loadDefaults()]);
    if (mounted && account && revision === previewRevision) await loadAccountSkin();
  });

  async function loadDefaults() {
    const r = await call<DefaultSkin[]>(CMD.listDefaultSkins);
    if (r.code === 200 && r.data) defaults = r.data;
  }

  function notifySkinUpdated() {
    window.dispatchEvent(new CustomEvent('skin-updated', { detail: account?.id ?? '' }));
  }

  onDestroy(() => {
    mounted = false;
    destroyThumbnails();
    window.removeEventListener('skin-import-path', onSkinPath);
  });

  $effect(() => {
    const id = account?.id ?? '';
    if (!mounted || id === lastAccountId) return;
    lastAccountId = id;
    void loadAccountSkin();
  });

  function onSkinPath(event: Event) {
    const path = (event as CustomEvent<string>).detail;
    if (path) void importSkinPath(path);
  }

  async function refreshLibrary() {
    const [s, c] = await Promise.all([
      call<SkinEntry[]>(CMD.listSkins),
      call<CapeEntry[]>(CMD.listCapes)
    ]);
    if (s.code === 200 && s.data) skins = s.data;
    if (c.code === 200 && c.data) capes = c.data;
    if (selectedSkinFile && !skins.some((x) => x.file === selectedSkinFile)) {
      selectedSkinFile = '';
      if (selectedId.startsWith('local:')) selectedId = '';
    }
    if (selectedCapeFile && !capes.some((x) => x.file === selectedCapeFile)) {
      selectedCapeFile = '';
    }
  }

  function applyAccountSkin(data: AccountSkin) {
    accountSkin = data;
    currentSkin = data.skin || defaultSkinDataUrl();
    modelChoice = data.model === 'slim' ? 'slim' : 'classic';
    detectedModel = null;
    cape = data.cape || '';
    selectedSkinFile = data.skin_file || '';
    selectedCapeFile = data.cape_file || '';
    selectedId = selectedSkinFile ? `local:${selectedSkinFile}` : '';
    mode = data.source === 'microsoft' ? 'official' : 'local';
    const entry = skins.find((x) => x.file === selectedSkinFile);
    renameValue = entry?.name || '';
    if (data.message && data.message !== lastAnnouncedMessage) {
      lastAnnouncedMessage = data.message;
      hint('info', data.message);
    }
  }

  // 账号读取可能晚于用户的新选择返回，旧响应不能把预览切回去。
  function changePreview() {
    readingSkin = false;
    return ++previewRevision;
  }

  async function loadAccountSkin() {
    const revision = changePreview();
    if (!account) {
      accountSkin = null;
      return;
    }
    const accountId = account.id;
    readingSkin = true;
    const r = await call<AccountSkin>(CMD.getAccountSkin, { accountId, refresh: false });
    if (!mounted || revision !== previewRevision || account?.id !== accountId) return;
    readingSkin = false;
    if (r.code !== 200 || !r.data) {
      hint('error', r.msg || '读取皮肤失败，请刷新皮肤缓存');
      return false;
    }
    applyAccountSkin(r.data);
    return true;
  }

  async function chooseMode(next: SkinMode) {
    if (next === 'random-steve' || next === 'random-alex') {
      changePreview();
      modelChoice = next === 'random-alex' ? 'slim' : 'classic';
      detectedModel = null;
      currentSkin = randomSkinDataUrl(modelChoice);
      selectedSkinFile = '';
      selectedId = '';
      renameValue = '';
      mode = next;
      return;
    }
    if (next === 'official') {
      if (!account) {
        hint('info', '请先在设置中添加账号');
        return;
      }
      if (!isMicrosoft) {
        hint('info', '离线账号没有正版皮肤，请使用本地或随机皮肤');
        return;
      }
      // 保留当前可操作的预览，直到新皮肤确实可用。
      const loaded = await loadAccountSkin();
      if (loaded && accountSkin && accountSkin.source !== 'microsoft') {
        hint('info', accountSkin.message || '暂时无法读取正版皮肤');
      }
      return;
    }
    mode = 'local';
    if (!selectedId && skins.length > 0) {
      selectSkin(skins[0]);
    } else if (!selectedId && libraryItems.length > 0) {
      selectLibraryItem(libraryItems[0]);
    } else {
      changePreview();
      const drop = document.getElementById('skin-import');
      drop?.focus({ preventScroll: true });
      drop?.scrollIntoView({ behavior: 'instant', block: 'nearest' });
    }
  }

  function selectSkin(entry: SkinEntry) {
    selectLibraryItem({
      id: `local:${entry.file}`, kind: 'local', file: entry.file,
      name: entry.name, data: entry.data, model: 'auto'
    });
  }

  function selectLibraryItem(item: LibraryItem) {
    changePreview();
    if (selectedId !== item.id || mode !== 'local') {
      modelChoice = item.model;
      detectedModel = null;
    }
    selectedId = item.id;
    selectedSkinFile = item.kind === 'local' ? item.file || '' : '';
    currentSkin =
      modelChoice === 'slim' && item.slimData ? item.slimData : item.data;
    renameValue = item.kind === 'local' ? item.name : '';
    mode = 'local';
  }

  function moveInLibrary(e: KeyboardEvent) {
    if (e.altKey || e.ctrlKey || e.metaKey || e.isComposing ||
        !['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(e.key)) return;
    const card = e.currentTarget as HTMLButtonElement;
    const grid = card.parentElement!;
    const cards = Array.from(grid.querySelectorAll<HTMLButtonElement>('.skin-card'));
    const columns = getComputedStyle(grid).gridTemplateColumns.split(' ').length;
    const index = cards.indexOf(card);
    const targets: Record<string, number> = {
      ArrowLeft: index - 1, ArrowRight: index + 1,
      ArrowUp: index - columns, ArrowDown: index + columns,
      Home: 0, End: cards.length - 1
    };
    e.preventDefault();
    cards[targets[e.key]]?.focus();
  }

  function setPreviewModel(next: SkinModelChoice) {
    changePreview();
    modelChoice = next;
    if (selectedItem?.kind === 'default') {
      currentSkin =
        next === 'slim' && selectedItem.slimData
          ? selectedItem.slimData
          : selectedItem.data;
    }
  }

  function selectCape(entry: CapeEntry) {
    changePreview();
    selectedCapeFile = entry.file;
    cape = entry.data;
  }

  function removeCape() {
    changePreview();
    selectedCapeFile = '';
    cape = '';
    hint('info', '已从预览移除披风，点击“应用到账号”后保存');
  }

  async function importSkinPath(path: string) {
    if (importing) return;
    importing = true;
    try {
      const r = await call<SkinEntry>(CMD.importSkin, { path, name: '' });
      if (r.code === 200 && r.data) {
        await refreshLibrary();
        selectSkin(r.data);
        hint('success', `皮肤已导入：${r.data.name}`);
      } else {
        hint('error', r.msg || '皮肤导入失败');
      }
    } finally {
      importing = false;
    }
  }

  async function pickSkinFile() {
    try {
      const picked = await openDialog({
        multiple: false,
        directory: false,
        title: '选择 PNG 皮肤（64×64 / 64×32）',
        filters: [{ name: 'PNG 皮肤', extensions: ['png'] }]
      });
      const path = Array.isArray(picked) ? picked[0] : picked;
      if (path) await importSkinPath(path);
    } catch (e) {
      hint('error', `选择皮肤失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }

  async function pickCapeFile() {
    try {
      const picked = await openDialog({
        multiple: false,
        directory: false,
        title: '选择 PNG 披风（64×32 / 22×17）',
        filters: [{ name: 'PNG 披风', extensions: ['png'] }]
      });
      const path = Array.isArray(picked) ? picked[0] : picked;
      if (!path) return;
      const r = await call<CapeEntry>(CMD.importCape, { path, name: '' });
      if (r.code === 200 && r.data) {
        await refreshLibrary();
        selectCape(r.data);
        hint('success', `披风已导入：${r.data.name}`);
      } else {
        hint('error', r.msg || '披风导入失败');
      }
    } catch (e) {
      hint('error', `选择披风失败：${e instanceof Error ? e.message : String(e)}`);
    }
  }

  async function renameSelectedSkin() {
    if (!selectedSkinFile) return;
    const name = renameValue.trim();
    if (!name) {
      hint('error', '请输入新的皮肤名称');
      return;
    }
    const r = await call<SkinEntry>(CMD.renameSkin, {
      file: selectedSkinFile,
      name
    });
    if (r.code === 200 && r.data) {
      const oldFile = selectedSkinFile;
      await refreshLibrary();
      selectedSkinFile = r.data.file;
      selectedId = `local:${r.data.file}`;
      currentSkin = r.data.data;
      renameValue = r.data.name;
      if (accountSkin?.skin_file === oldFile) {
        await loadAccountSkin();
      }
      notifySkinUpdated();
      hint('success', '皮肤已重命名');
    } else {
      hint('error', r.msg || '重命名失败');
    }
  }

  let deleteItem = $state<{kind:'skin'|'cape', file:string, name:string} | null>(null);

  function confirmRemoval() {
    const item = deleteItem;
    deleteItem = null;
    if (!item) return;
    if (item.kind === 'skin' && item.file === selectedSkinFile) void deleteSelectedSkin();
    if (item.kind === 'cape' && item.file === selectedCapeFile) void deleteSelectedCape();
  }

  async function deleteSelectedSkin() {
    if (!selectedSkinFile) return;
    const r = await call(CMD.deleteSkin, { file: selectedSkinFile });
    if (r.code === 200) {
      selectedSkinFile = '';
      selectedId = '';
      renameValue = '';
      await refreshLibrary();
      if (account) await loadAccountSkin();
      notifySkinUpdated();
      hint('success', '皮肤已删除');
    } else {
      hint('error', r.msg || '删除失败');
    }
  }

  async function deleteSelectedCape() {
    if (!selectedCapeFile) return;
    const r = await call(CMD.deleteCape, { file: selectedCapeFile });
    if (r.code === 200) {
      selectedCapeFile = '';
      cape = '';
      await refreshLibrary();
      if (account) await loadAccountSkin();
      notifySkinUpdated();
      hint('success', '披风已删除');
    } else {
      hint('error', r.msg || '删除失败');
    }
  }

  async function useLibraryItem(item: LibraryItem, forcedModel?: SkinModel) {
    if (!account) {
      hint('info', '请先在设置中添加账号');
      return;
    }
    if (applying) return;
    const revision = previewRevision;
    const accountId = account.id;
    applying = true;
    try {
      const targetModel = forcedModel ?? (modelChoice === 'auto' && !detectedModel
        ? await import('$lib/skin-pixels').then(({ inspectSkinModel }) => inspectSkinModel(item.data))
        : model);
      if (!mounted || revision !== previewRevision || account?.id !== accountId) return;
      const r =
        item.kind === 'default'
          ? await call<AccountSkin>(CMD.applySkinData, {
              accountId,
              data:
                targetModel === 'slim' && item.slimData ? item.slimData : item.data,
              model: targetModel,
              cape: selectedCapeFile,
              name: item.name
            })
          : await call<AccountSkin>(CMD.applySkin, {
              accountId,
              file: item.file || '',
              model: targetModel,
              cape: selectedCapeFile,
              generatedPng: '',
              generatedName: ''
            });
      if (r.code === 200 && r.data) {
        await refreshLibrary();
        if (revision === previewRevision) {
          applyAccountSkin(r.data);
        }
        notifySkinUpdated();
        hint(
          'success',
          isMicrosoft ? '皮肤已通过微软官方接口应用' : '皮肤已绑定到当前离线账号'
        );
      } else {
        hint('error', r.msg || '应用皮肤失败');
      }
    } catch (error) {
      hint('error', `无法识别皮肤型号。${error instanceof Error ? error.message : ''}`);
    } finally {
      applying = false;
    }
  }

  async function copyLibraryItem(item: LibraryItem) {
    if (savingLibrary) return;
    savingLibrary = true;
    try {
      const data =
        item.kind === 'default' && item.model === 'slim' && item.slimData
          ? item.slimData
          : item.data;
      const r = await call<SkinEntry>(CMD.saveSkinData, {
        data,
        name: `${item.name || '皮肤'} 副本`
      });
      if (r.code === 200 && r.data) {
        await refreshLibrary();
        selectSkin(r.data);
        hint('success', '已复制到皮肤库');
      } else {
        hint('error', r.msg || '复制皮肤失败');
      }
    } finally {
      savingLibrary = false;
    }
  }

  async function addCurrentToLibrary() {
    if (!currentSkin || savingLibrary) {
      if (!currentSkin) hint('info', '当前没有可保存的皮肤');
      return;
    }
    const existing = libraryItems.find(
      (item) => item.data === currentSkin || item.slimData === currentSkin
    );
    if (existing) {
      selectLibraryItem(existing);
      hint('info', '该皮肤已经在皮肤库中');
      return;
    }
    savingLibrary = true;
    try {
      const name = account?.name ? `${account.name} 的皮肤` : '当前皮肤';
      const r = await call<SkinEntry>(CMD.saveSkinData, {
        data: currentSkin,
        name
      });
      if (r.code === 200 && r.data) {
        await refreshLibrary();
        selectSkin(r.data);
        hint('success', '已添加到皮肤库');
      } else {
        hint('error', r.msg || '添加到皮肤库失败');
      }
    } finally {
      savingLibrary = false;
    }
  }

  async function applyToAccount() {
    if (!account) {
      hint('info', '请先在设置中添加账号');
      return;
    }
    if (mode === 'official') {
      hint('info', '当前正在预览正版皮肤，无需重复上传');
      return;
    }
    if (isRandom) {
      const revision = previewRevision;
      applying = true;
      try {
        const r = await call<AccountSkin>(CMD.applySkin, {
          accountId: account.id,
          file: '',
          model,
          cape: selectedCapeFile,
          generatedPng: currentSkin,
          generatedName: mode === 'random-alex' ? '随机 Alex 皮肤' : '随机 Steve 皮肤'
        });
        if (r.code === 200 && r.data) {
          await refreshLibrary();
          if (revision === previewRevision) applyAccountSkin(r.data);
          notifySkinUpdated();
          hint(
            'success',
            isMicrosoft ? '皮肤已通过微软官方接口应用' : '皮肤已绑定到当前离线账号'
          );
        } else {
          hint('error', r.msg || '应用皮肤失败');
        }
      } finally {
        applying = false;
      }
      return;
    }
    if (selectedItem) {
      await useLibraryItem(selectedItem);
      return;
    }
    hint('error', '请先从皮肤库选择或导入一个皮肤');
  }

  async function refreshCache() {
    if (!account) {
      hint('info', '请先在设置中添加账号');
      return;
    }
    const revision = changePreview();
    refreshing = true;
    try {
      const r = await call<AccountSkin>(CMD.refreshSkinCache, { accountId: account.id });
      if (r.code === 200 && r.data) {
        if (revision === previewRevision) applyAccountSkin(r.data);
        notifySkinUpdated();
        hint('success', r.data.message || '皮肤缓存已刷新');
      } else {
        hint('error', r.msg || '刷新皮肤缓存失败');
      }
    } finally {
      refreshing = false;
    }
  }

  function resetView() {
    preview?.resetView?.();
  }
</script>

<div class="pcl-pane">
  <div class="skin-page">
    <div class="preview-col">
      <MyCard title="皮肤预览">
        {#snippet actions()}
          <div class="models" role="group" aria-label="皮肤手臂模型" use:slideSelection>
            {#if selectedItem?.kind === 'local'}
              <button aria-pressed={modelChoice === 'auto'} onclick={() => setPreviewModel('auto')}>自动</button>
            {/if}
            <button aria-pressed={modelChoice === 'classic'} onclick={() => setPreviewModel('classic')}>Steve</button>
            <button aria-pressed={modelChoice === 'slim'} onclick={() => setPreviewModel('slim')}>Alex</button>
          </div>
        {/snippet}
        <div class="preview-stage" title="拖动或方向键旋转，滚轮或加减键缩放，Home 键重置视角">
          <SkinPreview bind:this={preview} skin={currentSkin} cape={cape} model={modelChoice}
            {autoRotate} {voxelized} {preserveOuter}
            onModel={resolved => { if (modelChoice === 'auto') detectedModel = resolved; }}
            onVoxelStatus={status => voxelStatus = status} />
        </div>
        <div class="preview-foot">
          <span role="status">{readingSkin ? '正在读取账号皮肤…' : modelChoice === 'auto' && !detectedModel
            ? `${modeLabel} · 自动识别手臂`
            : `${modeLabel} · ${model === 'slim' ? '纤细手臂' : '粗手臂'}`}</span>
          <SmallAction label="重置视角" onclick={resetView} />
        </div>
        <div class="current-actions">
          <label class="check-inline">
            <input type="checkbox" role="switch" use:slideSwitch disabled={reduced.current} checked={autoRotate && !reduced.current}
              onchange={(e) => (autoRotate = e.currentTarget.checked)} />
            {reduced.current ? '自动旋转（已减少动态）' : '自动旋转'}
          </label>
          <SmallAction label={savingLibrary ? '保存中…' : '添加到皮肤库'} icon="add"
            disabled={savingLibrary || !currentSkin} onclick={addCurrentToLibrary} />
        </div>
        <div class="layer-actions">
          <label class="check-inline">
            <input type="checkbox" role="switch" use:slideSwitch bind:checked={voxelized} />
            立体外层
          </label>
          <label class="check-inline">
            <input type="checkbox" role="switch" use:slideSwitch bind:checked={preserveOuter}
              aria-describedby="preserve-outer-help" />
            保留原始外层
          </label>
        </div>
        <p class="tip" id="preserve-outer-help">适用于纹理被清除的 64×64 不透明皮肤。只影响预览。</p>
        {#if voxelized && voxelStatus !== 'shown'}
          <p class="tip" role="status">
            {voxelStatus === 'empty' ? '当前皮肤没有可凸起的外层纹理。'
              : voxelStatus === 'unavailable' ? '立体外层暂不可用，已保留普通外层。'
              : '正在准备立体外层…'}
          </p>
        {/if}
      </MyCard>
    </div>

    <div class="side-col">
      <MyCard title="当前账号">
        <div class="account-line">
          <AccountAvatar account={account} size={42} />
          {#if account}
            <div class="account-info">
              <div class="account-name">{account.name}</div>
              <div class="account-kind">
                {isMicrosoft ? '微软正版账号 · 官方皮肤接口' : '离线账号 · 本地皮肤绑定'}
              </div>
            </div>
          {:else}
            <div class="account-info">
              <div class="account-name">未选择账号</div>
              <div class="account-kind">请先添加并选择一个账号</div>
            </div>
            <button use:glassButton class="btn btn-secondary btn-sm" onclick={() => goto('/settings?tab=account')}>去设置</button>
          {/if}
        </div>
        {#if accountSkin?.message}
          <p class="notice" role="status">{accountSkin.message}</p>
        {/if}
        <div class="apply-row">
          <button use:glassButton={'tinted'} class="btn btn-primary btn-sm" onclick={applyToAccount} disabled={applying || !canApply}>
            {applying ? '应用中…' : '应用到当前账号'}
          </button>
          <SmallAction label={refreshing ? '刷新中…' : '刷新皮肤缓存'} icon="refresh"
            onclick={refreshCache} disabled={refreshing || !account} />
        </div>
        {#if account}
          <p class="tip">{isMicrosoft ? '应用后会将皮肤上传至当前微软账号。' : '离线账号的皮肤仅用于本地绑定与启动器头像。'}</p>
        {/if}
      </MyCard>

      <MyCard title="皮肤模式" collapsible>
        <div class="mode-grid">
          <button aria-pressed={mode === 'random-steve'} onclick={() => chooseMode('random-steve')}>
            随机 Steve
          </button>
          <button aria-pressed={mode === 'random-alex'} onclick={() => chooseMode('random-alex')}>
            随机 Alex
          </button>
          <button aria-pressed={mode === 'official'} onclick={() => chooseMode('official')}>
            正版皮肤
          </button>
          <button aria-pressed={mode === 'local'} onclick={() => chooseMode('local')}>
            自定义
          </button>
        </div>
        {#if isRandom}<p class="tip">应用后会自动把随机皮肤保存到皮肤库。</p>{/if}
      </MyCard>

      <MyCard collapsible title="皮肤库" subtitle={`${libraryItems.length} 个皮肤 · 官方默认与本地导入`}>
        <div class="skin-library-grid">
          <button class="skin-card add-card" onclick={pickSkinFile} onkeydown={moveInLibrary} disabled={importing}>
            <span class="add-plus"><NavIcon name="add" size={19} /></span>
            <span class="add-label">{importing ? '导入中…' : '添加新皮肤'}</span>
          </button>
          {#each libraryItems as item (item.id)}
            <button
              class="skin-card"
              class:active={selectedId === item.id}
              aria-pressed={selectedId === item.id}
              onkeydown={moveInLibrary}
              onclick={() => selectLibraryItem(item)}
              title={`${item.name} · ${item.kind === 'default' ? '官方默认' : '本地皮肤'}`}
            >
              <span class="skin-card-view">
                <span class="skin-thumb fallback" aria-hidden="true" style={`--skin:url("${item.data}")`}></span>
                <span class="skin-thumb-render" aria-hidden="true"
                  use:showThumbnail={{ skin: item.model === 'slim' ? item.slimData || item.data : item.data, model: item.model }}></span>
              </span>
              <span class="skin-card-name truncate">{item.name}</span>
              <span class="skin-card-kind">{item.kind === 'default' ? '官方默认' : '本地'}</span>
            </button>
          {/each}
        </div>

        {#if selectedItem}
          <div class="library-item-actions">
            <div class="selected-item-head">
              <span class="truncate">{selectedItem.name}</span>
              <span class="chip">{model === 'slim' ? '纤细手臂' : '粗手臂'}</span>
            </div>
            <div class="library-action-row">
              <button use:glassButton
                class="btn btn-secondary btn-sm"
                onclick={() => useLibraryItem(selectedItem!)}
                disabled={applying || !account}
              >
                使用
              </button>
              <button use:glassButton
                class="btn btn-secondary btn-sm"
                onclick={() => copyLibraryItem(selectedItem!)}
                disabled={savingLibrary}
              >
                <NavIcon name="copy" size={13} />复制
              </button>
              <button
                class="btn btn-text btn-sm"
                onclick={() => useLibraryItem(selectedItem!, 'slim')}
                disabled={applying || !account}
              >
                使用纤细手臂
              </button>
            </div>
            {#if selectedItem.kind === 'local'}
              <div class="library-actions">
                <input
                  class="input grow"
                  bind:value={renameValue}
                  maxlength="40"
                  placeholder="皮肤名称"
                  aria-label="皮肤名称"
                  onkeydown={(e) => e.key === 'Enter' && !e.isComposing && !e.repeat && renameSelectedSkin()}
                />
                <button use:glassButton class="btn btn-secondary btn-sm" onclick={renameSelectedSkin}>重命名</button>
                <button class="btn btn-text btn-sm remove" onclick={() => deleteItem = {kind:'skin', file:selectedSkinFile, name:renameValue || selectedSkinFile}}><NavIcon name="delete" size={13} />删除</button>
              </div>
            {/if}
          </div>
        {:else}
          <p class="empty">
            还没有选中皮肤。点击上方卡片预览，或使用“添加新皮肤”导入 64×64 / 64×32 PNG。
          </p>
        {/if}
      </MyCard>

      <MyCard title="导入皮肤" subtitle="支持拖拽或文件选择器">
        <button
          id="skin-import"
          type="button"
          class="drop-zone"
          class:over={dragOver}
          disabled={importing}
          onclick={pickSkinFile}
          ondragover={(e) => {
            e.preventDefault();
            dragOver = true;
          }}
          ondragleave={() => (dragOver = false)}
          ondrop={(e) => {
            e.preventDefault();
            dragOver = false;
          }}
        >
          <span class="drop-title">{importing ? '正在导入…' : '拖入 PNG 皮肤，或点击选择文件'}</span>
          <span class="drop-sub">支持 64×64 / 64×32 PNG，损坏或尺寸不符会被拒绝</span>
        </button>
      </MyCard>

      <MyCard collapsible title="披风" subtitle="仅供本地预览，正版披风由 Minecraft 官方管理。">
        <div class="cape-current">
          {#if cape}
            <div class="cape-preview"><img src={cape} alt="" /></div>
          {:else}
            <div class="cape-empty">无披风</div>
          {/if}
          <div class="cape-actions">
            <button use:glassButton class="btn btn-secondary btn-sm" onclick={pickCapeFile}>导入披风 PNG</button>
            {#if cape}
              <button class="btn btn-text btn-sm" onclick={removeCape}>移除披风</button>
            {/if}
          </div>
        </div>
        {#if capes.length > 0}
          <div class="cape-list">
            {#each capes as c (c.file)}
              <button
                class="cape-item"
                class:active={selectedCapeFile === c.file}
                aria-pressed={selectedCapeFile === c.file}
                onclick={() => selectCape(c)}
                title={`${c.name} · ${c.width}×${c.height}`}
              >
                <img src={c.data} alt="" />
                <span>{c.name}</span>
              </button>
            {/each}
          </div>
          {#if selectedCapeFile}
            <button class="btn btn-text btn-sm remove cape-delete" onclick={() => deleteItem = {kind:'cape', file:selectedCapeFile, name:selectedCapeFile}}><NavIcon name="delete" size={13} />删除披风文件</button>
          {/if}
        {:else}
          <p class="tip">披风库为空。支持 64×32 / 22×17 的 PNG。</p>
        {/if}
      </MyCard>
    </div>
  </div>
</div>

<Confirm open={deleteItem !== null} title={deleteItem?.kind === 'cape' ? '删除披风？' : '删除皮肤？'}
  description="将永久删除本地文件「{deleteItem?.name}」。"
  confirmLabel="删除文件" onCancel={() => deleteItem = null} onConfirm={confirmRemoval} />

<style>
  .skin-page {
    display: grid;
    grid-template-columns: minmax(0, .88fr) minmax(0, 1.12fr);
    align-items: start;
    gap: var(--section-gap);
  }
  .preview-col { position: sticky; top: 0; min-width: 0; }
  .side-col { display: flex; flex-direction: column; gap: var(--section-gap); min-width: 0; container-type: inline-size; }
  .preview-stage {
    height: clamp(170px, calc(100vh - 305px), 520px);
    border-radius: 6px;
    background: var(--bg);
  }
  .preview-foot, .current-actions, .layer-actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: 8px;
    padding-top: 10px;
    color: var(--muted);
    font-size: var(--fs-caption);
  }
  .models { display: flex; align-items: center; gap: 3px; }
  .models button {
    padding: 4px 9px;
    border-radius: var(--radius-sm);
    font-size: var(--fs-label);
    line-height: var(--lh-heading);
  }
  .models button[aria-pressed="false"]:hover { background: var(--pcl-hover); }
  .models button[aria-pressed="true"] {
    color: var(--primary-dim);
    background: var(--pcl-active);
    box-shadow: inset 0 -2px currentColor;
  }
  @media (forced-colors: active) {
    .models button[aria-pressed="true"] { text-decoration: underline; }
  }
  .check-inline { display: flex; align-items: center; gap: 5px; font-size: min(17px, var(--fs-label)); color: var(--text); }
  .check-inline:has(input:enabled) { cursor: pointer; }
  .check-inline:active:has(input:enabled) { color: var(--primary); }
  .current-actions { margin-top: 9px; border-top: 1px solid var(--border); }
  .remove { color: var(--err); }

  .account-line { display: flex; align-items: center; gap: 10px; }
  .account-info { flex: 1; min-width: 0; }
  .account-name { font-size: var(--fs-body); font-weight: 600; overflow-wrap: anywhere; }
  .account-kind { font-size: var(--fs-caption); color: var(--muted); margin-top: 2px; }
  .apply-row { display: flex; align-items: center; gap: 8px; margin-top: 12px; flex-wrap: wrap; }
  .notice {
    margin: 10px 0 0;
    padding: 8px 10px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--warn) 10%, var(--content-solid));
    border: 1px solid color-mix(in srgb, var(--warn) 25%, var(--content-solid));
    color: var(--warn);
    font-size: var(--fs-label);
    line-height: 1.55;
  }
  .tip { color: var(--muted); font-size: var(--fs-label); line-height: 1.6; margin: 9px 0 0; }
  .empty { color: var(--muted); font-size: var(--fs-caption); margin: 4px 0; }

  .mode-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 7px; }
  @container (min-width: 445px) {
    .mode-grid { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  }
  .mode-grid button {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    padding: 0;
    font-size: min(17px, var(--fs-label));
  }
  .mode-grid button::before {
    content: '';
    flex: none;
    width: 14px;
    height: 14px;
    border: 1px solid currentColor;
    border-radius: 50%;
    color: var(--muted);
  }
  .mode-grid button:hover, .mode-grid button:hover::before { color: var(--primary); }
  .mode-grid button[aria-pressed="true"]::before {
    color: var(--primary);
    background: var(--primary);
    box-shadow: inset 0 0 0 3px var(--content-solid);
  }

  .drop-zone {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    min-height: 92px;
    padding: 14px;
    border: 1px dashed var(--border);
    border-radius: 8px;
    background: var(--bg-deep);
    cursor: pointer;
    width: 100%;
    --press-scale: .99;
  }
  .drop-zone:hover:not(:disabled),
  .drop-zone.over {
    border-color: var(--primary);
    background: var(--pcl-hover);
  }
  .drop-title { font-size: var(--fs-label); color: var(--text); }
  .drop-sub { font-size: var(--fs-caption); color: var(--muted); text-align: center; line-height: 1.5; }

  .skin-library-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(max(72px, calc(var(--fs-caption) * 5 + 12px)), 1fr));
    gap: var(--space-sm);
    max-height: min(52vh, 400px);
    overflow: auto;
    padding-right: 2px;
  }
  .skin-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    padding: 5px;
    border-radius: 7px;
    border: 1px solid transparent;
    background: var(--bg-deep);
    min-width: 0;
    text-align: center;
  }
  .skin-card:hover { border-color: var(--primary-dim); }
  .skin-card.active { box-shadow: inset 0 -3px var(--primary); border-color: var(--primary); background: var(--pcl-active); }
  .skin-card-view {
    position: relative;
    width: 100%;
    height: 96px;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
    border-radius: 5px;
    background: var(--bg);
  }
  .skin-thumb-render {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
  }
  .skin-card-view:has(.skin-thumb-render:global([data-thumbnail-ready])) .skin-thumb { visibility: hidden; }
  .skin-thumb-render :global(img) {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    display: block;
  }
  .skin-thumb.fallback {
    position: relative;
    width: 44px;
    height: 44px;
    border-radius: 6px;
    overflow: hidden;
    background-image: var(--skin);
    background-size: 800% 800%;
    background-position: 14.2857% 14.2857%;
    background-repeat: no-repeat;
    image-rendering: pixelated;
    background-color: var(--bg-deep);
  }
  .skin-thumb.fallback::after {
    content: '';
    position: absolute;
    inset: 0;
    background-image: var(--skin);
    background-size: 800% 800%;
    background-position: 71.4286% 14.2857%;
    background-repeat: no-repeat;
    image-rendering: pixelated;
  }
  .skin-card-name {
    width: 100%;
    text-align: center;
    font-size: var(--fs-caption);
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .skin-card-kind { font-size: var(--fs-caption); color: var(--muted); }
  .skin-card.active .skin-card-name { color: var(--primary); }
  .add-card { justify-content: center; min-height: 132px; border: 1px dashed var(--border); }
  .add-card:hover { border-color: var(--primary); background: var(--pcl-hover); }
  .add-plus { color: var(--primary); }
  .add-label { font-size: var(--fs-caption); color: var(--muted); line-height: 1.35; }
  .library-item-actions { margin-top: 9px; padding-top: 9px; border-top: 1px solid var(--border); }
  .selected-item-head { display: flex; align-items: center; gap: 7px; font-size: var(--fs-caption); font-weight: 600; min-width: 0; }
  .chip {
    flex: none;
    font-size: var(--fs-caption);
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--bg);
    color: var(--muted);
    font-weight: 400;
  }
  .library-action-row { display: flex; align-items: center; gap: 5px; flex-wrap: wrap; margin-top: 7px; }
  .library-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 7px; margin-top: 8px; }
  .library-actions .input { flex-basis: 9em; height: 30px; font-size: var(--fs-caption); }

  .cape-current { display: flex; align-items: center; gap: 12px; }
  .cape-preview,
  .cape-empty {
    width: 62px;
    height: 78px;
    flex: 0 0 62px;
    border-radius: 7px;
    overflow: hidden;
    background: var(--bg-deep);
    border: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .cape-preview img { width: 100%; height: 100%; object-fit: contain; image-rendering: pixelated; }
  .cape-empty { font-size: var(--fs-caption); color: var(--muted); }
  .cape-actions { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .cape-list {
    display: flex;
    gap: 6px;
    overflow-x: auto;
    margin-top: 10px;
    padding-bottom: 2px;
  }
  .cape-item {
    width: 58px;
    flex: 0 0 58px;
    padding: 5px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-deep);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
  }
  .cape-item img { width: 44px; height: 30px; object-fit: contain; image-rendering: pixelated; }
  .cape-item span {
    width: 100%;
    font-size: var(--fs-caption);
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: center;
  }
  .cape-item.active { border-color: var(--primary); }
  .cape-item.active span { color: var(--primary); }
  .cape-delete { margin-top: 6px; }

  @media (prefers-contrast: more) {
    .skin-card, .cape-item, .drop-zone, .notice { border-color: currentColor; }
    button[aria-pressed="true"] { box-shadow: inset 0 0 0 2px currentColor; }
  }
  @media (max-width: 790px) {
    .skin-page { grid-template-columns: 1fr; }
    .preview-col { position: static; }
    .preview-stage { height: 260px; }
  }
</style>
