<script lang="ts">
  import NavIcon from '$lib/components/NavIcon.svelte';
  import { onMount, tick } from 'svelte';
  import { MediaQuery } from 'svelte/reactivity';
  import { layerRange } from '$lib/layer-range';
  import { surface } from '$lib/motion';
  import { isTauri } from '@tauri-apps/api/core';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import Modal from '$lib/components/Modal.svelte';
  import LoadingSpinner from '$lib/components/LoadingSpinner.svelte';
  import SchematicPreview from '$lib/SchematicPreview.svelte';
  import SchematicFormatIcon from '$lib/SchematicFormatIcon.svelte';
  import { clearTextureMemory } from '$lib/schematic-textures';
  import { call, CMD, fmtSize } from '$lib/api';
  import type { SchematicEntry, SchematicPreview as PreviewData } from '$lib/types';
  import { hint, settings } from '$lib/stores/app';
  import { blockDisplayName, materialText, stateDisplay } from '$lib/block-labels';

  type LayerMode = 'all' | 'multi' | 'single';
  type ViewPreset = 'iso' | 'front' | 'side' | 'top' | 'reset';

  interface Props {
    version: string;
  }
  let { version }: Props = $props();

  const gpuPreference = $derived($settings?.gpu_preference || 'auto');

  type FolderNode = { type: 'folder'; name: string; path: string; children: TreeNode[]; count: number };
  type TreeNode = FolderNode | { type: 'file'; entry: SchematicEntry };

  interface Row {
    type: 'folder' | 'file';
    depth: number;
    name: string;
    path: string;
    count: number;
    entry?: SchematicEntry;
  }

  let entries = $state<SchematicEntry[]>([]);
  let loading = $state(false);
  let selected = $state<SchematicEntry | null>(null);
  let preview = $state<PreviewData | null>(null);
  let previewLoading = $state(false);
  let previewRef = $state<SchematicPreview>();
  let expanded = $state<string[]>([]);
  let mode = $state<'solid' | 'wireframe'>('solid');
  let highlight = $state(true);
  let cameraMode = $state<'free' | 'orbit'>('free');
  let layerMode = $state<LayerMode>('all');
  let layerIndex = $state(0);
  let showHelpers = $state(false);
  const reduced = new MediaQuery('(prefers-reduced-motion: reduce)');
  const orbit = $derived(cameraMode === 'orbit' && !reduced.current);
  let materialsButton = $state<HTMLButtonElement>();
  let closeMaterialsButton = $state<HTMLButtonElement>();
  let blockListOpen = $state(false);

  async function toggleMaterials() {
    blockListOpen = !blockListOpen;
    if (!blockListOpen) materialsButton?.focus({ preventScroll: true });
    else {
      await tick();
      if (blockListOpen) closeMaterialsButton?.focus({ preventScroll: true });
    }
  }
  let fullscreen = $state(false);
  let changingFullscreen = $state(false);
  let restoreWindow = false;
  let viewer = $state<HTMLElement>();
  let filter = $state('');
  let errorOpen = $state(false);
  let errorMessage = $state('');
  let renameOpen = $state(false);
  let renameValue = $state('');
  let deleteOpen = $state(false);
  let busy = $state(false);
  let versionSeq = 0;
  let scanSeq = 0;
  let requestSeq = 0;

  const tree = $derived(buildTree(entries));
  const allRows = $derived(flatten(tree.children, 0, []));
  const rows = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return allRows;
    return entries
      .filter(
        (e) =>
          e.name.toLowerCase().includes(q) || e.file.toLowerCase().includes(q)
      )
      .map<Row>((entry) => ({
        type: 'file',
        depth: 0,
        name: entry.name,
        path: entry.file,
        count: 0,
        entry
      }));
  });
  const folderCount = $derived(countFolders(tree));
  const selectedFormat = $derived(selected?.format || '');

  onMount(() => {
    const onFullscreen = () => {
      fullscreen = document.fullscreenElement === viewer;
    };
    const onEscape = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.key !== 'Escape' ||
          document.querySelector('[aria-modal="true"], .dock-btn[aria-expanded="true"]')) return;
      if (!fullscreen && !blockListOpen) return;
      event.preventDefault();
      event.stopPropagation();
      if (blockListOpen) void toggleMaterials();
      else void toggleFullscreen();
    };
    document.addEventListener('fullscreenchange', onFullscreen);
    document.addEventListener('keydown', onEscape);
    return () => {
      document.removeEventListener('fullscreenchange', onFullscreen);
      document.removeEventListener('keydown', onEscape);
      if (restoreWindow) void getCurrentWindow().setFullscreen(false).catch(() => {});
    };
  });

  $effect(() => {
    entries = [];
    expanded = [];
    filter = '';
    loading = false;
    busy = false;
    clearSelection();
    if (version) void refresh();
    return () => {
      // 版本切换和离开投影页时，丢弃上个版本尚未完成的请求。
      versionSeq++;
      scanSeq++;
      requestSeq++;
    };
  });

  function clearSelection() {
    requestSeq++;
    selected = null;
    preview = null;
    previewLoading = false;
    errorOpen = false;
    renameOpen = false;
    deleteOpen = false;
    blockListOpen = false;
  }

  function buildTree(list: SchematicEntry[]): FolderNode {
    const root: FolderNode = { type: 'folder', name: '', path: '', children: [], count: 0 };
    const folders = new Map<string, FolderNode>();
    folders.set('', root);
    function getFolder(path: string) {
      const existing = folders.get(path);
      if (existing) return existing;
      const parts = path.split('/');
      let current = root;
      let acc = '';
      for (const part of parts) {
        acc = acc ? `${acc}/${part}` : part;
        let next = folders.get(acc);
        if (!next) {
          next = { type: 'folder', name: part, path: acc, children: [], count: 0 };
          folders.set(acc, next);
          current.children.push(next);
        }
        current = next;
      }
      return current;
    }
    for (const entry of list) {
      const folder = getFolder(entry.folder);
      folder.children.push({ type: 'file', entry });
    }
    const finalize = (node: FolderNode): number => {
      node.children.sort((a, b) => {
        if (a.type !== b.type) return a.type === 'folder' ? -1 : 1;
        const an = a.type === 'folder' ? a.name : a.entry.name;
        const bn = b.type === 'folder' ? b.name : b.entry.name;
        return an.localeCompare(bn, 'zh-CN', { sensitivity: 'base' });
      });
      let count = 0;
      for (const child of node.children) {
        if (child.type === 'folder') count += finalize(child);
        else count++;
      }
      node.count = count;
      return count;
    };
    finalize(root);
    return root;
  }

  function countFolders(node: TreeNode): number {
    if (node.type === 'file') return 0;
    return node.children.reduce((n, c) => n + (c.type === 'folder' ? 1 + countFolders(c) : 0), 0);
  }

  function flatten(nodes: TreeNode[], depth: number, out: Row[]): Row[] {
    for (const node of nodes) {
      if (node.type === 'folder') {
        out.push({
          type: 'folder',
          depth,
          name: node.name,
          path: node.path,
          count: node.count
        });
        if (expanded.includes(node.path)) flatten(node.children, depth + 1, out);
      } else {
        out.push({
          type: 'file',
          depth,
          name: node.entry.name,
          path: node.entry.file,
          count: 0,
          entry: node.entry
        });
      }
    }
    return out;
  }

  function collectFolderPaths(list: SchematicEntry[]): string[] {
    const set = new Set<string>();
    for (const entry of list) {
      if (!entry.folder) continue;
      const parts = entry.folder.split('/');
      let acc = '';
      for (const part of parts) {
        acc = acc ? `${acc}/${part}` : part;
        set.add(acc);
      }
    }
    return [...set];
  }

  async function refresh(reloadTextures = false) {
    const target = version;
    if (!target) return;
    const seq = ++scanSeq;
    if (reloadTextures) clearTextureMemory(target);
    loading = true;
    try {
      const r = await call<SchematicEntry[]>(CMD.scanSchematics, { version: target });
      if (seq !== scanSeq || version !== target) return;
      if (r.code === 200 && r.data) {
        entries = r.data;
        expanded = collectFolderPaths(r.data);
        if (selected) {
          const current = r.data.find((e) => e.file === selected?.file);
          if (!current) clearSelection();
          else if (reloadTextures) void selectEntry(current, true);
          else selected = current;
        }
      } else {
        hint('error', `扫描投影失败：${r.msg}`);
      }
    } finally {
      if (seq === scanSeq) loading = false;
    }
  }

  function treeKey(e: KeyboardEvent, index: number) {
    if (e.ctrlKey || e.altKey || e.metaKey || e.isComposing) return;
    const row = rows[index];
    const open = row.type === 'folder' && expanded.includes(row.path);
    let next = index;
    if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = rows.length - 1;
    else if (e.key === 'ArrowDown') next++;
    else if (e.key === 'ArrowUp') next--;
    else if (e.key === 'ArrowRight' && row.type === 'folder') {
      if (open) next++;
      else toggleFolder(row.path);
    } else if (e.key === 'ArrowLeft') {
      if (open) toggleFolder(row.path);
      else if (row.depth) {
        while (next > 0 && rows[next].depth >= row.depth) next--;
      }
    } else return;
    e.preventDefault();
    const tree = (e.currentTarget as HTMLElement).parentElement;
    if (index !== next) tree?.querySelectorAll<HTMLElement>('.tree-row')[next]?.focus();
  }

  function toggleFolder(path: string) {
    expanded = expanded.includes(path)
      ? expanded.filter((p) => p !== path)
      : [...expanded, path];
  }

  async function selectEntry(entry: SchematicEntry, keepLayers = false) {
    const target = version;
    selected = entry;
    preview = null;
    const seq = ++requestSeq;
    previewLoading = true;
    const r = await call<PreviewData>(CMD.readSchematicPreview, {
      version: target,
      file: entry.file
    });
    if (seq !== requestSeq || version !== target) return;
    previewLoading = false;
    if (r.code === 200 && r.data) {
      preview = r.data;
      if (!keepLayers) {
        layerMode = 'all';
        layerIndex = Math.max(0, Math.floor((r.data.grid_height - 1) / 2));
      }
      blockListOpen = false;
      return;
    }
    errorMessage = r.msg || '无法解析该投影文件';
    errorOpen = true;
    hint('error', errorMessage);
  }

  async function openFolder() {
    const r = await call(CMD.openVersionFolder, { version, folder: 'schematics' });
    if (r.code !== 200) hint('error', r.msg);
  }

  async function openFile() {
    if (!selected) return;
    const r = await call(CMD.openSchematic, { version, file: selected.file });
    if (r.code !== 200) hint('error', r.msg);
  }

  function startRename() {
    if (!selected) return;
    renameValue = selected.name;
    renameOpen = true;
  }

  async function doRename() {
    if (!selected || busy || loading) return;
    const target = version;
    const seq = versionSeq;
    const name = renameValue.trim();
    if (!name) {
      hint('error', '请输入新的文件名');
      return;
    }
    busy = true;
    try {
      const oldFile = selected.file;
      const r = await call<string>(CMD.renameSchematic, {
        version: target,
        file: oldFile,
        newName: name
      });
      if (seq !== versionSeq || version !== target) return;
      if (r.code === 200 && r.data) {
        clearSelection();
        await refresh();
        if (seq !== versionSeq || version !== target) return;
        const next = entries.find((e) => e.file === r.data);
        if (next) void selectEntry(next);
        hint('success', '投影文件已重命名');
      } else {
        hint('error', r.msg || '重命名失败');
      }
    } finally {
      if (seq === versionSeq) busy = false;
    }
  }

  async function doDelete() {
    if (!selected || busy || loading) return;
    const target = version;
    const seq = versionSeq;
    busy = true;
    try {
      const r = await call(CMD.deleteSchematic, { version: target, file: selected.file });
      if (seq !== versionSeq || version !== target) return;
      if (r.code === 200) {
        clearSelection();
        await refresh();
        if (seq !== versionSeq || version !== target) return;
        hint('success', '投影文件已删除');
      } else {
        hint('error', r.msg || '删除失败');
      }
    } finally {
      if (seq === versionSeq) busy = false;
    }
  }

  function applyView(view: ViewPreset) {
    previewRef?.setView?.(view);
  }

  async function toggleFullscreen() {
    if (!viewer || changingFullscreen) return;
    changingFullscreen = true;
    try {
      if (fullscreen) {
        if (document.fullscreenElement === viewer) await document.exitFullscreen();
        if (restoreWindow) await getCurrentWindow().setFullscreen(false);
        restoreWindow = false;
        fullscreen = false;
        return;
      }
      // WebView2 可报告 fullscreenEnabled 却拒绝网页全屏，桌面版直接切换窗口。
      if (isTauri()) {
        const appWindow = getCurrentWindow();
        if (!(await appWindow.isFullscreen()) && viewer?.isConnected) {
          restoreWindow = true;
          await appWindow.setFullscreen(true);
        }
      } else {
        await viewer.requestFullscreen();
      }
      fullscreen = true;
    } catch {
      // 无全屏权限时，仍可在当前窗口铺满预览并使用原工具栏。
      if (fullscreen) hint('error', '无法退出全屏，请重试');
      else {
        restoreWindow = false;
        fullscreen = true;
      }
    } finally {
      changingFullscreen = false;
    }
  }

  function downloadPreview() {
    previewRef?.downloadScreenshot?.(
      `${selected?.name || 'schematic'}-preview.png`
    );
  }

  $effect(() => {
    const p = preview;
    if (p && layerIndex >= p.grid_height) {
      layerIndex = Math.max(0, p.grid_height - 1);
    }
  });

  const selectedMeta = $derived(
    preview
      ? `${preview.width}×${preview.height}×${preview.length} · ${preview.non_air_blocks.toLocaleString()} 方块 · ${preview.materials?.length ?? 0} 种材料`
      : ''
  );

  const materials = $derived(preview?.materials ?? []);
  const materialsText = $derived(preview ? materialText(preview.materials ?? []) : '');
  const shownMaterials = $derived(materials.slice(0, 300));

  async function copyMaterials() {
    if (!materialsText) return;
    try {
      await navigator.clipboard.writeText(materialsText);
      hint('success', '材料清单已复制（Litematica 原版格式）');
    } catch {
      const area = document.createElement('textarea');
      area.value = materialsText;
      area.style.position = 'fixed';
      area.style.opacity = '0';
      document.body.appendChild(area);
      area.select();
      try {
        document.execCommand('copy');
        hint('success', '材料清单已复制（Litematica 原版格式）');
      } catch {
        hint('error', '复制失败，请使用导出 TXT');
      } finally {
        area.remove();
      }
    }
  }

  function exportMaterials() {
    if (!materialsText) return;
    const blob = new Blob([materialsText], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const safeName = (selected?.name || 'schematic')
      .replace(/[\\/:*?"<>|]/g, '_')
      .slice(0, 120);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${safeName}-materials.txt`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    hint('success', '材料清单已导出为 TXT');
  }
</script>

<div class="schematic-page">
  <section class="card file-panel" aria-label="投影文件">
    <header class="panel-head">
      <div class="panel-title">
        <h2>投影文件</h2>
        <span class="truncate">{entries.length} 个文件 · {folderCount} 个文件夹</span>
      </div>
      <button class="btn-icon" onclick={() => refresh(true)} disabled={loading || busy || previewLoading}
        title="刷新投影文件和方块贴图" aria-label="刷新">
        <NavIcon name="refresh" size={15} />
      </button>
      <button class="btn-icon" onclick={openFolder} title="打开文件夹" aria-label="打开文件夹">
        <NavIcon name="folder" size={16} />
      </button>
    </header>
    <label class="filter-row" title="Litematica / Sponge / WorldEdit / Schematica / NBT">
      <NavIcon name="search" size={14} />
      <input class="input" type="search" bind:value={filter} placeholder="筛选投影名称…" aria-label="筛选投影名称" />
    </label>

    {#if loading}
      <LoadingSpinner text="递归扫描投影目录…" />
    {:else if rows.length === 0}
      <div class="empty-state compact">
        <div class="empty-sub">
          {filter ? '没有匹配的投影文件' : '没有找到支持的投影文件'}
        </div>
        <div class="empty-formats">.litematic · .schem · .schematic · .schematica · .nbt</div>
        <button class="btn btn-secondary btn-sm" onclick={openFolder}>打开 schematics 文件夹</button>
      </div>
    {:else}
      <div class="tree" role="tree" aria-label="投影目录">
        {#each rows as row, index (row.type + ':' + row.path)}
          {#if row.type === 'folder'}
            <button
              type="button"
              class="tree-row folder-row"
              role="treeitem" aria-selected="false" aria-level={row.depth + 1}
              onkeydown={(event) => treeKey(event, index)}
              style:padding-left={`${5 + Math.min(row.depth, 5) * 12}px`}
              title={row.path}
              onclick={() => toggleFolder(row.path)}
              aria-expanded={expanded.includes(row.path)}
            >
              <span class="chev" class:open={expanded.includes(row.path)}>
                <NavIcon name="chevron" size={10} />
              </span>
              <span class="folder-icon" aria-hidden="true">
                <NavIcon name="folder" size={15} />
              </span>
              <span class="row-name truncate">{row.name}</span>
              <span class="row-count">{row.count}</span>
            </button>
          {:else if row.entry}
            <button
              type="button"
              class="tree-row file-row"
              role="treeitem" aria-level={row.depth + 1} aria-selected={selected?.file === row.entry.file}
              onkeydown={(event) => treeKey(event, index)}
              class:active={selected?.file === row.entry.file}
              style:padding-left={`${20 + Math.min(row.depth, 5) * 12}px`}
              disabled={busy}
              onclick={() => selectEntry(row.entry!)}
              title={row.entry.file}
            >
              <SchematicFormatIcon format={row.entry.format} size={18} />
              <span class="row-name truncate">{row.entry.name}</span>
              <span class="row-size">{fmtSize(row.entry.size)}</span>
            </button>
          {/if}
        {/each}
      </div>
    {/if}

    {#if selected}
      <div class="file-actions">
        <button class="btn btn-text btn-sm" onclick={startRename} disabled={busy || loading}>
          <NavIcon name="edit" size={13} />重命名
        </button>
        <button class="btn btn-text btn-sm" onclick={openFile} disabled={busy || loading}>
          <NavIcon name="external" size={13} />打开
        </button>
        <button class="btn btn-text btn-sm danger" onclick={() => (deleteOpen = true)} disabled={busy || loading}>
          <NavIcon name="delete" size={13} />删除
        </button>
      </div>
    {/if}
  </section>

  <section class="card viewer" class:fullscreen aria-label="3D 预览" bind:this={viewer}>
    <header class="panel-head">
      <div class="panel-title">
        <h2>3D 预览</h2>
        <span class="truncate" title={selected?.file}>{selected?.file || '选择投影文件开始预览'}</span>
      </div>
      <button class="btn btn-text btn-sm" onclick={downloadPreview} disabled={!preview}>
        <NavIcon name="save" size={13} />下载截图
      </button>
      <button class="btn btn-text btn-sm" onclick={toggleFullscreen} disabled={changingFullscreen || (!preview && !fullscreen)}>
        <NavIcon name={fullscreen ? 'restore' : 'maximize'} size={13} />{fullscreen ? '退出全屏' : '全屏'}
      </button>
    </header>

    {#if preview || previewLoading}
      <div class="viewer-toolbar">
        <div class="tool-group">
          <span class="tool-label">相机</span>
          <button class:active={!orbit} aria-pressed={!orbit} onclick={() => (cameraMode = 'free')}>自由</button>
          <button class:active={orbit} aria-pressed={orbit} disabled={reduced.current}
            title={reduced.current ? '已按系统减少动态偏好暂停环绕' : '自动环绕'}
            onclick={() => (cameraMode = 'orbit')}>环绕</button>
        </div>
        <div class="tool-group">
          <span class="tool-label">视角</span>
          <button onclick={() => applyView('reset')}>重置</button>
          <button onclick={() => applyView('iso')}>等轴</button>
          <button onclick={() => applyView('front')}>正面</button>
          <button onclick={() => applyView('side')}>侧面</button>
          <button onclick={() => applyView('top')}>顶面</button>
        </div>
        <div class="tool-group right">
          <div class="seg mini">
            <button class:active={mode === 'solid'} aria-pressed={mode === 'solid'} onclick={() => (mode = 'solid')}>实体</button>
            <button class:active={mode === 'wireframe'} aria-pressed={mode === 'wireframe'} onclick={() => (mode = 'wireframe')}>线框</button>
          </div>
          <label class="check-inline">
            <input type="checkbox" bind:checked={highlight} />
            选区
          </label>
          <label class="check-inline">
            <input type="checkbox" bind:checked={showHelpers} />
            辅助
          </label>
        </div>
      </div>
    {/if}

    <div class="preview-stage">
      {#if previewLoading}
        <div class="stage-state"><LoadingSpinner text="正在解析投影…" /></div>
      {:else if preview}
        <SchematicPreview
          bind:this={previewRef}
          data={preview}
          wireframe={mode === 'wireframe'}
          highlightSelection={highlight}
          autoOrbit={orbit}
          layerMode={layerMode}
          layerIndex={layerIndex}
          showHelpers={showHelpers}
          gpuPreference={gpuPreference}
          version={version}
        />
        {#if blockListOpen}
          <div id="material-list" class="material-list floating-surface" transition:surface={'materials'}
            role="region" aria-label="材料清单">
            <div class="material-head">
              <span>材料清单</span>
              <span>共 {materials.length} 种 · 数量降序</span>
              <button class="btn-icon" aria-label="关闭材料清单" title="关闭材料清单" bind:this={closeMaterialsButton} onclick={toggleMaterials}>
                <NavIcon name="close" size={12} />
              </button>
            </div>
            {#each shownMaterials as item (item.id)}
              <div class="material-row" title={item.id}>
                <span class="material-name truncate">{blockDisplayName(item.id)}</span>
                {#if stateDisplay(item.id)}
                  <span class="material-state truncate">{stateDisplay(item.id)}</span>
                {/if}
                <span class="material-count">{item.count.toLocaleString()}</span>
              </div>
            {/each}
            {#if materials.length > 300}
              <div class="block-more">界面仅显示前 300 种，复制与导出包含全部材料</div>
            {/if}
          </div>
        {/if}
      {:else}
        <div class="stage-state">请选择投影文件以查看 3D 模型</div>
      {/if}
    </div>

    {#if preview}
      <div class="layer-bar">
        <span class="tool-label">切层</span>
        <div class="seg mini">
          <button class:active={layerMode === 'all'} aria-pressed={layerMode === 'all'} onclick={() => (layerMode = 'all')}>全部</button>
          <button
            class:active={layerMode === 'multi'} aria-pressed={layerMode === 'multi'}
            onclick={() => (layerMode = 'multi')}
          >
            多层
          </button>
          <button class:active={layerMode === 'single'} aria-pressed={layerMode === 'single'} onclick={() => (layerMode = 'single')}>单层</button>
        </div>
        {#if layerMode !== 'all'}
          <input
            class="layer-range"
            aria-label="预览层数"
            aria-valuetext={`${layerMode === 'multi' ? '第 1 至' : '第'} ${layerIndex + 1} 层，共 ${preview.grid_height} 层`}
            use:layerRange={layerMode}
            type="range"
            min="0"
            max={Math.max(0, preview.grid_height - 1)}
            step="1"
            bind:value={layerIndex}
          />
          <span class="layer-label">
            {layerMode === 'multi' ? '1–' : ''}<span style:min-width={`${String(preview.grid_height).length}ch`}>{layerIndex + 1}</span> / {preview.grid_height} 层
          </span>
        {/if}
        <button class="btn btn-text btn-sm materials" bind:this={materialsButton} onclick={toggleMaterials}
          aria-expanded={blockListOpen} aria-controls={blockListOpen ? 'material-list' : undefined}>
          <NavIcon name="file" size={14} />材料清单 ({materials.length})
        </button>
      </div>

      <div class="preview-meta">
        <span class="chip">{selectedFormat || preview.extension}</span>
        <span>{selectedMeta}</span>
        {#if preview.downsampled}
          <span class="chip warn">
            {preview.sparse ? '非空气抽样' : `采样 1/${preview.stride}`}
          </span>
        {/if}
        <div class="material-actions">
          <button class="btn btn-text btn-sm" onclick={copyMaterials} disabled={!materials.length}>
            <NavIcon name="copy" size={13} />复制清单
          </button>
          <button class="btn btn-text btn-sm" onclick={exportMaterials} disabled={!materials.length}>
            <NavIcon name="download" size={13} />导出 TXT
          </button>
        </div>
      </div>
      {#if preview.warning}
        <div class="preview-warning" title={preview.warning}>{preview.warning}</div>
      {/if}
    {/if}
    <div class="preview-help">
      左键旋转 · 右键平移 · 滚轮缩放 · 单击方块查看坐标
    </div>
  </section>
</div>

<Modal open={errorOpen} title="投影解析失败" width={480} onClose={() => (errorOpen = false)}>
  <p class="error-text">{errorMessage}</p>
  <p class="tip">文件可能已损坏、格式不兼容或使用了暂不支持的 NBT 结构。其他投影文件不受影响。</p>
  {#snippet footer()}
    <button class="btn btn-secondary" onclick={() => (errorOpen = false)}>知道了</button>
  {/snippet}
</Modal>

<Modal open={renameOpen} title="重命名投影" width={440} onClose={() => (renameOpen = false)}>
  <p class="tip">文件会保留原扩展名和所在文件夹。</p>
  <input
    class="input"
    bind:value={renameValue}
    maxlength="120"
    placeholder="新的投影名称"
    aria-label="新的投影名称"
    onkeydown={(e) => e.key === 'Enter' && !e.isComposing && doRename()}
  />
  {#snippet footer()}
    <button class="btn btn-secondary" onclick={() => (renameOpen = false)}>取消</button>
    <button class="btn btn-primary" onclick={doRename} disabled={busy}>{busy ? '处理中…' : '确认重命名'}</button>
  {/snippet}
</Modal>

<Modal open={deleteOpen} title="删除投影" width={460} onClose={() => (deleteOpen = false)}>
  <p class="danger-text">
    确认删除 <b>{selected?.name}</b>？文件将从 schematics 目录永久移除，此操作不可恢复。
  </p>
  {#snippet footer()}
    <button class="btn btn-secondary" onclick={() => (deleteOpen = false)}>取消</button>
    <button class="btn btn-danger" onclick={doDelete} disabled={busy}>{busy ? '删除中…' : '确认删除'}</button>
  {/snippet}
</Modal>

<style>
  .schematic-page {
    font-variant-numeric: tabular-nums;
    display: grid;
    grid-template-columns: clamp(215px, 33%, 285px) minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    flex: 1;
    gap: 15px;
    min-width: 0;
    min-height: 0;
  }
  .file-panel, .viewer {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 14px 12px;
    overflow: auto;
  }
  .panel-head { display: flex; align-items: center; gap: 3px; }
  .panel-head button { flex: none; }
  .panel-title { flex: 1; min-width: 0; }
  .panel-title h2 { margin: 0; font-size: var(--fs-body); line-height: var(--lh-heading); font-weight: 600; }
  .panel-title span { display: block; margin-top: 3px; color: var(--text-dim); font-size: 12px; }
  .filter-row { flex: none; display: flex; align-items: center; position: relative; color: var(--text-dim); }
  .filter-row :global(svg) { position: absolute; left: 10px; pointer-events: none; }
  .filter-row .input { width: 100%; padding-left: 31px; }
  .tree { flex: 1; min-height: 80px; overflow-y: auto; overflow-x: hidden; }
  .tree-row {
    width: 100%;
    min-height: 32px;
    display: flex;
    align-items: center;
    gap: 5px;
    text-align: left;
    border-radius: 5px;
    color: var(--text);
    font-size: 12px;
    padding-right: 5px;
  }
  .tree-row:hover, .tree-row:focus-visible { background: var(--pcl-hover); }
  .file-row.active { background: var(--pcl-active); color: var(--primary); }
  .row-name { flex: 1; min-width: 0; }
  .row-count, .row-size { color: var(--text-dim); font-size: 10.5px; flex: none; }
  .chev {
    display: flex;
    transform: rotate(-90deg);
    width: 11px;
    justify-content: center;
    color: var(--text-dim);
    transition: transform var(--dur-ui) var(--spring-ui);
  }
  .chev.open { transform: rotate(0); }
  .folder-icon { color: var(--primary); }
  .file-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 4px;
    margin-top: auto;
    padding-top: 7px;
    border-top: 1px solid var(--border);
  }
  .btn-sm { padding: 0 5px; gap: 5px; font-size: 12px; }
  .danger { color: var(--err); }
  .empty-formats { font-size: 11px; color: var(--text-dim); overflow-wrap: anywhere; }
  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 9px;
    margin: auto 0;
    text-align: center;
    font-size: 13px;
  }
  .viewer { container-type: inline-size; }
  .viewer.fullscreen {
    position: fixed;
    inset: 0;
    z-index: 100;
    width: 100vw;
    height: 100vh;
    padding: 14px 20px;
    border-radius: 0;
    background-color: var(--card);
  }
  .viewer::backdrop { background-color: var(--bg); }
  .viewer-toolbar, .tool-group, .layer-bar, .preview-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px 8px;
    font-size: 12px;
    color: var(--text-dim);
  }
  .tool-group { gap: 2px; }
  .tool-group.right { margin-left: auto; gap: 8px; }
  .tool-label { margin-right: 2px; }
  .tool-group button, .seg button {
    min-height: 24px;
    padding: 0 5px;
    border-radius: 4px;
    color: var(--text);
    font-size: 12px;
  }
  .tool-group button:hover, .seg button:hover { background: var(--pcl-hover); }
  .tool-group button.active, .seg button.active { background: var(--pcl-active); color: var(--primary); }
  .seg.mini { display: inline-flex; border: 1px solid var(--border); border-radius: 4px; overflow: hidden; }
  .seg.mini button { padding: 0 7px; border-radius: 0; }
  .check-inline { display: flex; align-items: center; gap: 4px; color: var(--text); }
  .check-inline input { margin: 0; }
  .preview-stage {
    flex: 1;
    min-height: 145px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-deep);
    overflow: hidden;
    position: relative;
  }
  .stage-state {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--text-dim);
    font-size: 13px;
    text-align: center;
    padding: 12px;
  }
  .layer-range {
    --layer-thumb: 16px;
    flex: 1;
    min-width: 70px;
    height: 28px;
    margin: 0;
    padding: 0;
    background: transparent;
    appearance: none;
    touch-action: none;
    cursor: pointer;
  }
  .layer-range::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: var(--radius-sm);
    background: var(--border);
  }
  .layer-range::-webkit-slider-thumb {
    appearance: none;
    width: var(--layer-thumb);
    height: var(--layer-thumb);
    margin-top: calc((4px - var(--layer-thumb)) / 2);
    background: var(--action);
    border: 2px solid var(--content-solid);
    border-radius: 50%;
    box-shadow: var(--shadow-1);
    transition: transform var(--dur-press) var(--ease-out);
  }
  .layer-range:active::-webkit-slider-thumb { background: var(--selected); }
  @media (prefers-reduced-motion: no-preference) {
    .layer-range:active::-webkit-slider-thumb { transform: scale(1.16); }
  }
  @media (prefers-contrast: more), (forced-colors: active) {
    .layer-range::-webkit-slider-thumb { outline: 1px solid currentColor; }
    .layer-range::-webkit-slider-runnable-track { border: 1px solid currentColor; }
  }
  .layer-label { white-space: nowrap; font-variant-numeric: tabular-nums; }
  .layer-label span { display: inline-block; text-align: end; }
  .materials, .material-actions { margin-left: auto; }
  .materials[aria-expanded="true"] { background: var(--pcl-active); }
  .material-actions { display: flex; gap: 4px; }
  .preview-meta { gap: 3px 8px; font-size: 11.5px; overflow-wrap: anywhere; }
  .chip { padding: 2px 6px; border-radius: 4px; background: var(--pcl-hover); color: var(--primary); }
  .chip.warn { background: color-mix(in srgb, var(--warn) 14%, transparent); color: var(--warn); }
  .preview-warning { font-size: 12px; color: var(--warn); line-height: 1.5; max-height: 3em; overflow: auto; overflow-wrap: anywhere; }
  .preview-help { font-size: 11px; color: var(--text-dim); }
  .material-list {
    position: absolute;
    z-index: 3;
    top: 8px;
    right: 8px;
    max-height: calc(100% - 16px);
    width: min(380px, calc(100% - 16px));
    overflow: auto;
    border-radius: var(--radius);
    transform-origin: calc(100% - 50px) 100%;
  }
  .material-head {
    position: sticky;
    top: 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 3px 3px 3px 10px;
    border-bottom: 1px solid var(--border);
    background: var(--content-solid);
    font-size: 12px;
    color: var(--text-dim);
  }
  .material-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr) auto;
    align-items: center;
    gap: 8px;
    padding: 5px 10px;
    font-size: 12px;
  }
  .material-row:hover { background: var(--pcl-hover); }
  .material-name { min-width: 0; }
  .material-name:nth-last-child(2) { grid-column: 1 / span 2; }
  .material-state { min-width: 0; font-family: monospace; font-size: 11px; color: var(--text-dim); }
  .material-count { grid-column: 3; font-variant-numeric: tabular-nums; color: var(--primary); }
  .block-more { font-size: 11px; color: var(--text-dim); padding: 5px 10px; }
  .error-text, .danger-text { color: var(--err); font-size: 14px; line-height: 1.65; margin: 0; overflow-wrap: anywhere; }
  .tip { color: var(--text-dim); font-size: 13px; line-height: 1.6; margin: 0 0 9px; }
  @container (max-width: 510px) {
    .viewer-toolbar .tool-label { display: none; }
    .viewer-toolbar .tool-group { gap: 1px; }
    .viewer-toolbar .tool-group.right { gap: 5px; }
  }
  @container (max-width: 465px) {
    .tool-group.right { margin-left: 0; }
    .preview-meta { gap: 5px; }
    .material-actions { margin-left: 0; }
    .panel-head button :global(svg) { display: none; }
  }
  @media (max-height: 550px) {
    .viewer { gap: 5px; }
    .preview-help { display: none; }
  }
  @media (max-width: 780px) {
    .schematic-page {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: max(230px, 32vh) max(425px, 65vh);
      flex: none;
    }
  }
</style>
