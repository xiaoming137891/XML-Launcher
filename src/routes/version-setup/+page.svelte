<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import Confirm from '$lib/components/Confirm.svelte';
  import { selection as slideSelection } from '$lib/selection';
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { open, save } from '@tauri-apps/plugin-dialog';
  import { join } from '@tauri-apps/api/path';
  import { onDestroy } from 'svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  import { arrowFocus, navigatePane } from '$lib/motion';
  import Modal from '$lib/components/Modal.svelte';
  import LoadingSpinner from '$lib/components/LoadingSpinner.svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import VersionIcon from '$lib/components/VersionIcon.svelte';
  import SchematicManager from '$lib/SchematicManager.svelte';
  import InstanceOptions from './InstanceOptions.svelte';
  import LoaderCopy from './LoaderCopy.svelte';
  import WorldFiles from './WorldFiles.svelte';
  import VersionDialogs from '../version-manage/VersionDialogs.svelte';
  import { refreshVersions, selectVersion } from '$lib/version-selection';
  import { versionSubtitle } from '$lib/version-utils';
  import { call, CMD, fmtSize } from '$lib/api';
  import type { FolderEntry, LocalMod, GameState, ModUpdate } from '$lib/types';
  import { versions, currentVersion, gameState, hint, progressHint, finishProgressHint } from '$lib/stores/app';

  const tabs = [
    { key: 'overview', label: '概览', icon: 'version' },
    { key: 'mods', label: 'Mod 管理', icon: 'mod' },
    { key: 'resourcepacks', label: '资源包', icon: 'resourcepack' },
    { key: 'shaderpacks', label: '光影', icon: 'shader' },
    { key: 'schematics', label: '投影', icon: 'version' }
  ] as const;
  const resources = {
    mods: { label: 'Mod', tab: 'mod' },
    resourcepacks: { label: '资源包', tab: 'resourcepack' },
    shaderpacks: { label: '光影', tab: 'shader' }
  };
  type Tab = (typeof tabs)[number]['key'];

  let folder = $state<Tab>('overview');
  let pane = $state<HTMLElement>();
  let query = $state('');
  let dialogs: VersionDialogs;
  let loading = $state(false);
  let importing = $state(false);
  let repairing = $state(false);
  let exporting = $state(false);
  let showExport = $state(false);
  let includeConfig = $state(false);
  const exportFormats = {
    modrinth: { label: 'Modrinth (.mrpack)', extension: 'mrpack' },
    prism: { label: 'Prism / MultiMC (.zip)', extension: 'zip' },
    client: { label: '客户端 (.zip)', extension: 'zip' }
  } as const;
  const newExport = (name: string) => ({
    name, format: 'modrinth' as keyof typeof exportFormats,
    revision:'1.0.0', mods:true, disabled:false, resources:true, shaders:true,
    gameOptions:false, worlds:false, screenshots:false, schematics:false
  });
  const exportSections = [
    ['mods','已启用的 Mod'], ['disabled','已禁用的 Mod'], ['resources','资源包'], ['shaders','光影包'],
    ['gameOptions','游戏与光影设置'], ['schematics','投影'], ['worlds','单人游戏存档'], ['screenshots','截图']
  ] as const;
  let exportOptions = $state(newExport(''));

  async function exportScript() {
    if (!target || exporting || locked) return;
    const version = target.name;
    exporting = true;
    try {
      const directory = await open({ title: '选择启动脚本保存目录', directory: true, multiple: false });
      if (typeof directory !== 'string') return;
      const r = await call<string>(CMD.exportLaunchScript, {version, directory});
      if (r.code === 200) hint('success', '已导出本机启动脚本：' + r.data);
      else hint('error', r.msg);
    } catch (e) {
      hint('error', '无法导出启动脚本：' + String(e));
    } finally { exporting = false; }
  }
  async function exportPack() {
    if (exporting || !target || locked) return;
    const version = target.name;
    const versionDirectory = target.version_dir;
    const options = { ...exportOptions };
    const config = includeConfig;
    const format = exportFormats[options.format];
    exporting = true;
    let id: ReturnType<typeof progressHint> | undefined;
    try {
      const filename = (options.name.trim().replace(/[<>:"/\\|?*\x00-\x1f]/g, '_').replace(/^\.+|[. ]+$/g, '') || '整合包') + '.' + format.extension;
      let defaultPath = filename;
      if (versionDirectory) {
        defaultPath = await join(versionDirectory, filename);
      } else {
        const gameDir = await call<string>(CMD.getGameDir);
        if (gameDir.code === 200 && gameDir.data) defaultPath = await join(gameDir.data, 'versions', version, filename);
      }
      const path = await save({ title: '保存整合包', defaultPath, filters: [{ name: format.label, extensions: [format.extension] }] });
      if (!path) return;
      id = progressHint('正在导出 ' + version + '…');
      const r = await call<string>(CMD.exportModpack, { version, path, includeConfig: config, options });
      if (r.code === 200) {
        showExport = false;
        finishProgressHint(id, 'success', '整合包已导出：' + r.data);
      } else finishProgressHint(id, 'error', '导出失败：' + r.msg);
    } catch (e) {
      const message = '导出失败：' + String(e);
      if (id === undefined) hint('error', message);
      else finishProgressHint(id, 'error', message);
    } finally { exporting = false; }
  }
  let mods = $state<LocalMod[]>([]);
  let files = $state<FolderEntry[]>([]);
  let deleteTarget = $state<LocalMod | FolderEntry | null>(null);
  let updating = $state(false);
  let updates = $state<ModUpdate[]>([]);
  let loadSeq = 0;
  let modFilter = $state('all');
  let selecting = $state(false);
  let selected = $state<string[]>([]);
  let changing = $state(false);
  let undo = $state<{version:string,backup:string,filename:string}[]>([]);
  let results = $state('');
  let progress = $state('');
  let removed = $state<{version:string,backup:string,count:number}[]>([]);
  const lastRemoved = $derived(removed.findLast(item=>item.version===targetName));
  const selectedUpdates = $derived(updates.filter(u => selected.includes(u.file)));

  async function archiveMods(files: string[]) {
    if (!files.length || locked) return;
    const version = targetName;
    changing = true;
    try {
      const r = await call<string>(CMD.moveModsToBackup,{version,files});
      if (r.code !== 200 || !r.data) {hint('error',r.msg);return;}
      removed.push({version,backup:r.data,count:files.length});
      hint('success','已将 ' + files.length + ' 个 Mod 移到版本目录的 xml-backups，可撤销');
      await Promise.all([load(),refreshVersions()]);
    } finally {changing=false;}
  }

  async function undoRemove() {
    const item=lastRemoved;
    if (!item || locked) return;
    changing=true;
    try {
      const r=await call(CMD.restoreMods,{version:item.version,backup:item.backup});
      if (r.code!==200) {hint('error',r.msg);return;}
      removed=removed.filter(i=>i.backup!==item.backup);
      hint('success','已将 ' + item.count + ' 个 Mod 恢复到移除前的目录');
      await Promise.all([load(),refreshVersions()]);
    } finally {changing=false;}
  }

  const targetName = $derived($currentVersion || $versions[0]?.name || '');
  const target = $derived($versions.find((v) => v.name === targetName));
  const running = $derived($gameState.running && $gameState.version === targetName);
  const locked = $derived(running || repairing || target?.installing || changing || importing);
  const keyword = $derived(query.trim().toLowerCase());
  const visibleFiles = $derived((folder === 'mods' ? mods : files).filter((entry) => {
    if (!entry.name.toLowerCase().includes(keyword) && !entry.file.toLowerCase().includes(keyword)) return false;
    if (folder !== 'mods' || !isMod(entry)) return true;
    if (modFilter === 'broken') return entry.broken;
    if (modFilter === 'updates') return updates.some(u => u.file === entry.file);
    return modFilter === 'all' || entry.enabled === (modFilter === 'enabled');
  }));
  const allSelected = $derived(visibleFiles.length > 0 && visibleFiles.every(m => selected.includes(m.file)));
  const lastUndo = $derived(undo.findLast(u => u.version === targetName));
  const onImport = () => {void load();};
  onMount(() => window.addEventListener('library-updated',onImport));
  onDestroy(() => window.removeEventListener('library-updated',onImport));

  function isMod(entry: FolderEntry): entry is LocalMod {
    return 'enabled' in entry && typeof entry.enabled === 'boolean';
  }

  onMount(async () => {
    const initial = new URLSearchParams(location.search).get('tab');
    folder = tabs.find(tab=>tab.key===initial)?.key ?? 'overview';
    const state = await call<GameState>(CMD.getGameState);
    if (state.code === 200 && state.data) gameState.set(state.data);
  });

  $effect(() => {
    if (pane) pane.scrollTop = 0;
    query = '';
    selecting = false;
    modFilter = 'all';
    deleteTarget = null;
    void load();
  });

  async function load() {
    const req = ++loadSeq;
    const version = targetName;
    const runtime = target?.game_dir;
    const currentFolder = folder;
    mods = [];
    files = [];
    updates = [];
    selected = [];
    results = '';
    if (!version || currentFolder === 'overview' || currentFolder === 'schematics') {
      loading = false;
      return;
    }
    loading = true;
    try {
      if (currentFolder === 'mods') {
        const r = await call<LocalMod[]>(CMD.listMods, { version });
        if (req !== loadSeq || runtime !== target?.game_dir) return;
        if (r.code === 200 && r.data) mods = r.data;
        else hint('error', `读取 Mod 失败：${r.msg}`);
      } else {
        const r = await call<FolderEntry[]>(CMD.listFolderFiles, { version, folder: currentFolder });
        if (req !== loadSeq || runtime !== target?.game_dir) return;
        if (r.code === 200 && r.data) files = r.data;
        else hint('error', `读取目录失败：${r.msg}`);
      }
    } finally {
      if (req === loadSeq) loading = false;
    }
  }

  async function repair() {
    if (!targetName || locked) return;
    repairing = true;
    const id = progressHint('正在校验主 jar、依赖库与资源文件…');
    try {
      const r = await call(CMD.repairVersion, { version: targetName });
      if (r.code === 200) {
        finishProgressHint(id, 'success', '文件校验完成');
        await refreshVersions();
      } else finishProgressHint(id, 'error', `校验失败：${r.msg}`);
    } finally {
      repairing = false;
    }
  }

  async function installFromFile() {
    const version = targetName;
    const kind = folder;
    if (!version || locked || kind === 'overview' || kind === 'schematics') return;
    importing = true;
    try {
      const label = resources[kind].label;
      const paths = await open({
        multiple: true, title: '导入' + label,
        filters: [{ name: label, extensions: kind === 'mods' ? ['jar','disabled'] : ['zip'] }]
      });
      if (!Array.isArray(paths) || !paths.length) return;
      const failures: string[] = [];
      for (const path of paths) {
        const r = await call<string>(CMD.importResource,{version,folder:kind,path});
        if (r.code !== 200) failures.push(r.msg);
      }
      const count = paths.length - failures.length;
      if (failures.length) hint('error', '已导入 ' + count + ' 个文件，失败 ' + failures.length + ' 个。' + failures.join('；'));
      else hint('success', '已向 ' + version + ' 导入 ' + count + ' 个' + label);
      if (count) await Promise.all([load(), refreshVersions()]);
    } catch (e) { hint('error', '无法打开文件：' + String(e)); }
    finally { importing = false; }
  }

  async function toggleMods(enable: boolean, chosen = selected) {
    if (locked) return;
    const version = targetName;
    const items = mods.filter(m => chosen.includes(m.file) && m.enabled !== enable);
    if (!items.length) {hint('info', enable ? '所选 Mod 都已启用' : '所选 Mod 都已禁用'); return;}
    changing = true;
    const failed:string[] = [];
    try {
      for (const item of items) {
        const r = await call(CMD.toggleMod,{version,file:item.file,enable});
        if (r.code !== 200) failed.push(item.name + '：' + r.msg);
      }
      if (failed.length) hint('error', failed.join('；'));
      else hint('success', (enable ? '已启用 ' : '已禁用 ') + items.length + ' 个 Mod');
      await load();
    } finally { changing = false; }
  }

  function selectVisible() {
    const removing = allSelected;
    const picked = new Set(selected);
    for (const file of visibleFiles) {
      if (removing) picked.delete(file.file); else picked.add(file.file);
    }
    selected = [...picked];
  }

  async function applyUpdates(items: ModUpdate[]) {
    if (locked || !items.length) return;
    changing = true;
    const version = targetName;
    const failed:string[] = [];
    try {
      for (const [i,u] of items.entries()) {
        progress = '正在更新 ' + (i + 1) + ' / ' + items.length + ' · ' + u.file;
        const r = await call<{backup:string,filename:string}>(CMD.updateMod,{
          version,file:u.file,versionId:u.version_id,expected:u.expected
        });
        if (r.code === 200 && r.data) undo.push({version,...r.data});
        else failed.push(u.file + '：' + r.msg);
      }
      if (failed.length) hint('error',failed.join('；'));
      if (items.length > failed.length) hint('success','已更新 ' + (items.length-failed.length) + ' 个 Mod，旧文件在版本目录的 xml-backups 中');
      const remaining = updates.filter(u => !items.includes(u) || failed.some(msg=>msg.startsWith(u.file + '：')));
      await load();
      if (version === targetName && folder === 'mods') {updates = remaining; modFilter='all';}
    } finally { changing=false; progress=''; }
  }

  async function undoUpdate() {
    if (!lastUndo || locked) return;
    const item = lastUndo;
    changing = true;
    try {
      const r = await call(CMD.undoModUpdate,{version:item.version,backup:item.backup});
      if (r.code === 200) {
        undo = undo.filter(x => x.backup !== item.backup);
        hint('success','已恢复更新前的 Mod');
        await load();
      } else hint('error',r.msg);
    } finally { changing=false; }
  }

  async function confirmDelete() {
    const t = deleteTarget;
    if (!t || !targetName) return;
    deleteTarget = null;
    const r =
      folder === 'mods'
        ? await call(CMD.deleteMod, { version: targetName, file: t.file })
        : await call(CMD.deleteFolderFile, { version: targetName, folder, file: t.file });
    if (r.code === 200) {
      hint('success', `已删除 ${t.name}`);
      await Promise.all([load(), refreshVersions()]);
    } else {
      hint('error', r.msg);
    }
  }

  async function openFolder(name: string) {
    if (!targetName) return;
    const r = await call(CMD.openVersionFolder, { version: targetName, folder: name });
    if (r.code !== 200) hint('error', r.msg);
  }

  async function openVersionDir() {
    if (!targetName) return;
    const r = await call(CMD.openVersionDir, { version: targetName });
    if (r.code !== 200) hint('error', r.msg);
  }

  async function openRuntimeDir() {
    if (!target?.game_dir) return;
    const r = await call(CMD.openPath, { path: target.game_dir });
    if (r.code !== 200) hint('error', r.msg);
  }

  async function checkUpdates() {
    if (!targetName || !target) return;
    const versionName = targetName;
    const seq = loadSeq;
    const gameVersion = target.game_version;
    const loader = target.loader;
    updating = true;
    try {
      const r = await call<{ updates: ModUpdate[]; checked?:number; identified?:number }>(CMD.checkModUpdates, {
        version: versionName,
        gameVersion,
        loader
      });
      if (versionName !== targetName || seq !== loadSeq) return;
      if (r.code === 200 && r.data) {
        updates = r.data.updates ?? [];
        results = '已检查 ' + (r.data.checked ?? 0) + ' 个 Mod，匹配到 ' + (r.data.identified ?? 0) + ' 个兼容版本';
        if (updates.length === 0) hint('info', '未找到可安装的更新');
        else hint('info', `发现 ${updates.length} 个可更新 Mod`);
      } else {
        hint('error', `更新检测失败：${r.msg}`);
      }
    } finally {
      updating = false;
    }
  }

</script>

<div class="pcl-split">
  <aside aria-label="版本分类" class="pcl-sidebar instance" use:slideSelection={'y'} use:arrowFocus={'vertical'}>
    {#each tabs as tab (tab.key)}
      <button
        class="pcl-nav-item"
        class:active={folder === tab.key}
        aria-pressed={folder === tab.key}
        onclick={() => (folder = tab.key)}
      >
        <NavIcon name={tab.icon} size={16} />{tab.label}
      </button>
    {/each}
    <div class="version-select">
      <label class="pcl-section" for="selected-version">当前版本</label>
      <select id="selected-version" class="select" value={targetName} title={targetName} onchange={(e) => selectVersion(e.currentTarget.value)}>
        {#if !$versions.length}<option value="">未安装版本</option>{/if}
        {#each $versions as v (v.name)}<option value={v.name}>{v.name}</option>{/each}
      </select>
    </div>
  </aside>

  <section class="pcl-pane" data-glass-scroll aria-label="版本设置" bind:this={pane} aria-busy={loading}
    use:navigatePane={[0, tabs.findIndex(tab => tab.key === folder)]}>
    {#if !target}
      <div class="centered">
        <MyCard>
          <div class="empty">
            <h2>无可用版本</h2>
            <p>请先下载游戏或安装整合包。</p>
            <button use:glassButton={'tinted'} class="btn btn-primary" onclick={() => goto('/download')}>下载游戏</button>
          </div>
        </MyCard>
      </div>
    {:else if folder === 'overview'}
      <MyCard padded={false}>
        <div class="summary">
          <VersionIcon loader={target.loader} kind={target.kind} icon={target.icon} size={32} />
          <div class="file-main">
            <div class="file-name truncate" title={target.name}>{target.name}</div>
            <div class="file-sub truncate">{versionSubtitle(target)}，{target.mods} 个 Mod</div>
          </div>
          {#if running}<span class="status">运行中</span>{:else if target.installing}<span class="status">安装中</span>{/if}
        </div>
      </MyCard>

      {#key target.name}<InstanceOptions {target} disabled={locked} />{/key}
      <MyCard title="个性化">
        <div class="buttons">
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => target && dialogs.chooseIcon(target)}>更换版本图标</button>
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => target && dialogs.rename(target)} disabled={locked}>修改版本名</button>
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => target && dialogs.duplicate(target)} disabled={locked}>复制版本</button>
        </div>
      </MyCard>

      <MyCard title="快捷方式">
        <div class="buttons">
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={exportScript} disabled={locked || exporting}
            title="双击脚本，使用 XML 当前账号启动此版本。移动启动器或版本后需要重新导出">导出启动脚本</button>
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={openVersionDir}>版本文件夹</button>
          {#if target.profile?.shared_game_dir && target.game_dir}
            <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={openRuntimeDir}>共享游戏文件夹</button>
          {/if}
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => openFolder('saves')}>存档文件夹</button>
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => openFolder('mods')}>Mod 文件夹</button>
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => openFolder('screenshots')}>截图文件夹</button>
        </div>
      </MyCard>

      {#key target.game_dir}<WorldFiles version={targetName} disabled={locked} />{/key}
      <MyCard title="高级管理">
        <div class="buttons">
          {#key target.name}<LoaderCopy {target} disabled={!!locked || exporting} />{/key}
          <button use:glassButton={'tinted'} class="btn btn-secondary" disabled={exporting || locked} onclick={() => { includeConfig = false; exportOptions = newExport(targetName); showExport = true; }}><NavIcon name="modpack" size={15} />{exporting ? '正在导出…' : '导出整合包'}</button>
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={repair} disabled={locked} title="检查完整性并重新下载缺失的文件">
            {repairing ? '校验中…' : '补全文件'}
          </button>
          <button class="btn btn-danger" onclick={() => target && dialogs.remove(target)} disabled={locked}>删除版本</button>
        </div>
      </MyCard>
    {:else if folder === 'schematics'}
      {#key target.game_dir}<SchematicManager version={targetName} runtime={target.game_dir} />{/key}
    {:else}
      {@const resource = resources[folder]}
      <div class="filter-line">
      <label class="search">
        <NavIcon name="search" size={15} />
        <input class="input" type="search" bind:value={query} placeholder={`搜索${resource.label}名称 / 文件名`} aria-label={`搜索${resource.label}`} />
      </label>
      {#if folder === 'mods'}
        <select class="select" aria-label="筛选 Mod" bind:value={modFilter}>
          <option value="all">全部 Mod</option>
          <option value="enabled">已启用</option>
          <option value="disabled">已禁用</option>
          <option value="broken">文件损坏</option>
          {#if updates.length}<option value="updates">有更新</option>{/if}
        </select>
      {/if}
      </div>

      <MyCard padded={false}>
        <div class="buttons file-tools">
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => openFolder(folder)}>打开文件夹</button>
          <button use:glassButton={'tinted'} class="btn btn-primary" onclick={installFromFile} disabled={locked || loading}>{importing ? '导入中…' : '从文件安装'}</button>
          <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => goto(`/download?tab=${resource.tab}`)}>下载新{folder === 'mods' ? ' ' : ''}{resource.label}</button>
          {#if folder === 'mods'}
            <button use:glassButton={'tinted'} class="btn btn-secondary" aria-pressed={selecting} onclick={() => {selecting=!selecting; selected=[];}} disabled={locked || loading || !mods.length}>{selecting ? '退出多选' : '多选'}</button>
            <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={checkUpdates} disabled={updating || loading || locked || !mods.length || target.profile?.disable_mod_updates} title={target.profile?.disable_mod_updates ? '请先在版本的启动选项中开启 Mod 更新' : '在 Modrinth 查找兼容更新'}>
              {updating ? '检测中…' : '检查更新'}
            </button>
          {/if}
          <button use:glassButton class="btn-icon" onclick={load} title="刷新" aria-label="刷新" disabled={loading || locked}>
            <NavIcon name="refresh" size={15} />
          </button>
        </div>
      </MyCard>

      {#if folder === 'mods' && selecting}
        <div class="batch floating-surface" role="group" aria-label="批量操作">
          <button class="btn btn-text" onclick={selectVisible} disabled={!visibleFiles.length || locked}>{allSelected ? '取消全选' : '全选当前列表'}</button>
          <span>已选 {selected.length}</span>
          <div class="grow"></div>
          {#if selectedUpdates.length}<button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => applyUpdates([...selectedUpdates])} disabled={locked}>更新所选</button>{/if}
          <button use:glassButton={'tinted'} class="btn btn-secondary" disabled={!selected.length || locked} onclick={() => toggleMods(true)}>全部启用</button>
          <button use:glassButton={'tinted'} class="btn btn-secondary" disabled={!selected.length || locked} onclick={() => toggleMods(false)}>全部禁用</button>
          <button class="btn btn-danger" disabled={!selected.length || locked} onclick={() => archiveMods(selected)}>移除所选</button>
        </div>
      {/if}
      {#if folder === 'mods' && lastRemoved}
        <div class="batch floating-surface">
          <span>已将 {lastRemoved.count} 个 Mod 移到 xml-backups</span><div class="grow"></div>
          <button class="btn btn-text" onclick={undoRemove} disabled={locked}>撤销移除</button>
        </div>
      {/if}
      {#if folder === 'mods' && (results || lastUndo || updates.length || progress)}
        <MyCard title={updates.length ? '发现 ' + updates.length + ' 个更新' : 'Mod 更新'}>
          {#if lastUndo}
            <div class="update-row">
              <span class="truncate" title={lastUndo.filename}>{lastUndo.filename}</span>
              <button class="btn btn-text" onclick={undoUpdate} disabled={locked}>撤销上次更新</button>
            </div>
          {/if}
          {#if progress || results}<p class="tip" role="status">{progress || results}</p>{/if}
          {#if updates.length}
            <div class="update-row">
              <span>旧文件会备份到版本目录的 xml-backups 文件夹。</span>
              <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => applyUpdates([...updates])} disabled={locked || updating}>全部更新</button>
            </div>
            <div class="update-list">
              {#each updates as u (u.file)}
                <div class="update-row">
                  <span class="truncate" title={u.file}>{u.file}</span>
                  <span class="truncate" title={u.filename}>{u.version_number}{u.channel === 'release' ? '' : ' · ' + u.channel}</span>
                  <button class="btn btn-text" disabled={locked || updating} onclick={() => applyUpdates([u])} aria-label={'更新 ' + u.file}>更新</button>
                </div>
              {/each}
            </div>
          {/if}
        </MyCard>
      {/if}
      <MyCard title={resource.label + ' (' + visibleFiles.length + ')'} padded={false}>
        {#if loading}
          <LoadingSpinner text={`读取 ${resource.label} 目录…`} />
        {:else if !visibleFiles.length}
          <div class="empty">
            <span>{keyword || modFilter !== 'all' ? '没有匹配的文件' : `尚未安装${resource.label}`}</span>
            {#if keyword || modFilter !== 'all'}<button class="btn btn-text" onclick={() => {query=''; modFilter='all';}}>重置筛选</button>{/if}
          </div>
        {:else}
          <div class="file-list">
            {#each visibleFiles as file (file.file)}
              <div class="file-row" class:broken={file.broken}>
                {#if isMod(file) && selecting}
                  <input type="checkbox" bind:group={selected} value={file.file} disabled={locked} aria-label={'选择 ' + file.name} />
                {:else if isMod(file)}
                  <input
                    type="checkbox"
                    checked={file.enabled}
                    aria-label={`启用 ${file.name}`}
                    title={file.enabled ? '取消勾选以禁用' : '勾选以启用'}
                    disabled={locked}
                    onchange={() => toggleMods(!file.enabled,[file.file])}
                  />
                {:else}
                  <NavIcon name={resource.tab} size={18} />
                {/if}
                <div class="file-main" title={file.file}>
                  <div class="file-name truncate">{file.name}</div>
                  <div class="file-sub truncate">{file.file}</div>
                </div>
                <span class="status">{fmtSize(file.size)}</span>
                {#if file.broken}<span class="status danger-text">文件损坏</span>{/if}
                {#if isMod(file) && !file.enabled}<span class="status">已禁用</span>{/if}
                <button class="btn-icon remove" disabled={locked} onclick={() => isMod(file) ? archiveMods([file.file]) : (deleteTarget = file)}
                  title={isMod(file) ? '移到备份' : '删除'} aria-label={(isMod(file) ? '移除 ' : '删除 ') + file.name}>
                  <NavIcon name="delete" size={14} />
                </button>
              </div>
            {/each}
          </div>
        {/if}
      </MyCard>

    {/if}
  </section>
</div>

<VersionDialogs bind:this={dialogs} />
<Modal open={showExport} title="导出整合包" width={548} onClose={() => showExport = false}>
  <div class="export-fields">
    <label>整合包名称<input class="input" maxlength="80" bind:value={exportOptions.name} placeholder={targetName} disabled={exporting}/></label>
    <label>整合包版本<input class="input" maxlength="50" bind:value={exportOptions.revision} placeholder="1.0.0"/></label>
    <label>导出格式<select class="select" bind:value={exportOptions.format} disabled={exporting}>
      {#each Object.entries(exportFormats) as [value, format] (value)}<option {value}>{format.label}</option>{/each}
    </select></label>
  </div>
  <p>保存时可修改文件名和路径。导入后由启动器下载游戏本体。</p>
  {#if target?.profile?.shared_game_dir}
    <p>此实例使用共享游戏目录，将从共享目录读取所选内容。</p>
  {/if}
  <div class="export-fields">
    {#each exportSections as [key,label]}
      <label class="config-choice"><input type="checkbox" bind:checked={exportOptions[key]}/>{label}</label>
    {/each}
    <label class="config-choice"><input type="checkbox" bind:checked={includeConfig}/>常用 Mod 配置</label>
  </div>
  {#if includeConfig || exportOptions.worlds || exportOptions.gameOptions || exportOptions.screenshots || exportOptions.schematics}
    <p role="status" class="sensitive">所选内容可能含个人信息，例如游戏坐标、玩家名和服务器地址。分享前请检查文件。</p>
  {/if}
  <p>不包含启动器账号、日志或 Java。请遵守各资源的分发许可。</p>
  {#snippet footer()}
    <button class="btn btn-text" onclick={() => {includeConfig=false;exportOptions=newExport(targetName);}}>还原默认</button>
    <div class="grow"></div>
    <button use:glassButton={'tinted'} class="btn btn-secondary" onclick={() => showExport = false}>取消</button>
    <button use:glassButton={'tinted'} class="btn btn-primary" disabled={exporting || !exportOptions.revision.trim()} onclick={exportPack}>另存为…</button>
  {/snippet}
</Modal>

<Confirm open={deleteTarget !== null} title="删除文件？"
  description="将永久删除「{deleteTarget?.file}」。此操作无法撤销。"
  confirmLabel="删除文件"
  onCancel={() => (deleteTarget = null)} onConfirm={confirmDelete} />

<style>
  .export-fields {display:grid;grid-template-columns:repeat(2,minmax(0,1fr));column-gap:var(--space-md);row-gap:var(--space-xs);}
  .export-fields :is(input.input, select) {width:100%;margin-top:var(--space-xs);}
  .sensitive {color:var(--warn);}
  .config-choice { display: flex; align-items: center; gap: 8px; min-height: 32px; cursor: pointer; }
  .config-choice input { width: 20px; height: 20px; }
  .instance { padding-top: 12px; }
  .instance .pcl-nav-item {
    min-height: 36px;
    font-size: min(var(--fs-body), 17px);
    padding-inline: var(--space-lg) var(--space-sm);
  }
  .pcl-pane { font-variant-numeric: tabular-nums; }
  .version-select { margin-top: auto; display: flex; flex-direction: column; padding-bottom: 14px; }
  .version-select .select { margin: 0 12px; font-size: var(--fs-caption); padding: 0 5px; }
  .summary, .file-row { display: flex; align-items: center; gap: var(--space-md); min-height: var(--row-height); }
  .summary { margin: 7px 16px; }
  .file-main { flex: 1; min-width: 0; }
  .file-name { font-size: var(--fs-body); line-height: var(--lh-heading); }
  .file-sub { font-size: var(--fs-caption); color: var(--muted); margin-top: 2px; }
  .buttons { display: flex; flex-wrap: wrap; gap: 13px 20px; }
  .buttons .btn { min-width: 140px; min-height: 35px; }
  .buttons.file-tools { align-items: center; gap: 10px 15px; padding: 15px; }
  .file-tools .btn { min-width: auto; }
  .file-tools .btn-icon { margin-left: auto; }
  .filter-line, .batch { display:flex; align-items:center; gap:10px; flex-wrap:wrap; }
  .filter-line .select { width:auto; }
  .batch { padding:8px 12px; border-radius:var(--radius); position:sticky; top:0; z-index:2; }
  .update-list { max-height: min(32vh,300px); overflow:auto; }
  .update-row .btn {flex:none;}
  .update-row span + span {max-width:36%;}
  .search { display: flex; flex: 1; min-width: 160px; align-items: center; position: relative; color: var(--text-dim); }
  .search :global(svg) { left: 12px; position: absolute; pointer-events: none; }
  .search input { width: 100%; padding-left: 36px; }
  .file-list { padding: 0 18px 15px 20px; }
  .file-row { padding: 0 var(--space-sm); border-radius: var(--radius-sm); }
  .file-row:hover, .file-row:focus-within { background: var(--pcl-hover); }
  .file-row.broken { color: var(--err); }
  .file-row input { width: 19px; height: 19px; accent-color: var(--primary); cursor: pointer; }
  .status { font-size: var(--fs-caption); color: var(--text-dim); }
  .centered { margin: auto; }
  .empty { display: flex; flex-direction: column; align-items: center; gap: 12px; padding: 22px; color: var(--text-dim); font-size: var(--fs-label); }
  .empty h2 { width: 100%; text-align: center; font-size: var(--fs-title); font-weight: 600; line-height: var(--lh-title); letter-spacing: var(--tracking-title); color: var(--text); margin: 0; padding-bottom: 9px; border-bottom: 2px solid var(--primary); }
  .empty p { margin: 0 10px; line-height: 1.8; }
  .empty .btn { min-width: 140px; min-height: 35px; }
  .danger-text, .remove:hover { color: var(--err); overflow-wrap: anywhere; margin: 0; }
  .update-row { display: flex; align-items: center; gap: 8px; font-size: var(--fs-caption); padding: 5px 0; }
  .update-row span:first-child { flex: 1; min-width: 0; }
  .update-row span:first-child { min-width: 0; }
  .tip { color: var(--text-dim); font-size: var(--fs-caption); margin-top: 7px; }
</style>
