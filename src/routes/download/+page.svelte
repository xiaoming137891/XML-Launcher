<script lang="ts">
  import Confirm from '$lib/components/Confirm.svelte';
  import SmallAction from '$lib/components/SmallAction.svelte';
  import { selection as slideSelection } from '$lib/selection';
  import { DOWNLOAD_TABS as TABS, home } from '$lib/stores/home';
  import { onMount, onDestroy, tick } from 'svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import { arrowFocus, foldLayout, navigatePane, surface } from '$lib/motion';
  import VersionIcon from '$lib/components/VersionIcon.svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import LoadingSpinner from '$lib/components/LoadingSpinner.svelte';
  import OptiFabric from './OptiFabric.svelte';
  import { slideSwitch } from '$lib/fluid-controls';
  import { open, save } from '@tauri-apps/plugin-dialog';
  import { join } from '@tauri-apps/api/path';
  import { choosePack, importPack, importingPack } from '$lib/modpacks';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { call, CMD, fmtCount, fmtSize, fmtTime } from '$lib/api';
  import type {
    DependencyChoice,
    LoaderVersion,
    LocalVersion,
    McmodInfo,
    ProjectVersion,
    RemoteVersion,
    SearchHit,
    Settings
  } from '$lib/types';
  import {
    versions,
    currentVersion,
    settings,
    hint,
    loaderLabel
  } from '$lib/stores/app';

  type TabKey = typeof TABS[number]['k'];
  type DownloadSource = 'auto' | 'official' | 'mirror';
  type ContentSource = 'modrinth' | 'curseforge';

  interface InstallIntent {
    projectId: string;
    source: string;
    projectType: string;
    targetName: string;
    gameVersion: string;
    loader: string;
    pv: ProjectVersion;
    cancelled: boolean;
    withOptional?: boolean;
  }

  const CONTENT_SOURCES: Array<{ k: ContentSource; t: string }> = [
    { k: 'modrinth', t: 'Modrinth' },
    { k: 'curseforge', t: 'CurseForge' }
  ];
  const LOADER_FILTERS = [
    { k: '', t: '全部加载器' },
    { k: 'forge', t: 'Forge' },
    { k: 'fabric', t: 'Fabric' },
    { k: 'neoforge', t: 'NeoForge' },
    { k: 'quilt', t: 'Quilt' }
  ];

  const LOADERS = [
    { k: 'vanilla', t: '原版', d: '官方纯净版' },
    { k: 'forge', t: 'Forge', d: '老牌加载器' },
    { k: 'neoforge', t: 'NeoForge', d: 'Forge 社区分支' },
    { k: 'fabric', t: 'Fabric', d: '轻量、更新快' },
    { k: 'quilt', t: 'Quilt', d: 'Fabric 分支' },
    { k: 'optifine', t: 'OptiFine', d: '高清修复 · 官方安装器' }
  ];
  const TYPE_LABEL: Record<string, string> = {
    mod: 'Mod',
    modpack: '整合包',
    datapack: '数据包',
    resourcepack: '资源包',
    shader: '光影包'
  };

  let pane: HTMLElement;
  type ListOrigin = { key: string; scrollTop: number };
  let gameOrigin: ListOrigin;
  let resourceOrigin: ListOrigin;
  const overlaySelector = '[aria-modal="true"], .dock-btn[aria-expanded="true"]';
  let tab = $state<TabKey>('vanilla');
  const visibleTabs = $derived(TABS.filter(item =>
    item.k === 'vanilla' || item.k === tab || !$home.hidden.includes('/download?tab=' + item.k)));
  let source = $state<DownloadSource>('auto');
  let sourceSaving = $state(false);
  let sourceTouched = false;

  // 原版 / 加载器
  let remote = $state<RemoteVersion[]>([]);
  let remoteLoading = $state(false);
  let remoteReqId = 0;
  let remoteLoaded = $state(false);
  let selectedRemote = $state<RemoteVersion | null>(null);
  let loaderMc = $state('');
  let loaderKind = $state('vanilla');
  let loaderExpanded = $state(false);
  let loaderVersions = $state<LoaderVersion[]>([]);
  let loaderLoading = $state(false);
  let loaderVersion = $state('');
  let withFabricApi = $state(true);
  let bridge = $state<{ fileId: string; optifine: string } | undefined>();
  let installing = $state(false);
  let loaderReqId = 0;

  // 搜索 / 浏览
  let query = $state('');
  let hits = $state<SearchHit[]>([]);
  let searchStatus = $state<'idle' | 'loading' | 'error' | 'ok'>('idle');
  let searchError = $state('');
  let searched = $state('');
  let resultPage = $state(1);
  let totalHits = $state(0);
  let contentSource = $state<ContentSource>('modrinth');
  const pageSize = $derived(contentSource === 'curseforge' ? 12 : 30);
  const pageCount = $derived(Math.ceil(totalHits / pageSize));
  let browseGame = $state('');
  let browseLoader = $state('');
  let category = $state('');
  let order = $state('');
  type Category = {id:string;name:string;slug:string};
  let categories = $state<Category[]>([]);
  let categoryError = $state(false);
  const categoryCache = new Map<string,Category[]>();
  const names:Record<string,string>={
    adventure:'冒险',challenging:'挑战',combat:'战斗','kitchen-sink':'综合',lightweight:'轻量',magic:'魔法',multiplayer:'多人游戏',
    optimization:'优化',quests:'任务',technology:'科技',decoration:'装饰',economy:'经济',equipment:'装备',food:'食物',
    'game-mechanics':'游戏机制',library:'前置库',management:'管理',minigame:'小游戏',mobs:'生物',social:'社交',storage:'存储',
    transportation:'交通',utility:'实用工具',worldgen:'世界生成',audio:'音效',blocks:'方块','core-shaders':'核心着色器',cursed:'趣味',
    entities:'实体',environment:'环境',fonts:'字体',gui:'界面',items:'物品',locale:'本地化',modded:'模组支持',models:'模型',
    realistic:'写实',simplistic:'简约',themed:'主题',tweaks:'改良','vanilla-like':'原版风格',atmosphere:'大气',bloom:'泛光',
    cartoon:'卡通','colored-lighting':'彩色光照',fantasy:'奇幻',foliage:'植被',high:'高配置',low:'低配置',medium:'中配置',
    'path-tracing':'路径追踪',potato:'极低配置',reflections:'反射',screenshot:'截图','semi-realistic':'半写实',shadows:'阴影',
    exploration:'探索', 'small / light':'轻量', 'vanilla+':'原版增强', 'extra large':'大型', 'tech':'科技',
    'adventure and rpg':'冒险与角色扮演', 'skyblock':'空岛', 'map based':'基于地图', 'sci-fi':'科幻',
    'hardcore':'极限生存','combat / pvp':'战斗','server utility':'服务器工具','world gen':'世界生成'
  };
  function categoryName(value: string) {
    const key = value.trim().toLowerCase();
    return Object.hasOwn(names, key) ? names[key] : value;
  }
  $effect(()=>{
    const type=tab;
    const source=contentSource;
    const key=source + '/' + type;
    categoryError=false;
    categories=categoryCache.get(key)??[];
    if(type==='vanilla'||type==='datapack'||categoryCache.has(key)) return;
    let active=true;
    void call<Category[]>(CMD.resourceCategories,{source,projectType:type}).then(r=>{
      if(!active)return;
      if(r.code===200 && Array.isArray(r.data)){
        categories=r.data;
        categoryCache.set(key,r.data);
      } else categoryError=true;
    });
    return ()=>{active=false;};
  });
  let browseReqId = 0;
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let lastQuery = '';
  let lastSearchAt = 0;
  const DEBOUNCE_MS = 250;
  const DEDUP_MS = 3000; // 3 秒内同一关键词不重复请求

  // 详情
  let detail = $state<SearchHit | null>(null);
  let detailLoading = $state(false);
  let detailError = $state('');
  let detailVersions = $state.raw<ProjectVersion[]>([]);
  let selectedPv = $state.raw<ProjectVersion | null>(null);
  let versionFilter = $state('all');
  let fileQuery = $state('');
  const filesPerPage = 40;
  let filePage = $state(1);
  let curseforgeNext = $state<number | null>(null);
  let curseforgeLoading = $state(false);
  let curseforgeError = $state('');
  let modTarget = $state('');
  let choosingModTarget = $state(false);
  let collapsedGroups = $state<Record<string, boolean>>({});
  let detailReq = 0;
  let modpackVersionName = $state('');
  let installingKey = $state('');
  let savingPack = $state(false);
  let savingMod = $state(false);
  let deferAssets = $state(false);
  let worlds = $state<string[]>([]);
  let world = $state('');
  $effect(() => {
    const version = targetName;
    if (!version || !detail || detailKind !== 'datapack') return;
    let active = true;
    world = '';
    worlds = [];
    void call<string[]>(CMD.listWorlds,{version}).then(r => {
      if (active && r.code === 200 && r.data) worlds = r.data;
    });
    return () => {active = false;};
  });
  let mcmod = $state<McmodInfo | null>(null);
  let mcmodLoading = $state(false);
  let mcmodError = $state('');
  let mcmodReq = 0;
  const mcmodCache = new Map<string, McmodInfo>();

  // 依赖 / 覆盖确认
  let depOpen = $state(false);
  let depLoading = $state(false);
  let depOptional = $state<DependencyChoice[]>([]);
  let depIncompatible = $state<DependencyChoice[]>([]);
  let pendingIntent = $state<InstallIntent | null>(null);
  let overwriteIntent = $state<InstallIntent | null>(null);

  const targetName = $derived($currentVersion || $settings?.selected_version || '');
  const targetObj = $derived<LocalVersion | undefined>($versions.find((v) => v.name === targetName));
  const targetMc = $derived(targetObj?.game_version || '');
  const targetLoader = $derived(targetObj && targetObj.loader !== 'vanilla' ? targetObj.loader : '');
  const versionGroups = $derived.by(() => {
    const groups = [
      { label: '正式版', icon: 'Grass', versions: [] as RemoteVersion[] },
      { label: '预览版', icon: 'CommandBlock', versions: [] as RemoteVersion[] },
      { label: '远古版', icon: 'CobbleStone', versions: [] as RemoteVersion[] },
      { label: '愚人节版', icon: 'GoldBlock', versions: [] as RemoteVersion[] }
    ];
    for (const v of remote) {
      let group = 2;
      if (v.kind === 'release') group = 0;
      if (v.kind === 'special') group = 3;
      if (v.kind === 'snapshot') {
        const date = new Date(Date.parse(v.release_time) + 2 * 3600 * 1000);
        const isAprilFools = date.getUTCMonth() === 3 && date.getUTCDate() === 1;
        const special = /^(20w14infinite|20w14∞|3d shareware v1\.34|1\.rv-pre1|15w14a|2\.0|22w13oneblockatatime|23w13a_or_b|24w14potato|25w14craftmine|26w14a)$/i;
        group = isAprilFools || special.test(v.id) ? 3 : /^1\.\d+(\.\d+)?$/.test(v.id) ? 0 : 1;
      }
      groups[group].versions.push(v);
    }
    for (const g of groups) g.versions.sort((a, b) => Date.parse(b.release_time) - Date.parse(a.release_time));
    return groups;
  });
  const releases = $derived(versionGroups[0].versions);
  const listedVersions = $derived(tab === 'mod' ? remote : releases);
  const latest = $derived.by(() => {
    const release = releases[0];
    const snapshot = versionGroups[1].versions[0];
    return versionGroups.filter((group, i) => {
      if (i === 0) return !!release;
      if (i === 1) return snapshot && (!release || Date.parse(snapshot.release_time) > Date.parse(release.release_time));
      return false;
    });
  });
  const selectedIcon = $derived(selectedRemote
    ? versionGroups.find((g) => g.versions.some((v) => v.id === selectedRemote?.id))?.icon || 'Grass'
    : 'Grass');
  const installedGames = $derived(new Set($versions.flatMap((v) => [v.game_version, v.name])));
  let folded = $state([true, true, true, true]);
  const sortedLoaderVersions = $derived(
    [...loaderVersions].sort((a, b) => Number(b.stable) - Number(a.stable))
  );
  const isSearchTab = $derived(tab !== 'vanilla');
  const panePosition = $derived<[number, number]>([
    detail || (tab === 'vanilla' && selectedRemote) ? 1 : 0,
    TABS.findIndex((item) => item.k === tab)
  ]);
  const detailKind = $derived(detail?.project_type || tab);
  const detailGameVersions = $derived(collectGameVersions(detailVersions));
  const matchingFiles = $derived.by(() => {
    const words = fileQuery.trim().toLowerCase().split(/\s+/).filter(Boolean);
    return detailKind === 'mod' && words.length ? detailVersions.filter(pv => {
      const text = [pv.name, pv.version_number, pv.filename, ...pv.game_versions].join(' ').toLowerCase();
      return words.every(word => text.includes(word));
    }) : detailVersions;
  });
  const detailGroups = $derived.by(() => {
    const groups = groupProjectVersions(matchingFiles, versionFilter);
    if (detailKind === 'modpack') {
      for (const group of groups) group.items.sort((a,b) => Number(b.version_type === 'release') - Number(a.version_type === 'release'));
    }
    return groups;
  });
  const detailFileCount = $derived(detailGroups.reduce((count, group) => count + group.items.length, 0));
  const detailPages = $derived(Math.ceil(detailFileCount / filesPerPage));
  const shownGroups = $derived.by(() => {
    if (detailKind !== 'mod') return detailGroups;
    const start = (filePage - 1) * filesPerPage;
    const end = start + filesPerPage;
    let offset = 0;
    return detailGroups.flatMap(group => {
      const first = offset;
      offset += group.items.length;
      if (offset <= start || first >= end) return [];
      return [{ key: group.key, items: group.items.slice(Math.max(start - first, 0), end - first) }];
    });
  });
  const compatibleModTargets = $derived(detailKind === 'mod' && selectedPv ? $versions.filter(version =>
    !version.installing && version.loader !== 'vanilla' && !!version.loader &&
    selectedPv?.game_versions.some(mc => mc.toLowerCase() === version.game_version.toLowerCase()) &&
    selectedPv?.loaders.some(loader => loader.toLowerCase() === version.loader.toLowerCase())) : []);
  const modInstallTarget = $derived(compatibleModTargets.find(v => v.name === modTarget));
  const detailLatest = $derived(latestPublished(detailVersions));
  const detailMcSummary = $derived(mcRangeLabel(detailVersions));
  const detailLoaderSummary = $derived(loaderSummaryLabel(detailVersions, detailKind));
  const installNeedsTarget = $derived(detailKind !== 'modpack' && detailKind !== 'mod' && !targetName);

  $effect(() => {
    const saved = $settings?.download_source as DownloadSource | undefined;
    if (!sourceTouched && saved) source = saved;
  });

  onMount(() => {
    const params = new URLSearchParams(window.location.search);
    const requested = params.get('tab');
    if (requested === 'vanilla') requestedVersion = params.get('version');
    const initial = TABS.find((item) => item.k === requested);
    void loadRemote();
    if (initial) switchTab(initial.k);
    function back(event: KeyboardEvent) {
      if (event.defaultPrevented || event.isComposing || event.key !== 'Escape' ||
          (event.target instanceof Element && event.target.closest('.hint-layer')) ||
          document.querySelector(overlaySelector)) return;
      if (detail) closeDetail();
      else if (tab === 'vanilla' && selectedRemote) backToList();
      else return;
      event.preventDefault();
      event.stopImmediatePropagation();
    }
    window.addEventListener('keydown', back, true);
    return () => window.removeEventListener('keydown', back, true);
  });

  onDestroy(() => {
    if (searchTimer) clearTimeout(searchTimer);
    detailReq++;
  });

  let requestedVersion: string | null = null;
  async function loadRemote() {
    const req = ++remoteReqId;
    remoteLoading = true;
    try {
      const r = await call<RemoteVersion[]>(CMD.fetchRemoteVersions);
      if (req !== remoteReqId) return;
      if (r.code === 200 && r.data) {
        remote = r.data;
        if (requestedVersion && tab === 'vanilla' && !selectedRemote) {
          const version = remote.find(v => v.id === requestedVersion);
          requestedVersion = null;
          if (version) {
            const i = versionGroups.findIndex(g => g.versions.includes(version));
            const recent = latest.some(g => g.versions[0].id === version.id);
            if (!recent && i >= 0) folded[i] = false;
            selectVersion(version, (recent ? 'latest:' : 'group:') + version.id);
          } else hint('info', '当前下载源还没有这个版本，请刷新清单或切换下载源');
        }
      } else {
        hint('error', `获取版本清单失败：${r.msg}`);
      }
    } finally {
      if (req === remoteReqId) {
        remoteLoaded = true;
        remoteLoading = false;
      }
    }
  }

  async function changeSource(next: DownloadSource) {
    if (sourceSaving || next === source) return;
    sourceSaving = true;
    sourceTouched = true;
    source = next;
    // 切换下载源必须清空现有搜索结果与状态
    hardResetSearch();
    ++remoteReqId;
    ++loaderReqId;
    remote = [];
    remoteLoaded = false;
    selectedRemote = null;
    loaderVersions = [];
    loaderVersion = '';
    hint('info', '下载源已切换，正在重新读取版本清单…');
    try {
      const s = $settings;
      if (s) {
        const updated: Settings = { ...s, download_source: next };
        settings.set(updated);
        const r = await call(CMD.saveSettings, { settings: updated });
        if (r.code !== 200) hint('error', `保存下载源失败：${r.msg}`);
      }
      await loadRemote();
    } finally {
      sourceSaving = false;
    }
  }

  function switchTab(next: TabKey) {
    if (tab === next) {
      if (detail) closeDetail();
      else if (tab === 'vanilla' && selectedRemote) backToList();
      return;
    }
    pane.scrollTop = 0;
    tab = next;
    if (next !== 'vanilla') requestedVersion = null;
    if (tab === 'datapack') contentSource = 'modrinth';
    hardResetSearch();
    if (next === 'vanilla') {
      if (!remoteLoaded && !remoteLoading) void loadRemote();
      return;
    }
    category = ''; order = '';
    browseGame = next === 'modpack' || next === 'mod' ? '' : targetMc || '';
    browseLoader = '';
    void loadPopular();
  }

  function loadPopular() {
    query = '';
    lastQuery = '';
    return runSearch('');
  }

  function resetSearch() {
    category = ''; order = '';
    browseGame = '';
    browseLoader = '';
    contentSource = 'modrinth';
    void loadPopular();
  }

  function refreshTab(next: TabKey) {
    if (next !== tab) {
      switchTab(next);
      if (next !== 'vanilla') return;
    }
    if (detail) closeDetail();
    if (next === 'vanilla') {
      if (selectedRemote) backToList();
      if (!remoteLoading) void loadRemote();
    } else {
      lastQuery = '';
      void runSearch(normalize(query));
    }
  }

  async function changeContentSource(next: ContentSource) {
    if (next === contentSource) return;
    contentSource = next; category = ''; order = '';
    hardResetSearch();
    if (normalize(query)) await runSearch(normalize(query));
    else await loadPopular();
  }

  async function changeBrowseFilter() {
    hardResetSearch();
    const q = normalize(query);
    if (q) await runSearch(q);
    else await loadPopular();
  }

  // List rows are recreated on return. Restore the exact occurrence, even when
  // the latest release is also visible inside its expanded version group.
  async function focusPane(origin?: ListOrigin) {
    const activeTab = tab;
    await tick();
    if (!pane?.isConnected || tab !== activeTab) return;
    const selector = origin ? `[data-list-key="${CSS.escape(origin.key)}"]` : '[data-detail-back]';
    const target = pane.querySelector<HTMLButtonElement>(selector);
    if (!target) return;
    pane.scrollTop = origin?.scrollTop ?? 0;
    if (!document.querySelector(overlaySelector) && !document.activeElement?.closest('.refresh, .hint-layer')) {
      target.focus({ preventScroll: true });
    }
  }

  function selectVersion(v: RemoteVersion, key: string) {
    gameOrigin = { key, scrollTop: pane.scrollTop };
    selectedRemote = v;
    loaderMc = v.id;
    loaderExpanded = false;
    void changeLoaderKind('vanilla');
    void focusPane();
  }

  function backToList() {
    ++loaderReqId;
    selectedRemote = null;
    void focusPane(gameOrigin);
  }

  function toggleLoader(kind: string) {
    if (kind === loaderKind) {
      loaderExpanded = !loaderExpanded;
    } else {
      loaderExpanded = true;
      void changeLoaderKind(kind);
    }
  }

  async function loadLoaderVersions() {
    if (!loaderMc) return;
    const reqId = ++loaderReqId;
    if (loaderKind === 'vanilla') {
      loaderVersions = [{ version: loaderMc, stable: true }];
      loaderVersion = loaderMc;
      loaderLoading = false;
      return;
    }
    loaderLoading = true;
    loaderVersions = [];
    loaderVersion = '';
    try {
      const r = await call<LoaderVersion[]>(CMD.fetchLoaderVersions, {
        loader: loaderKind,
        mcVersion: loaderMc
      });
      if (reqId !== loaderReqId) return;
      if (r.code === 200 && r.data) {
        loaderVersions = r.data;
        loaderVersion = r.data.find((v) => v.stable)?.version ?? r.data[0]?.version ?? '';
      } else {
        hint('error', `获取 ${loaderKind} 版本失败：${r.msg}`);
      }
    } finally {
      if (reqId === loaderReqId) loaderLoading = false;
    }
  }

  async function changeLoaderKind(kind: string) {
    if (kind !== 'fabric') bridge = undefined;
    loaderKind = kind;
    await loadLoaderVersions();
  }

  async function copyGameDirectory() {
    const r = await call<string>(CMD.getGameDir);
    if (r.code !== 200 || !r.data) { hint('error', r.msg); return; }
    try {
      await navigator.clipboard.writeText(r.data);
      hint('success', '已复制游戏目录，请粘贴到 OptiFine 安装器的 Folder 栏');
    } catch { hint('error', '请在安装器中选择游戏目录：' + r.data); }
  }

  function openOptiFine(file: string) {
    const url = file ? 'https://optifine.net/adloadx?f=' + encodeURIComponent(file) : 'https://optifine.net/downloads';
    openUrl(url).catch(() => hint('error', '请在浏览器中打开 ' + url));
  }

  async function installLoader() {
    if (installing || !loaderMc || loaderKind === 'optifine') return;
    if (loaderKind !== 'vanilla' && !loaderVersion) {
      hint('error', '请选择加载器版本');
      return;
    }
    // 安装期间界面仍可操作，后续步骤必须使用开始安装时的选择。
    const mc = loaderMc;
    const kind = loaderKind;
    const version = loaderVersion;
    const withApi = withFabricApi;
    const addon = kind === 'fabric' && bridge ? { ...bridge } : undefined;
    if (addon && !addon.fileId) return;
    const selectedBefore = $currentVersion || $settings?.selected_version || '';
    installing = true;
    try {
      const r = await call<string>(CMD.installLoader, {
        mcVersion: mc,
        loader: kind,
        loaderVersion: version
      });
      if (r.code !== 200 || !r.data) {
        hint('error', `安装失败：${r.msg}`);
        return;
      }
      const installed = r.data;
      const current = $currentVersion || $settings?.selected_version || '';
      if (!current || current === selectedBefore) {
        currentVersion.set(installed);
        await saveSelectedVersion(installed);
      }
      const failed: string[] = [];
      if (kind === 'fabric' && withApi) {
        const api = await call<string[]>(CMD.installFabricApi, {
          version: installed,
          mcVersion: mc
        });
        if (api.code !== 200) failed.push('Fabric API 未安装：' + api.msg);
      }
      if (addon) {
        const r = await call<string[]>(CMD.installOptiFabric, { version: installed, ...addon });
        if (r.code !== 200) failed.push('OptiFabric 未安装：' + r.msg);
      }
      await refreshVersions();
      if (failed.length) hint('error', installed + ' 已安装。' + failed.join('。'));
      else if (addon && !addon.optifine) hint('info', '已安装 Fabric 和 OptiFabric。启动前请将匹配的 OptiFine 放入 mods。');
      else hint('success', (addon ? 'Fabric、OptiFabric 和 OptiFine' : LOADERS.find(l => l.k === kind)?.t) + ' 安装完成：' + installed);
    } finally {
      installing = false;
    }
  }

  async function saveSelectedVersion(name: string) {
    const s = $settings;
    if (!s) return;
    const updated: Settings = { ...s, selected_version: name };
    settings.set(updated);
    await call(CMD.saveSettings, { settings: updated });
  }

  async function refreshVersions() {
    const r = await call<LocalVersion[]>(CMD.getLocalVersions);
    if (r.code === 200 && r.data) versions.set(r.data);
  }

  // ---------- Modrinth 搜索（防抖 / 去重 / 三态 / 异常捕获） ----------
  function normalize(s: string): string {
    return s.replace(/\s+/g, ' ').trim();
  }

  function hardResetSearch() {
    ++browseReqId;
    if (searchTimer) clearTimeout(searchTimer);
    hits = [];
    searchStatus = 'idle';
    searchError = '';
    searched = '';
    detailReq++;
    if (pendingIntent) pendingIntent.cancelled = true;
    pendingIntent = null;
    overwriteIntent = null;
    depOpen = false;
    depLoading = false;
    detail = null;
    detailVersions = [];
    resetFileBrowser();
    selectedPv = null;
    detailError = '';
    detailLoading = false;
    versionFilter = 'all';
    collapsedGroups = {};
    lastQuery = '';
    lastSearchAt = 0;
  }

  function onInput(event: Event) {
    if (event instanceof InputEvent && event.isComposing) {
      if (searchTimer) clearTimeout(searchTimer);
      return;
    }
    const value = (event.currentTarget as HTMLInputElement).value;
    if (searchTimer) clearTimeout(searchTimer);
    const q = normalize(value);
    if (!q) {
      hardResetSearch();
      void loadPopular();
      return;
    }
    searchTimer = setTimeout(() => runSearch(q), DEBOUNCE_MS);
  }

  function searchNow() {
    lastQuery = '';
    return runSearch(normalize(query));
  }

  async function runSearch(q: string, pageNumber = 1) {
    if (!isSearchTab) return;
    if (searchTimer) clearTimeout(searchTimer);
    const now = Date.now();
    if (q && q === lastQuery && pageNumber === resultPage && now - lastSearchAt < DEDUP_MS && searchStatus !== 'error') return;
    lastQuery = q;
    lastSearchAt = now;
    const reqId = ++browseReqId;
    searchStatus = 'loading';
    searchError = '';
    resultPage = pageNumber;
    pane.scrollTop = 0;
    try {
      const params = {
        query: q,
        projectType: tab,
        gameVersion: browseGame || 'all',
        loader: tab === 'mod' || tab === 'modpack' ? browseLoader || 'all' : '',
        category, order,
        offset: (pageNumber - 1) * pageSize,
        limit: pageSize
      };
      const command = contentSource === 'curseforge' ? CMD.searchCurseforge : CMD.searchModrinth;
      const r = await call<{ hits?: SearchHit[]; total_hits?: number }>(command, params);
      if (reqId !== browseReqId) return;
      if (r.code === 200 && r.data) {
        hits = (r.data.hits ?? []).map((h) => ({ ...h, source: contentSource }));
        totalHits = r.data.total_hits ?? hits.length;
        searched = q;
        searchStatus = 'ok';
      } else {
        searchStatus = 'error';
        searchError = r.msg || '搜索失败';
      }
    } catch (e) {
      if (reqId !== browseReqId) return;
      searchStatus = 'error';
      searchError = e instanceof Error ? e.message : String(e);
    }
  }

  function isGameVersionLike(v: string): boolean {
    const s = v.trim();
    return /^\d+(\.\d+)+([-_ ][\w.∞ -]+)?$/i.test(s) || /^\d{2}w\d{2}[\w∞-]+$/i.test(s) ||
      /^[abc]\d[\w.-]*$/i.test(s) || /^(?:rd|in|inf)-\d+$/i.test(s);
  }

  function isSnapshotVersion(v: string): boolean {
    return /^\d{2}w\d{2}[a-z]$/i.test(v.trim());
  }

  function versionRank(v: string): number[] | null {
    const s = v.trim();
    if (/^\d+(\.\d+)*$/.test(s)) return s.split('.').map(Number);
    const m = /^(\d{2})w(\d{2})[a-z]$/i.exec(s);
    return m ? [2000 + Number(m[1]), Number(m[2])] : null;
  }

  function compareGameVersionDesc(a: string, b: string): number {
    if (isSnapshotVersion(a) !== isSnapshotVersion(b)) {
      return isSnapshotVersion(a) ? 1 : -1;
    }
    const ka = versionRank(a);
    const kb = versionRank(b);
    if (ka && kb) {
      const n = Math.max(ka.length, kb.length);
      for (let i = 0; i < n; i++) {
        const diff = (kb[i] ?? 0) - (ka[i] ?? 0);
        if (diff !== 0) return diff;
      }
      return 0;
    }
    if (ka) return -1;
    if (kb) return 1;
    return b.localeCompare(a, 'en', { numeric: true });
  }

  function collectGameVersions(list: ProjectVersion[]): string[] {
    const set = new Set<string>();
    for (const pv of list) {
      for (const gv of pv.game_versions) {
        if ((detailKind === 'mod' && gv.trim()) || isGameVersionLike(gv)) set.add(gv);
      }
    }
    return [...set].sort(compareGameVersionDesc);
  }

  function primaryGameVersion(pv: ProjectVersion): string {
    const versions = pv.game_versions.filter(gv => detailKind === 'mod' ? !!gv.trim() : isGameVersionLike(gv)).sort(compareGameVersionDesc);
    return versions[0] || '其他';
  }

  function byPublishedDesc(a: ProjectVersion, b: ProjectVersion): number {
    const ta = Date.parse(a.date_published) || 0;
    const tb = Date.parse(b.date_published) || 0;
    if (ta !== tb) return tb - ta;
    return (b.version_number || b.name).localeCompare(a.version_number || a.name, 'en', { numeric: true });
  }

  function groupProjectVersions(
    list: ProjectVersion[],
    filter: string
  ): Array<{ key: string; items: ProjectVersion[] }> {
    if (filter && filter !== 'all') {
      const items = list.filter(
        (pv) => (detailKind !== 'mod' && pv.game_versions.length === 0) || pv.game_versions.includes(filter)
      );
      return items.length ? [{ key: filter, items: [...items].sort(byPublishedDesc) }] : [];
    }
    const map = new Map<string, ProjectVersion[]>();
    for (const pv of list) {
      const key = primaryGameVersion(pv);
      if (!map.has(key)) map.set(key, []);
      map.get(key)!.push(pv);
    }
    return [...map.entries()]
      .map(([key, items]) => ({ key, items: items.sort(byPublishedDesc) }))
      .sort((a, b) => {
        if (a.key === '其他') return 1;
        if (b.key === '其他') return -1;
        return compareGameVersionDesc(a.key, b.key);
      });
  }

  function latestPublished(list: ProjectVersion[]): string {
    let best = '';
    let bestTime = 0;
    for (const pv of list) {
      const t = Date.parse(pv.date_published) || 0;
      if (t > bestTime) {
        bestTime = t;
        best = pv.date_published;
      }
    }
    return best;
  }

  function mcRangeLabel(list: ProjectVersion[]): string {
    const versions = collectGameVersions(list);
    if (versions.length === 0) return 'Minecraft';
    if (versions.length === 1) return `MC ${versions[0]}`;
    return `MC ${versions[versions.length - 1]} – ${versions[0]}`;
  }

  function projectLoaderLabel(name: string): string {
    const map: Record<string, string> = {
      minecraft: 'Minecraft',
      fabric: 'Fabric',
      forge: 'Forge',
      neoforge: 'NeoForge',
      quilt: 'Quilt',
      iris: 'Iris',
      optifine: 'OptiFine',
      canvas: 'Canvas',
      datapack: '数据包'
    };
    return map[name.toLowerCase()] || name;
  }

  function loaderSummaryLabel(list: ProjectVersion[], kind: string): string {
    const names: string[] = [];
    for (const pv of list) {
      for (const loader of pv.loaders) {
        const label = projectLoaderLabel(loader);
        if (label && !names.includes(label)) names.push(label);
      }
    }
    if (names.length > 0) {
      return names.length > 3 ? `${names.slice(0, 3).join(' / ')} 等` : names.join(' / ');
    }
    if (kind === 'modpack') return 'Minecraft 整合包';
    if (kind === 'datapack') return 'Minecraft 数据包';
    if (kind === 'resourcepack') return 'Minecraft 资源包';
    if (kind === 'shader') return 'Minecraft 光影';
    return 'Minecraft';
  }

  function fallbackIcon(event: Event) {
    const img = event.currentTarget as HTMLImageElement;
    if (img.getAttribute('src') !== '/pcl/Icons/NoIcon.png') img.src = '/pcl/Icons/NoIcon.png';
  }

  function mcRange(versions: string[]) {
    const releases = versions.filter((v) => /^\d+(\.\d+)+$/.test(v)).sort(compareGameVersionDesc);
    if (!releases.length) return versions[0];
    return releases.length > 1 ? releases[releases.length - 1] + ' ~ ' + releases[0] : releases[0];
  }

  function channelOf(pv: ProjectVersion): 'release' | 'beta' | 'alpha' {
    const type = (pv.version_type || 'release').toLowerCase();
    if (type.includes('alpha')) return 'alpha';
    if (type.includes('beta')) return 'beta';
    return 'release';
  }

  function channelLabel(pv: ProjectVersion): string {
    return { release: '正式版', beta: '测试版', alpha: '早期测试版' }[channelOf(pv)];
  }

  function channelIcon(pv: ProjectVersion): string {
    return '/pcl/ReleaseTypes/' + { release: 'Release', beta: 'Beta', alpha: 'Alpha' }[channelOf(pv)] + '.png';
  }

  function fmtDownloadCount(n: number): string {
    if (!n || n <= 0) return '0';
    if (n >= 100_000_000) return `${(n / 100_000_000).toFixed(1).replace(/\.0$/, '')} 亿`;
    if (n >= 10_000) {
      const v = n / 10_000;
      return `${v >= 100 ? v.toFixed(0) : v.toFixed(1).replace(/\.0$/, '')} 万`;
    }
    return n.toLocaleString('zh-CN');
  }

  function relativeTime(iso: string): string {
    if (!iso) return '未知';
    const t = Date.parse(iso);
    if (Number.isNaN(t)) return iso;
    const diff = Date.now() - t;
    if (diff < 60_000) return '刚刚';
    if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
    if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} 小时前`;
    if (diff < 30 * 86_400_000) return `${Math.floor(diff / 86_400_000)} 天前`;
    if (diff < 365 * 86_400_000) return `${Math.floor(diff / (30 * 86_400_000))} 个月前`;
    return `${Math.floor(diff / (365 * 86_400_000))} 年前`;
  }

  function detailPageUrl(hit: SearchHit): string {
    const type = hit.project_type || tab;
    const slug = (hit.slug || '').trim();
    if (hit.source === 'curseforge') {
      const paths: Record<string, string> = {
        mod: 'mc-mods',
        modpack: 'modpacks',
        resourcepack: 'texture-packs',
        shader: 'shaders'
      };
      return slug
        ? `https://www.curseforge.com/minecraft/${paths[type] || 'mc-mods'}/${slug}`
        : `https://www.curseforge.com/minecraft/search?search=${encodeURIComponent(hit.title)}`;
    }
    const paths: Record<string, string> = {
      mod: 'mod',
      modpack: 'modpack',
      datapack: 'datapack',
      resourcepack: 'resourcepack',
      shader: 'shader'
    };
    return `https://modrinth.com/${paths[type] || 'mod'}/${slug || hit.project_id}`;
  }

  function openProjectPage() {
    if (!detail) return;
    const url = detailPageUrl(detail);
    openUrl(url).catch(() => hint('error', `无法打开浏览器，请手动访问 ${url}`));
  }

  async function copyProjectName() {
    if (!detail) return;
    const title = detail.title;
    try {
      await navigator.clipboard.writeText(title);
      hint('success', '已复制项目名称');
    } catch {
      try {
        const ta = document.createElement('textarea');
        ta.value = title;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        document.body.removeChild(ta);
        hint('success', '已复制项目名称');
      } catch {
        hint('error', '复制失败，请手动选择名称');
      }
    }
  }

  function closeDetail() {
    detailReq++;
    if (pendingIntent) pendingIntent.cancelled = true;
    pendingIntent = null;
    overwriteIntent = null;
    depOpen = false;
    depLoading = false;
    detail = null;
    detailVersions = [];
    resetFileBrowser();
    selectedPv = null;
    detailError = '';
    detailLoading = false;
    void focusPane(resourceOrigin);
  }

  function closeDetailFor(projectId: string, source: string) {
    if (detail && detail.project_id === projectId && (detail.source || 'modrinth') === source) {
      closeDetail();
    }
  }

  function preferredFile(files: ProjectVersion[]) {
    return (detailKind === 'modpack' ? files.find(pv => pv.version_type === 'release') : null) ?? files[0] ?? null;
  }

  function resetFileBrowser() {
    fileQuery = '';
    filePage = 1;
    curseforgeNext = null;
    curseforgeLoading = false;
    curseforgeError = '';
    modTarget = '';
    choosingModTarget = false;
  }

  async function loadCurseforgeFiles(req: number, hit: SearchHit, initialIndex: number) {
    let index: number | null = initialIndex;
    const seen = new Set(detailVersions.map(file => file.id));
    curseforgeError = '';
    curseforgeLoading = true;
    try {
      while (index !== null && req === detailReq) {
        const pageIndex: number = index;
        const r = await call<{ items: ProjectVersion[]; nextIndex: number | null }>(CMD.getCurseforgeFilePage, {
          projectId: hit.project_id, index: pageIndex
        });
        if (req !== detailReq) return;
        if (r.code !== 200 || !r.data) throw Error(r.msg || '读取 CurseForge 文件失败');
        const { items, nextIndex } = r.data;
        const files = items.filter(file => {
          if (!file.id || seen.has(file.id)) return false;
          seen.add(file.id);
          return true;
        });
        if (nextIndex !== null && (nextIndex <= index || !files.length)) {
          throw Error('CurseForge 重复返回同一页文件');
        }
        const firstPage = detailVersions.length === 0;
        detailVersions = [...detailVersions, ...files];
        curseforgeNext = index = nextIndex;
        if (firstPage || (!selectedPv && files.length)) selectGameVersion(versionFilter);
        detailLoading = false;
      }
    } catch (e) {
      if (req !== detailReq) return;
      const message = e instanceof Error ? e.message : String(e);
      curseforgeNext = index;
      if (detailVersions.length) curseforgeError = message;
      else detailError = message;
    } finally {
      if (req === detailReq) {
        curseforgeLoading = false;
        detailLoading = false;
      }
    }
  }

  async function fetchDetailVersions(req: number, hit: SearchHit, kind: string) {
    const source = hit.source || 'modrinth';
    if (kind === 'mod' && source === 'curseforge') {
      detailLoading = !detailVersions.length;
      detailError = '';
      await loadCurseforgeFiles(req, hit, curseforgeNext ?? 0);
      return;
    }
    // 整合包版本不按当前已安装版本过滤：选择任意版本后，安装器会自动下载
    // 该整合包声明的 Minecraft 版本和加载器。
    const isModpack = kind === 'modpack';
    const gv = kind === 'mod' ? '' : isModpack ? browseGame : targetMc || browseGame || 'all';
    // 只有 Mod 需要加载器筛选；资源包/光影的 loaders 标记是 minecraft/iris 等，
    // 若误传当前版本的 forge/fabric 会得到空列表。
    const ld = isModpack ? browseLoader : kind === 'datapack' ? 'datapack' : '';
    detailLoading = true;
    detailError = '';
    try {
      const r =
        source === 'curseforge'
          ? await call<ProjectVersion[]>(CMD.getCurseforgeVersions, {
              projectId: hit.project_id,
              gameVersion: gv,
              loader: ld
            })
          : await call<ProjectVersion[]>(CMD.getProjectVersions, {
              projectId: hit.project_id,
              gameVersion: gv === 'all' ? '' : gv,
              loader: ld
            });
      if (req !== detailReq) return;
      if (r.code === 200 && r.data) {
        detailVersions = r.data;
        selectedPv = null;
        selectGameVersion(isModpack && browseGame ? browseGame : 'all');
      } else {
        detailError = r.msg || '读取版本列表失败';
      }
    } catch (e) {
      if (req !== detailReq) return;
      detailError = e instanceof Error ? e.message : String(e);
    } finally {
      if (req === detailReq) detailLoading = false;
    }
  }

  async function openDetail(hit: SearchHit) {
    if (searchTimer) clearTimeout(searchTimer);
    resourceOrigin = { key: hit.project_id, scrollTop: pane.scrollTop };
    const req = ++detailReq;
    detail = { ...hit, source: hit.source || 'modrinth' };
    void focusPane();
    modpackVersionName = hit.title?.trim() || '';
    deferAssets = false;
    detailLoading = true;
    detailError = '';
    detailVersions = [];
    resetFileBrowser();
    selectedPv = null;
    versionFilter = 'all';
    collapsedGroups = {};
    mcmod = null;
    mcmodError = '';
    mcmodLoading = false;
    const kind = hit.project_type || tab;
    if (kind === 'mod') loadMcmod(hit.title);
    else mcmodReq++;
    await fetchDetailVersions(req, hit, kind);
  }

  function retryDetail() {
    if (!detail) return;
    const req = ++detailReq;
    void fetchDetailVersions(req, detail, detail.project_type || tab);
  }

  function selectGameVersion(v: string) {
    versionFilter = v;
    filePage = 1;
    const groups = groupProjectVersions(matchingFiles, v);
    const items = groups.flatMap(g => g.items);
    if (!items.some(pv => pv.id === selectedPv?.id)) selectedPv = preferredFile(items);
    void tick().then(() => {
      const chosen = document.querySelector<HTMLElement>('.version-chip.active');
      const track = chosen?.parentElement;
      if (chosen && track) track.scrollLeft = chosen.offsetLeft - (track.clientWidth - chosen.offsetWidth) / 2;
    });
    collapsedGroups = detailKind === 'mod' ? {} : Object.fromEntries(groups.map((group, i) => [group.key,
      i !== 0 && !group.items.some(pv => pv.id === selectedPv?.id)]));
  }

  function changeFilePage(next: number) {
    filePage = next;
    collapsedGroups = {};
    void tick().then(() => pane.querySelector('.version-toolbar')?.scrollIntoView({ block: 'start' }));
  }

  function toggleGroup(key: string) {
    collapsedGroups = { ...collapsedGroups, [key]: !collapsedGroups[key] };
  }

  /** 查询 MC百科中文介绍（同名词条缓存，避免重复请求） */
  async function loadMcmod(title: string) {
    const key = title.trim().toLowerCase();
    if (!key) return;
    const req = ++mcmodReq;
    const cached = mcmodCache.get(key);
    if (cached) {
      mcmod = cached;
      mcmodLoading = false;
      return;
    }
    mcmod = null;
    mcmodError = '';
    mcmodLoading = true;
    try {
      const r = await call<McmodInfo>(CMD.mcmodLookup, { name: title });
      if (req !== mcmodReq) return;
      if (r.code === 200 && r.data) {
        mcmodCache.set(key, r.data);
        mcmod = r.data;
      } else {
        mcmodError = `MC百科查询失败：${r.msg || '未知错误'}`;
      }
    } finally {
      if (req === mcmodReq) mcmodLoading = false;
    }
  }

  function openMcmodPage() {
    if (!mcmod?.url) return;
    const url = mcmod.url;
    openUrl(url).catch(() => hint('error', `无法打开浏览器，请手动访问 ${url}`));
  }

  function startInstall(pv: ProjectVersion, instance?: LocalVersion) {
    if (!detail) return;
    selectedPv = pv;
    const kind = detail.project_type || tab;
    if (kind === 'modpack') {
      installModpack(pv);
      return;
    }
    const target = kind === 'mod' ? instance?.name : targetName;
    if (!target) {
      hint('error', '请先在主页选择一个游戏版本，再安装该文件');
      return;
    }
    if (kind === 'datapack' && world) {
      void installDataPack(targetName,world,pv);
      return;
    }
    pendingIntent = {
      projectId: detail.project_id,
      source: detail.source || 'modrinth',
      projectType: kind,
      targetName: target,
      gameVersion: instance?.game_version ?? targetMc,
      loader: kind === 'datapack' ? 'datapack' : instance?.loader ?? targetLoader,
      pv,
      cancelled: false
    };
    resolveAndInstall();
  }

  async function installDataPack(version:string,world:string,pv:ProjectVersion) {
    if (installingKey) return;
    installingKey = pv.id;
    try {
      const r=await call<string>(CMD.downloadDataPack,{version,world,versionId:pv.id});
      if (r.code === 200) hint('success','已装入 ' + world + ' 的 datapacks 目录：' + r.data);
      else hint('error','无法安装数据包：' + r.msg);
    } finally {installingKey='';}
  }

  function cancelDependencies() {
    if (pendingIntent) pendingIntent.cancelled = true;
    depOpen = false;
    depLoading = false;
  }

  async function resolveAndInstall() {
    const intent = pendingIntent;
    if (!intent || intent.cancelled) return;
    depLoading = true;
    depOpen = true;
    depOptional = [];
    depIncompatible = [];
    try {
      const isCf = intent.source === 'curseforge';
      const r = isCf
        ? await call<DependencyChoice[]>(CMD.resolveCurseforgeDependencies, {
            projectId: intent.projectId,
            fileId: intent.pv.id,
            gameVersion: intent.gameVersion,
            loader: intent.loader
          })
        : await call<DependencyChoice[]>(CMD.resolveDependencies, {
            projectId: intent.projectId,
            versionId: intent.pv.id,
            gameVersion: intent.gameVersion,
            loader: intent.loader
          });
      if (intent.cancelled) return;
      if (r.code === 200 && r.data) {
        depOptional = r.data.filter((d) => d.dependency_type === 'optional');
        depIncompatible = r.data.filter((d) => d.dependency_type === 'incompatible');
      }
      // 没有可选/冲突依赖时直接安装
      if (depOptional.length === 0 && depIncompatible.length === 0) {
        depOpen = false;
        await doInstall(intent, false, false);
      }
    } catch {
      if (!intent.cancelled) {
        depOpen = false;
        await doInstall(intent, false, false);
      }
    } finally {
      depLoading = false;
    }
  }

  async function confirmDependencies(withOptional: boolean) {
    const intent = pendingIntent;
    depOpen = false;
    if (!intent || intent.cancelled) return;
    intent.withOptional = withOptional;
    await doInstall(intent, withOptional, false);
  }

  async function doInstall(intent: InstallIntent, withOptional: boolean, force: boolean) {
    if (intent.cancelled) return;
    const { projectId, source: detailSource, projectType, targetName: target, gameVersion, loader, pv } = intent;
    const key = `${projectId}:${pv.id}`;
    installingKey = key;
    const isCf = detailSource === 'curseforge';
    try {
      const r = isCf
        ? await call(CMD.installCurseforge, {
            projectId,
            fileId: pv.id,
            targetVersion: target,
            gameVersion,
            loader,
            projectType,
            withRequired: true,
            withOptional,
            force
          })
        : await call(CMD.installMod, {
            projectId,
            versionId: pv.id,
            targetVersion: target,
            gameVersion,
            loader,
            projectType,
            withRequired: true,
            withOptional,
            force
          });
      if (r.code === 200) {
        const data = r.data as { installed?: string[]; warnings?: string[] } | null;
        const n = data?.installed?.length ?? 0;
        if (n === 0) {
          hint('error', data?.warnings?.[0] || '没有文件被安装，请检查下载源或版本兼容性');
          return;
        }
        if (projectType === 'datapack') {
          hint('success', '数据包已下载到 saves，请移入对应存档的 datapacks 文件夹');
        } else {
          hint('success', `已安装 ${n} 个文件到 ${target}`);
        }
        if (data?.warnings?.length) hint('info', data.warnings[0]);
        pendingIntent = null;
        overwriteIntent = null;
        closeDetailFor(projectId, detailSource);
        await refreshVersions();
      } else if (r.code === 400 && r.msg.includes('同名文件')) {
        // 同名文件 hash 不一致：二次确认覆盖，并保留之前的可选依赖选择
        intent.withOptional = withOptional;
        overwriteIntent = intent;
      } else {
        hint('error', `安装失败：${r.msg}`);
      }
    } finally {
      installingKey = '';
    }
  }

  async function confirmOverwrite() {
    const intent = overwriteIntent;
    overwriteIntent = null;
    if (!intent) return;
    await doInstall(intent, intent.withOptional ?? false, true);
  }

  async function savePack() {
    if (!detail || !selectedPv || savingPack || installingKey) return;
    const { project_id: projectId, source = 'modrinth' } = detail;
    const versionId = selectedPv.id;
    savingPack = true;
    try {
      const directory = await open({ directory: true, multiple: false, title: '选择整合包保存目录' });
      if (typeof directory !== 'string') return;
      hint('info', '正在下载整合包原文件…');
      const result = await call<string>(CMD.downloadModpack, { projectId, versionId, source, directory });
      if (result.code === 200 && result.data) hint('success', '已保存整合包：' + result.data);
      else hint('error', '下载整合包失败：' + result.msg);
    } catch (e) {
      hint('error', '无法保存整合包：' + String(e));
    } finally { savingPack = false; }
  }

  async function saveMod() {
    if (!detail || !selectedPv || savingMod || installingKey) return;
    const { project_id: projectId, source = 'modrinth' } = detail;
    const { id: fileId, filename } = selectedPv;
    const target = compatibleModTargets[0]?.name;
    savingMod = true;
    try {
      let directory = await call<string>(CMD.getModSaveDirectory, { target: target ?? null });
      if (target && directory.code !== 200) directory = await call<string>(CMD.getModSaveDirectory, { target: null });
      const name = filename.replace(/[<>:"/\\|?*\x00-\x1f]/g, '_');
      const defaultPath = directory.code === 200 && directory.data ? await join(directory.data, name) : name;
      const path = await save({ title: '保存 Mod 文件', defaultPath, filters: [{ name: 'Mod (.jar)', extensions: ['jar'] }] });
      if (!path) return;
      const result = await call<string>(CMD.saveModFile, { source, projectId, fileId, path });
      if (result.code === 200) hint('success', '已保存 Mod：' + result.data);
      else if (result.code !== 499) hint('error', '下载 Mod 失败：' + result.msg);
    } catch (e) {
      hint('error', '无法保存 Mod：' + String(e));
    } finally {
      savingMod = false;
    }
  }

  function openModTargets() {
    modTarget = compatibleModTargets.length === 1 ? compatibleModTargets[0].name : '';
    choosingModTarget = true;
  }

  function installIntoChosenInstance() {
    if (!selectedPv || !modInstallTarget) return;
    choosingModTarget = false;
    startInstall(selectedPv, modInstallTarget);
  }

  async function installModpack(pv: ProjectVersion) {
    if (!detail) return;
    const projectId = detail.project_id;
    const detailSource = detail.source || 'modrinth';
    const key = `${projectId}:${pv.id}`;
    installingKey = key;
    const isCf = detailSource === 'curseforge';
    importingPack.set(true);
    const packName = modpackVersionName.trim() || detail.title?.trim() || '';
    const selectedBefore = $currentVersion || $settings?.selected_version || '';
    hint('info', '正在下载整合包，并自动安装对应的 Minecraft 版本与加载器…');
    try {
      const choices = await choosePack({ source: detailSource, projectId, versionId: pv.id }, packName, deferAssets);
      if (!choices) return;
      const r = isCf
        ? await call<string>(CMD.installCurseforgeModpack, {
            projectId,
            fileId: pv.id,
            ...choices
          })
        : await call<string>(CMD.installModpack, {
            projectId,
            versionId: pv.id,
            ...choices
          });
      if (r.code === 200 && r.data) {
        hint('success', `整合包已安装为独立版本：${r.data}`);
        const current = $currentVersion || $settings?.selected_version || '';
        if (!current || current === selectedBefore) {
          currentVersion.set(r.data);
          await saveSelectedVersion(r.data);
        }
        closeDetailFor(projectId, detailSource);
        await refreshVersions();
      } else {
        hint('error', `整合包安装失败：${r.msg}`);
      }
    } finally {
      installingKey = '';
      importingPack.set(false);
    }
  }

  function formatFileSize(pv: ProjectVersion): string {
    return pv.file_size ? fmtSize(pv.file_size) : '';
  }
</script>

{#snippet sourcePicker()}
  <label class="source-picker">
    下载源
    <select
      class="select"
      value={source}
      disabled={sourceSaving || installing}
      onchange={(e) => changeSource(e.currentTarget.value as DownloadSource)}
    >
      <option value="auto">自动选源</option>
      <option value="official">仅官方源</option>
      <option value="mirror">镜像优先（BMCLAPI）</option>
    </select>
  </label>
{/snippet}

{#snippet gameRow(v: RemoteVersion, icon: string, label = '')}
  {@const key = (label ? 'latest:' : 'group:') + v.id}
  <button type="button" class="game-row" data-list-key={key} onclick={() => selectVersion(v, key)} disabled={installing}>
    <img src={'/pcl/Blocks/' + icon + '.png'} alt="" width="32" height="32" />
    <span class="game-copy">
      <span class="game-title">{v.id}</span>
      <span class="row-sub">{label}{fmtTime(v.release_time).replaceAll('-', '/')}</span>
    </span>
    {#if installedGames.has(v.id)}<span class="installed">已安装</span>{/if}
  </button>
{/snippet}

<div class="pcl-split">
  <nav class="pcl-sidebar" use:slideSelection={'y'} use:arrowFocus={'vertical'} aria-label="下载分类">
    {#each visibleTabs as item, index (item.k)}
      {#if index === 0}<div class="pcl-section">游戏安装</div>{:else if index === 1}<div class="pcl-section">社区资源</div>{/if}
      <div class="tab-row">
        <button
          class="pcl-nav-item"
          class:active={tab === item.k}
          aria-current={tab === item.k ? 'page' : undefined}
          onclick={() => switchTab(item.k)}
        >
          <NavIcon name={item.k} size={16} />{item.t}
        </button>
        <button
          class="btn-icon refresh"
          title={'刷新' + item.t}
          aria-label={'刷新' + item.t}
          onclick={() => refreshTab(item.k)}
          disabled={item.k === 'vanilla' ? remoteLoading || sourceSaving || installing : tab === item.k && searchStatus === 'loading'}
        ><NavIcon name="refresh" size={14} /></button>
      </div>
    {/each}
  </nav>

  <div class="download-main">
    <section class="pcl-pane download-pane" bind:this={pane} use:navigatePane={panePosition}
      class:configuring={tab === 'vanilla' && !!selectedRemote}>
      {#if tab === 'vanilla'}
        {#if selectedRemote}
          <div class="card install-head">
            <button class="btn-icon" data-detail-back title="返回版本列表" aria-label="返回版本列表" onclick={backToList}>
              <NavIcon name="back" size={16} />
            </button>
            <VersionIcon
              loader={loaderKind}
              icon={loaderKind === 'vanilla' ? '/pcl/Blocks/' + selectedIcon + '.png' : ''}
              size={32}
            />
            <span class="install-title truncate">
              {loaderMc}{loaderKind !== 'vanilla' ? ' - ' + (LOADERS.find((l) => l.k === loaderKind)?.t || '') + ' ' + loaderVersion : ''}
            </span>
            {@render sourcePicker()}
          </div>

          <div class="install-options">
            {#each LOADERS as l (l.k)}
              {@const picked = loaderKind === l.k}
              {@const expanded = picked && loaderExpanded && l.k !== 'vanilla'}
              <div class="card loader-card fold-panel" class:collapsed={!expanded} use:foldLayout={!expanded}>
                <div class="loader-top">
                  <button
                    class="loader-head"
                    class:picked
                    onclick={() => l.k === 'vanilla' ? changeLoaderKind(l.k) : toggleLoader(l.k)}
                    title={l.k === 'vanilla' ? '仅安装原版游戏' : l.d}
                    aria-expanded={l.k === 'vanilla' ? undefined : expanded}
                    disabled={installing}
                  >
                    <span class="loader-label">{l.k === 'vanilla' ? 'Minecraft' : l.t}</span>
                    <VersionIcon
                      loader={l.k}
                      icon={l.k === 'vanilla' ? '/pcl/Blocks/' + selectedIcon + '.png' : ''}
                      size={18}
                    />
                    <span class="loader-value truncate">
                      {#if l.k === 'vanilla'}{loaderMc}
                      {:else if !picked}未选择
                      {:else if loaderLoading}正在获取版本列表…
                      {:else}{loaderVersion || '无可用版本'}{/if}
                    </span>
                    {#if l.k !== 'vanilla'}
                      <span class="fold-icon" class:expanded><NavIcon name="chevron" size={12} /></span>
                    {/if}
                  </button>
                  {#if picked && l.k !== 'vanilla'}
                    <button
                      class="btn-icon clear-loader"
                      title={'取消选择 ' + l.t}
                      aria-label={'取消选择 ' + l.t}
                      disabled={installing}
                      onclick={() => changeLoaderKind('vanilla')}
                    ><NavIcon name="close" size={12} /></button>
                  {/if}
                </div>
                {#if expanded}
                  <div class="loader-content fold-body" transition:surface={'fold'}>
                    {#if l.k === 'optifine'}
                      <div class="loader-note">
                        先安装并启动一次原版 {loaderMc}，再选择下方文件。请在官方安装器中选择 XML 的游戏目录。
                        <button class="btn btn-text" onclick={copyGameDirectory}>复制游戏目录</button>
                        <button class="btn btn-text" onclick={() => openOptiFine('')}>查看官网</button>
                      </div>
                    {/if}
                    {#if loaderLoading}
                      <LoadingSpinner inline text="正在读取加载器版本…" />
                    {:else if sortedLoaderVersions.length === 0}
                      <div class="loader-note">
                        没有找到适用于 {loaderMc} 的 {l.t} 版本。
                        <button class="btn btn-text" onclick={loadLoaderVersions}>重试</button>
                      </div>
                    {:else}
                      <div class="loader-list">
                        {#each sortedLoaderVersions as lv (lv.version)}
                          <button
                            class="loader-row"
                            class:selected={loaderVersion === lv.version}
                            aria-pressed={loaderVersion === lv.version}
                            disabled={installing}
                            onclick={() => { loaderVersion = lv.version; loaderExpanded = false; }}
                          >
                            <VersionIcon loader={l.k} size={20} />
                            {lv.version}
                            {#if lv.stable}<span class="installed">稳定版</span>{/if}
                            {#if lv.release_time}<span class="row-sub">{fmtTime(lv.release_time)}</span>{/if}
                          </button>
                        {/each}
                      </div>
                    {/if}
                  </div>
                {/if}
              </div>
              {#if l.k === 'fabric' && picked}
                <label class="card api-check">
                  <span class="loader-label">Fabric API</span>
                  <input type="checkbox" role="switch" use:slideSwitch bind:checked={withFabricApi} disabled={installing} />
                  同时安装 Fabric API（大多数 Fabric Mod 需要）
                </label>
                <OptiFabric mc={loaderMc} busy={installing} bind:choice={bridge} />
              {/if}
            {/each}
          </div>
        {:else if remoteLoading && !remote.length}
          <div class="card loading"><LoadingSpinner inline size={28} text="正在获取版本列表…" /></div>
        {:else if !remote.length}
          <div class="card empty-state">
            <NavIcon name="info" size={24} />
            <div class="empty-title">没有读取到版本清单</div>
            <div class="empty-sub">请检查网络，或切换下载源后重试</div>
            {@render sourcePicker()}
            <button class="btn btn-secondary" onclick={loadRemote}>重新加载</button>
          </div>
        {:else}
          <MyCard title={latest.length ? '最新版本' : '版本列表'} padded={false}>
            {#snippet actions()}{@render sourcePicker()}{/snippet}
            <div class="game-list">
              {#each latest as group (group.label)}
                {@render gameRow(group.versions[0], group.icon, '最新' + group.label + '，发布于 ')}
              {/each}
            </div>
          </MyCard>
          {#each versionGroups as group, i (group.label)}
            {#if group.versions.length}
              <MyCard title={group.label} collapsible bind:collapsed={folded[i]} padded={false}>
                <div class="game-list">
                  {#each group.versions as v (v.id)}
                    {@render gameRow(v, group.icon)}
                  {/each}
                </div>
              </MyCard>
            {/if}
          {/each}
        {/if}
      {:else if detail}
        {@render projectDetails()}
      {:else}
        <MyCard title={'搜索' + (tab === 'mod' ? ' Mod' : TYPE_LABEL[tab])} padded={false}>
          {#snippet actions()}
            {#if tab === 'modpack'}
              <button class="btn btn-secondary btn-sm" disabled={$importingPack || !!installingKey} onclick={() => importPack()}>
                <NavIcon name="folder" size={15} />{$importingPack ? '正在导入…' : '导入整合包'}
              </button>
            {/if}
          {/snippet}
          <form class="search-grid" onsubmit={(e) => { e.preventDefault(); void searchNow(); }}>
            <label for="resource-name">名称</label>
            <input
              type="search" id="resource-name"
              class="input"
              bind:value={query}
              oninput={onInput} oncompositionend={onInput}
              placeholder={'输入' + TYPE_LABEL[tab] + '名称'}
            />
            <label for="resource-source">来源</label>
            <select id="resource-source" class="select" value={contentSource} disabled={tab === 'datapack'}
              onchange={(e) => changeContentSource(e.currentTarget.value as ContentSource)}>
              {#each CONTENT_SOURCES as s (s.k)}<option value={s.k}>{s.t}</option>{/each}
            </select>

            <label for="resource-game">版本</label>
            <div class="search-filters">
              <select id="resource-game" class="select" value={browseGame}
                onchange={(e) => { browseGame = e.currentTarget.value; void changeBrowseFilter(); }}>
                <option value="">全部游戏版本</option>
                {#if browseGame && !listedVersions.some((v) => v.id === browseGame)}
                  <option value={browseGame}>{browseGame}</option>
                {/if}
                {#each listedVersions as v (v.id)}<option value={v.id}>{v.id}</option>{/each}
              </select>
              {#if tab === 'mod' || tab === 'modpack'}
                <select class="select" aria-label="模组加载器" value={browseLoader}
                  onchange={(e) => { browseLoader = e.currentTarget.value; void changeBrowseFilter(); }}>
                  {#each LOADER_FILTERS as l (l.k)}<option value={l.k}>{l.t}</option>{/each}
                </select>
              {/if}
            </div>
            {#if tab !== 'mod'}
              <span>{tab === 'modpack' ? '安装' : '目标'}</span>
              <span class="target truncate" title={tab === 'modpack' ? '安装为独立版本' : targetName}>
                {tab === 'modpack' ? '安装为独立版本' : targetName || '未选择游戏版本'}
              </span>
            {/if}

            <div class="search-actions">
              <button class="btn btn-primary" type="submit" disabled={searchStatus === 'loading'}>搜索</button>
              <button class="btn btn-secondary" type="button" onclick={resetSearch}>重置条件</button>
              {#if tab !== 'datapack'}
                <select class="select category" aria-label="资源类型" value={category} onchange={(event)=>{category=event.currentTarget.value;void changeBrowseFilter();}}>
                  <option value="">{categoryError ? '分类暂不可用' : '全部类型'}</option>
                  {#each categories as item (item.id)}<option value={item.id}>{names[item.slug] ?? categoryName(item.name)}</option>{/each}
                </select>
              {/if}
              <select class="select category" aria-label="排序" value={order} onchange={(event)=>{order=event.currentTarget.value;void changeBrowseFilter();}}>
                <option value="">默认排序</option><option value="downloads">下载量最多</option>
                <option value="updated">最近更新</option><option value="newest">最新发布</option>
                {#if contentSource === 'modrinth'}<option value="follows">关注最多</option>{/if}
              </select>
            </div>
          </form>
        </MyCard>
        {#if searchStatus === 'loading'}
          <div class="card loading"><LoadingSpinner inline size={28} text={'正在获取' + TYPE_LABEL[tab] + '列表…'} /></div>
        {:else if searchStatus === 'error'}
          <div class="card empty-state">
            <NavIcon name="info" size={24} />
            <div class="empty-title">加载失败</div>
            <div class="empty-sub err" role="alert">{searchError}</div>
            <button class="btn btn-secondary" onclick={() => runSearch(normalize(query), resultPage)}>重试</button>
          </div>
        {:else if !hits.length}
          <div class="card empty-state">
            <NavIcon name="search" size={24} />
            <div class="empty-title">{searchStatus === 'idle' ? '输入关键词开始搜索' : '没有找到匹配的资源'}</div>
            <div class="empty-sub">试试更短的关键词，或更改搜索条件</div>
          </div>
        {:else}
          <div class="card results">
            {#each hits as h (h.project_id)}
              <button class="resource" data-list-key={h.project_id} onclick={() => openDetail(h)} title={h.description}>
                <img
                  src={h.icon_url || '/pcl/Icons/NoIcon.png'}
                  alt="" width="50" height="50" loading="lazy"
                  onerror={fallbackIcon}
                />
                <span class="resource-copy">
                  <span class="resource-title truncate">
                    {h.title}{#if h.author}<span class="author">{h.author}</span>{/if}
                  </span>
                  <span class="resource-info">
                    {#each (h.categories || []).slice(0, 2) as category}
                      <span class="tag">{categoryName(category)}</span>
                    {/each}
                    <span class="truncate">{h.description}</span>
                  </span>
                  <span class="resource-stats">
                    <span class="truncate">
                      {h.versions?.length ? mcRange(h.versions) : TYPE_LABEL[tab]}
                    </span>
                    <span><NavIcon name="download" size={11} />{fmtCount(h.downloads)}</span>
                    <span>{h.source === 'curseforge' ? 'CurseForge' : 'Modrinth'}</span>
                  </span>
                </span>
              </button>
            {/each}
          </div>

          {#if pageCount > 1}
            <nav class="card pagination" aria-label="资源分页">
              <button class="btn-icon" aria-label="第一页" disabled={resultPage === 1} onclick={() => runSearch(searched, 1)}>
                <NavIcon name="back" size={13} />
              </button>
              <button class="btn-icon previous" aria-label="上一页" disabled={resultPage === 1} onclick={() => runSearch(searched, resultPage - 1)}>
                <NavIcon name="chevron" size={12} />
              </button>
              <span>{resultPage} / {pageCount}</span>
              <button class="btn-icon next" aria-label="下一页" disabled={resultPage >= pageCount} onclick={() => runSearch(searched, resultPage + 1)}>
                <NavIcon name="chevron" size={12} />
              </button>
            </nav>
          {/if}
        {/if}
      {/if}
    </section>

    {#if tab === 'vanilla' && selectedRemote && loaderKind === 'optifine'}
      <button class="btn btn-primary start" disabled={installing || loaderLoading} onclick={() => openOptiFine(loaderVersion)}>
        <NavIcon name="download" size={15} />{loaderVersion ? '前往官网下载所选文件' : '前往 OptiFine 官网'}
      </button>
    {:else if tab === 'vanilla' && selectedRemote}
      <button
        class="btn btn-primary start"
        onclick={installLoader}
        disabled={installing || !loaderMc || loaderLoading || (loaderKind !== 'vanilla' && !loaderVersion) || (loaderKind === 'fabric' && !!bridge && !bridge.fileId)}
      >
        {#if installing}<span class="spin"></span>{:else}<NavIcon name="download" size={15} />{/if}
        {installing ? '正在下载…' : '开始下载'}
      </button>
    {/if}
  </div>
</div>

<!-- 项目详情 -->
{#snippet projectDetails()}
  {#if detail}
    <div class="card project-hero">
      <div class="project-identity">
        <button class="btn-icon" data-detail-back aria-label="返回资源列表" title="返回资源列表" onclick={closeDetail}>
          <NavIcon name="back" size={16} />
        </button>
        <img src={detail.icon_url || '/pcl/Icons/NoIcon.png'} alt="" class="project-icon" onerror={fallbackIcon} />
        <div class="project-copy">
          <div class="project-title-row">
            <h3 class="project-title">{detail.title}</h3>
            <span class="source-pill {detail.source || 'modrinth'}">
              {detail.source === 'curseforge' ? 'CurseForge' : 'Modrinth'}
            </span>
          </div>
          <div class="project-desc">{detail.description || '暂无简介'}</div>
          {#if detail.categories?.length}
            <div class="project-tags">
              {#each detail.categories.slice(0, 6) as c (c)}<span>{categoryName(c)}</span>{/each}
            </div>
          {/if}
          <div class="project-stats">
            <span class="stat">
              <NavIcon name="modpack" size={13} />
              {detailLoaderSummary}
            </span>
            <span class="stat">
              <NavIcon name="mcVersion" size={13} />
              {detailMcSummary}
            </span>
            <span class="stat">
              <NavIcon name="download" size={13} />
              {fmtDownloadCount(detail.downloads)} 次下载
            </span>
            <span class="stat">
              <NavIcon name="heart" size={13} />
              {fmtCount(detail.follows)} 关注
            </span>
            <span class="stat">
              <NavIcon name="time" size={13} />
              {detailLatest ? `更新于 ${relativeTime(detailLatest)}` : '更新日期未知'}
            </span>
          </div>
        </div>
      </div>
      <div class="project-actions">
        <button class="btn btn-secondary" onclick={openProjectPage}>
          <NavIcon name="external" size={13} />
          转到 {detail.source === 'curseforge' ? 'CurseForge' : 'Modrinth'}
        </button>
        <button class="btn btn-secondary" onclick={copyProjectName}>
          <NavIcon name="copy" size={13} />
          复制名称
        </button>
      </div>
    </div>

    {#if detailKind === 'mod'}
      <div class="card mcmod-box">
        <div class="mcmod-head">
          <span class="mcmod-logo">MC百科</span>
          <span class="mcmod-caption">中文介绍</span>
          {#if mcmod?.found}
            <button type="button" class="mcmod-link" onclick={openMcmodPage}>查看词条 ↗</button>
          {/if}
        </div>
        {#if mcmodLoading}
          <div class="mcmod-body dim">正在从 MC百科 查询中文介绍…</div>
        {:else if mcmodError}
          <div class="mcmod-body dim">{mcmodError}</div>
        {:else if mcmod?.found}
          <div class="mcmod-title">{mcmod.title}</div>
          {#if mcmod.summary}
            <div class="mcmod-body">{mcmod.summary}</div>
          {:else}
            <div class="mcmod-body dim">该词条暂无文字简介，可点击右上角前往 MC百科查看。</div>
          {/if}
        {:else}
          <div class="mcmod-body dim">MC百科暂未收录该模组的中文词条。</div>
        {/if}
      </div>
    {/if}

    {#if detailKind === 'modpack'}
      <div class="modpack-note">
        <div class="modpack-note-head">
          <NavIcon name="modpack" size={15} />
          安装时自动补齐游戏和加载器。只想保留原文件，可选“仅下载”。
        </div>
        <div class="modpack-name-row">
          <label for="modpack-version-name">安装后的游戏版本名</label>
          <input
            id="modpack-version-name"
            aria-describedby="modpack-name-hint"
            class="input"
            bind:value={modpackVersionName}
            disabled={!!installingKey}
            maxlength="80"
            placeholder={detail.title || '整合包名称'}
          />
          <span class="modpack-name-hint" id="modpack-name-hint">留空则使用整合包名。重名时自动加序号。</span>
          <label class="defer-assets"><input type="checkbox" bind:checked={deferAssets} disabled={!!installingKey} />首次启动时再补齐游戏资源</label>
        </div>
      </div>
    {:else if detailKind === 'mod'}
      {#if selectedPv}
        <div class="target-note" class:bad={!compatibleModTargets.length}>
          <NavIcon name="version" size={15} />
          {#if compatibleModTargets.length}
            <span>找到 {compatibleModTargets.length} 个兼容的本机实例</span>
          {:else}
            <span>未找到兼容的本机实例，可以直接下载文件。</span>
          {/if}
        </div>
      {/if}
    {:else if detailKind === 'datapack' && targetName}
      <div class="target-note">
        <label for="pack-world">{targetName} · 目标存档</label>
        <select class="select" id="pack-world" bind:value={world}>
          <option value="">仅下载到 saves 文件夹</option>
          {#each worlds as item}<option value={item}>{item}</option>{/each}
        </select>
        {#if !worlds.length}<span>此版本尚无可用存档。</span>{/if}
      </div>
    {:else}
      <div class="target-note" class:bad={!targetName}>
        <NavIcon name="version" size={15} />
        {#if targetName}
          将安装到 <b>{targetName}</b>
          <span class="target-meta">MC {targetMc || '未知'} · {targetLoader ? loaderLabel(targetLoader) : '原版/任意'}</span>
        {:else}
          请先选择一个游戏版本，再安装{detailKind === 'resourcepack' ? '资源包' : detailKind === 'shader' ? '光影' : '文件'}。
        {/if}
      </div>
    {/if}

    <div class="floating-surface version-toolbar">
      {#if detailKind === 'mod'}
        <div class="file-filters">
          <select class="select" aria-label="筛选 Minecraft 版本" value={versionFilter}
            onchange={e => selectGameVersion(e.currentTarget.value)}>
            <option value="all">全部 Minecraft 版本</option>
            {#each detailGameVersions as gv (gv)}<option value={gv}>{gv}</option>{/each}
          </select>
          <input type="search" class="input" aria-label="搜索版本或文件名" placeholder="搜索版本或文件名"
            value={fileQuery} oninput={e => { fileQuery = e.currentTarget.value; selectGameVersion(versionFilter); }} />
        </div>
      {:else}
        <div class="version-chips" use:slideSelection use:arrowFocus={'horizontal'}>
          <button
          type="button"
          class="version-chip"
          class:active={versionFilter === 'all'}
          aria-pressed={versionFilter === 'all'}
          onclick={() => selectGameVersion('all')}
        >全部</button>
        {#each detailGameVersions as gv (gv)}
          <button
            type="button"
            class="version-chip"
            class:active={versionFilter === gv}
            aria-pressed={versionFilter === gv}
            onclick={() => selectGameVersion(gv)}
          >{gv}</button>
        {/each}
        </div>
      {/if}
      <span class="version-total">{detailFileCount} 个文件</span>
    </div>
    {#if curseforgeLoading && !detailLoading}
      <p class="file-list-status" role="status">正在读取其余文件…</p>
    {:else if curseforgeError}
      <div class="file-list-status" role="status">部分文件未加载。{curseforgeError}
        <SmallAction label="重试" onclick={retryDetail} />
      </div>
    {/if}

    {#if detailLoading}
      <LoadingSpinner text="读取可用版本…" />
    {:else if detailError}
      <div class="detail-error" role="alert">
        <div class="empty-title">读取版本列表失败</div>
        <div class="empty-sub">{detailError}</div>
        <button class="btn btn-secondary" onclick={retryDetail}>重试</button>
      </div>
    {:else if detailGroups.length === 0}
      <div class="empty-state compact">
        <div class="empty-title">没有可用的下载文件</div>
        <div class="empty-sub">
          {fileQuery.trim() ? '没有匹配的版本或文件名' : versionFilter !== 'all'
            ? '当前游戏版本没有匹配文件，试试切换到“全部”'
            : '该资源暂时没有可下载文件，请稍后重试'}
        </div>
      </div>
    {:else}
      <div class="project-groups">
        {#each shownGroups as group (group.key)}
          <section class="card project-group fold-panel" class:collapsed={collapsedGroups[group.key]} use:foldLayout={collapsedGroups[group.key]}>
            <button
              type="button"
              class="project-group-head"
              onclick={() => toggleGroup(group.key)}
              aria-expanded={!collapsedGroups[group.key]}
            >
              <span class="group-title">{group.key === '其他' ? '其他版本' : group.key}</span>
              <span class="group-count">{group.items.length} 个文件</span>
              <span class="group-spacer"></span>
              <span class="fold-icon" class:expanded={!collapsedGroups[group.key]}>
                <NavIcon name="chevron" size={12} />
              </span>
            </button>
            {#if !collapsedGroups[group.key]}
              <div class="group-items fold-body" transition:surface={'fold'}>
                {#each group.items as pv (pv.id)}
                  <button
                    type="button"
                    class="project-version"
                    class:selected={selectedPv?.id === pv.id}
                    aria-pressed={selectedPv?.id === pv.id}
                    onclick={() => (selectedPv = pv)}
                  >
                    <img class="channel" src={channelIcon(pv)} width="28" height="28" alt={channelLabel(pv)} />
                    <span class="version-content">
                      <span class="version-title">{pv.name || pv.version_number}</span>
                      <span class="version-meta">
                        {#if pv.loaders.length}<span>{pv.loaders.map(projectLoaderLabel).join(' / ')}</span>{/if}
                        <span>{pv.filename}</span>
                        <span>下载 {fmtDownloadCount(pv.downloads ?? 0)} 次</span>
                        {#if pv.date_published}<span>更新于 {relativeTime(pv.date_published)}</span>{/if}
                        {#if formatFileSize(pv)}<span>{formatFileSize(pv)}</span>{/if}
                        <span class="channel-text">{channelLabel(pv)}</span>
                      </span>
                      {#if pv.game_versions.length > 1}
                        <span class="version-compat">支持 {pv.game_versions.slice(0, 6).join(' / ')}{pv.game_versions.length > 6 ? ' …' : ''}</span>
                      {/if}
                    </span>
                    {#if pv.dependencies.some((d) => d.dependency_type === 'incompatible')}
                      <span class="chip bad">存在冲突</span>
                    {/if}
                    <span class="version-select">
                      {#if selectedPv?.id === pv.id}
                        <NavIcon name="check" size={18} />
                      {:else}
                        <NavIcon name="radio" size={18} />
                      {/if}
                    </span>
                  </button>
                {/each}
              </div>
            {/if}
          </section>
        {/each}
      </div>
      {#if detailKind === 'mod' && detailPages > 1}
        <nav class="file-pagination" aria-label="Mod 文件分页">
          <SmallAction label="上一页" disabled={filePage <= 1} onclick={() => changeFilePage(filePage - 1)} />
          <span aria-live="polite">第 {filePage} / {detailPages} 页</span>
          <SmallAction label="下一页" disabled={filePage >= detailPages} onclick={() => changeFilePage(filePage + 1)} />
        </nav>
      {/if}
    {/if}
  {:else}
    <LoadingSpinner />
  {/if}
  <div class="floating-surface detail-footer">
    <span class="footer-selected" aria-live="polite">
      {#if selectedPv}
        {#if detailKind === 'modpack' && channelOf(selectedPv) !== 'release'}
          <span class="footer-warn">{detailGroups.some(g => g.items.some(p => channelOf(p) === 'release')) ? '' : '暂无正式版 · '}{channelLabel(selectedPv)}</span>
        {:else}
          已选择
        {/if}
        <b>{selectedPv.name || selectedPv.version_number}</b>
      {:else}
        请选择一个版本
      {/if}
      {#if installNeedsTarget}<span class="footer-warn">· 请先选择游戏版本</span>{/if}
    </span>
    <SmallAction label="返回" onclick={closeDetail} />
    {#if detailKind === 'modpack'}
      <button class="btn btn-secondary" onclick={savePack}
        disabled={!selectedPv || !!installingKey || savingPack} title="保存原始整合包，不安装游戏">
        <NavIcon name="download" size={15} />{savingPack ? '下载中…' : '仅下载'}
      </button>
    {/if}
    {#if detailKind === 'mod'}
      <SmallAction label={installingKey ? '安装中…' : '安装到实例'} onclick={openModTargets}
        disabled={!compatibleModTargets.length || !!installingKey || savingMod} />
      <button class="btn btn-primary" onclick={saveMod}
        disabled={!selectedPv || !/\.jar$/i.test(selectedPv.filename) || !!installingKey || savingMod}>
        {savingMod ? '下载中…' : '下载文件'}
      </button>
    {:else}
      <button
      class="btn btn-primary"
      onclick={() => selectedPv && startInstall(selectedPv)}
      disabled={!selectedPv || installingKey !== '' || savingPack || installNeedsTarget || (detailKind === 'modpack' && $importingPack)}
    >
      {#if installingKey}<span class="spin"></span>{/if}
      {installingKey
        ? '安装中…'
        : detailKind === 'modpack'
          ? '安装整合包'
          : detailKind === 'datapack' ? (world ? '装入存档' : '下载数据包') : '安装选中版本'}
      </button>
    {/if}
  </div>
{/snippet}

<Modal open={choosingModTarget} title="安装 Mod 到实例" width={460} onClose={() => choosingModTarget = false}>
  <label class="mod-install-target">选择兼容实例
    <select class="select" bind:value={modTarget}>
      <option value="">请选择</option>
      {#each compatibleModTargets as v (v.name)}
        <option value={v.name}>{v.name} · MC {v.game_version} · {loaderLabel(v.loader)}</option>
      {/each}
    </select>
  </label>
  {#snippet footer()}
    <SmallAction label="取消" onclick={() => choosingModTarget = false} />
    <button class="btn btn-primary" disabled={!modInstallTarget || !!installingKey} onclick={installIntoChosenInstance}>安装</button>
  {/snippet}
</Modal>

<!-- 依赖确认 -->
<Modal open={depOpen} title="依赖检查" width={560} onClose={cancelDependencies}>
  {#if depLoading}
    <LoadingSpinner text="正在解析依赖…" />
  {:else}
    {#if depIncompatible.length > 0}
      <div class="warn-box" role="alert">
        <b>存在已知冲突：</b>
        {depIncompatible.map((d) => d.title).join('、')}
        <div class="warn-sub">继续安装可能无法进入游戏，请谨慎确认。</div>
      </div>
    {/if}
    {#if depOptional.length > 0}
      <div class="dep-title">发现可选依赖</div>
      <div class="dep-list">
        {#each depOptional as d (d.project_id)}
          <div class="dep-row">
            <span class="chip">可选</span>
            <span class="truncate">{d.title}</span>
          </div>
        {/each}
      </div>
      <p class="tip">是否一并下载这些可选依赖？</p>
    {:else}
      <p class="tip">没有可选依赖，正在安装必装依赖。</p>
    {/if}
  {/if}
  {#snippet footer()}
    <button class="btn btn-secondary" onclick={() => confirmDependencies(false)} disabled={depLoading}>仅安装必装</button>
    {#if depOptional.length > 0}
      <button class="btn btn-primary" onclick={() => confirmDependencies(true)} disabled={depLoading}>同时安装可选</button>
    {/if}
  {/snippet}
</Modal>

<!-- 同名文件覆盖确认 -->
<Confirm open={overwriteIntent !== null} title="文件已存在？"
  description="同名文件的 SHA1 与下载源不一致。覆盖后将无法恢复原文件。"
  confirmLabel="覆盖安装"
  onCancel={() => (overwriteIntent = null)} onConfirm={confirmOverwrite} />

<style>
  .tab-row { position: relative; }
  .tab-row .pcl-nav-item {
    width: 100%;
    min-height: 36px;
    /* Leave room for refresh at the maximum custom font size. */
    font-size: min(var(--fs-body), 18px);
    gap: var(--space-sm);
    padding-inline: clamp(9px, 82px - 4 * var(--fs-body), 20px) 34px;
  }
  .refresh {
    position: absolute;
    right: 5px;
    top: 50%;
    translate: 0 -50%;
    width: 24px;
    height: 24px;
    border-radius: 50%;
    opacity: 0;
    pointer-events: none;
  }
  .refresh::after { content: ''; position: absolute; inset: -5px; }
  .tab-row:hover .refresh, .refresh:focus-visible { opacity: 1; pointer-events: auto; }
  @media (hover: none) {
    .tab-row .refresh { opacity: 1; pointer-events: auto; }
  }
  .tab-row .refresh:disabled { pointer-events: none; }
  .download-pane { container-type: inline-size; font-variant-numeric: tabular-nums; }
  .game-row, .loader-row, .loader-head, .resource, .project-version, .project-group-head { --press-scale: .993; }
  .download-main { display: flex; position: relative; flex: 1; min-width: 0; min-height: 0; }
  .download-pane > :global(*) { flex-shrink: 0; }
  .download-pane.configuring { padding-bottom: 82px; }
  .loading { margin: 50px auto; padding: 20px; }
  .loading:only-child { margin: auto; }
  .source-picker { display: flex; align-items: center; gap: 7px; font-size: var(--fs-caption); color: var(--text-dim); }
  .source-picker .select { min-height: max(28px, 1.8em); height: auto; font-size: inherit; padding: 0 6px; }
  .game-list { padding: 0 var(--panel-pad) var(--space-sm); }
  .game-row, .loader-row, .resource {
    display: flex;
    width: 100%;
    align-items: center;
    gap: 8px;
    border-radius: 5px;
    text-align: left;
    padding: 0 7px;
  }
  .game-row { min-height: var(--row-height); padding-block: 3px; }
  .game-row:hover, .loader-row:hover, .loader-row.selected, .resource:hover {
    color: var(--primary-dim);
    background: var(--card-hover);
  }
  .game-copy, .resource-copy { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .game-title, .resource-title { font-size: var(--fs-body); font-weight: 500; line-height: var(--lh-heading); }
  .row-sub, .installed, .author, .resource-info, .resource-stats {
    font-size: var(--fs-caption);
    line-height: var(--lh-caption);
    color: var(--muted);
  }
  .installed { color: var(--ok); margin-left: auto; }
  .install-head { display: flex; align-items: center; padding: 15px 16px 15px 12px; gap: 10px; }
  .install-title { font-size: var(--fs-heading); flex: 1; min-width: 0; }
  .install-options { display: flex; flex-direction: column; gap: 12px; }
  .loader-top { position: relative; }
  .loader-head, .api-check {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 16px;
    min-height: 40px;
    text-align: left;
    font-size: var(--fs-label);
    border-radius: var(--radius);
  }
  .loader-head:hover, .loader-head.picked { color: var(--primary-dim); }
  .loader-head:disabled { background: transparent; }
  .loader-label { width: max(110px, 6.5em); font-size: var(--fs-body); font-weight: 600; }
  .loader-value { flex: 1; padding-right: 32px; }
  .loader-head:not(.picked) .loader-value { color: var(--text-dim); }
  .fold-icon { display: inline-flex; transition: transform var(--dur-reveal) var(--spring-ui); }
  .fold-icon.expanded { transform: rotate(180deg); }
  .clear-loader { position: absolute; top: 5px; right: 34px; width: 30px; height: 30px; border-radius: 50%; }
  .loader-content { padding: 0 18px 15px 20px; }
  .loader-note { font-size: var(--fs-label); line-height: var(--lh-body); color: var(--text-dim); }
  .loader-list { max-height: 224px; overflow-y: auto; }
  .loader-row { min-height: max(32px, calc(var(--row-height) - 14px), 1.85em); font-size: var(--fs-label); overflow-wrap: anywhere; }
  .loader-row.selected { box-shadow: inset 3px 0 0 var(--primary); }
  .api-check { cursor: pointer; flex-wrap: wrap; padding-block: var(--space-xs); }
  .api-check input { margin: 0; }
  .start {
    position: absolute;
    bottom: 21px;
    left: 50%;
    translate: -50% 0;
    height: 40px;
    min-width: 128px;
    border-radius: 20px;
    display: flex;
    gap: 10px;
    font-size: var(--fs-heading);
  }

  .search-grid {
    display: grid;
    grid-template-columns: max-content minmax(0, 2fr) max-content minmax(9em, 1fr);
    gap: 12px 14px;
    align-items: center;
    padding: var(--space-xs) var(--panel-pad) var(--panel-pad);
    font-size: var(--fs-label);
  }
  .search-grid > :nth-child(4n+3) { margin-left: var(--space-sm); }
  .search-grid .input, .search-grid .select { min-height: max(34px, 2em); font-size: var(--fs-label); width: 100%; }
  .search-filters, .search-actions { display: flex; gap: 10px; min-width: 0; }
  .search-filters .select { flex: 1; }
  .target { color: var(--muted); font-size: var(--fs-caption); }
  .search-actions { grid-column: 1 / -1; gap: var(--space-sm); padding-top: var(--space-md); flex-wrap: wrap; border-top: 1px solid var(--divider); }
  .search-actions .btn { min-width: 92px; min-height: 35px; }
  .search-grid .search-actions .category { width:auto; max-width:40%; min-width: 8em; }
  .search-actions .category:first-of-type {margin-left:auto;}
  .results { padding: 12px; min-width: 0; }
  .resource { min-height: calc(var(--row-height) + 22px); padding-block: var(--space-sm); }
  .resource img { object-fit: contain; border-radius: 6px; flex: 0 0 auto; }
  .author { margin-left: 8px; }
  .resource-info, .resource-stats { display: flex; align-items: center; gap: 5px; }
  .resource-info .tag {
    font-size: var(--fs-caption);
    line-height: var(--lh-caption);
    color: var(--primary-dim);
    background: color-mix(in srgb, var(--primary) 10%, transparent);
    padding: 0 4px;
    max-width: 21%;
    white-space: nowrap;
    text-overflow: ellipsis;
    overflow: hidden;
    border-radius: 3px;
    flex-shrink: 0;
  }
  .resource-stats { display: grid; grid-template-columns: minmax(80px, 1fr) 1fr 1fr; }
  .resource-stats span:nth-child(2) { display: flex; gap: 5px; align-items: center; }
  .pagination { align-self: center; display: flex; align-items: center; gap: 6px; padding: 5px 10px; color: var(--primary-dim); }
  .pagination button { width: 26px; height: 26px; }
  .pagination .previous { rotate: 90deg; }
  .pagination .next { rotate: -90deg; }
  .detail-footer {
    position: sticky;
    bottom: -5px;
    flex-wrap: wrap;
    flex: none;
    box-shadow: var(--glass-inset), var(--shadow-2);
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px;
    z-index: 2;
  }
  @container (max-width: 42em) {
    .search-grid { grid-template-columns: auto minmax(0,1fr); gap: var(--space-sm) var(--space-md); }
    .search-grid > :nth-child(4n+3) { margin-left: 0; }
    .search-actions .category:first-of-type { margin-left: 0; }
    .search-grid .search-actions .category { max-width: 100%; flex: 1 0 9em; }
  }
  .empty-state {
    display: flex; flex-direction: column; align-items: center; justify-content: center;
    gap: 8px; padding: 48px 20px; text-align: center;
    color: var(--text-dim);
  }
  .empty-state.compact { padding: 26px 12px; }
  .empty-icon { font-size: 28px; opacity: 0.8; }
  .empty-title { font-size: var(--fs-body); font-weight: 600; color: var(--text); }
  .empty-sub { font-size: var(--fs-caption); color: var(--text-dim); line-height: 1.6; max-width: 520px; user-select: text; }
  .empty-sub.err { color: var(--err); }

  .chip { font-size: var(--fs-caption); padding: 2px 8px; border-radius: 4px; background: var(--card-hover); color: var(--text-dim); }
  .chip.bad { background: color-mix(in srgb, var(--err) 15%, transparent); color: var(--err); }

  .project-hero {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 16px;
    padding: 18px 22px;
  }
  .project-identity { display: flex; gap: 14px; flex: 1; min-width: 0; }
  .project-icon {
    width: 64px;
    height: 64px;
    border-radius: 12px;
    object-fit: cover;
    flex: 0 0 auto;
    background: var(--card);
    border: 1px solid var(--border);
  }

  .project-copy { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .project-title-row { display: flex; align-items: center; gap: 9px; flex-wrap: wrap; }
  .project-title {
    margin: 0;
    font-size: var(--fs-title);
    line-height: var(--lh-title);
    letter-spacing: var(--tracking-title);
    font-weight: 700;
  }
  .source-pill {
    font-size: var(--fs-caption);
    font-weight: 700;
    padding: 2px 7px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--ok) 14%, transparent);
    color: var(--ok);
  }
  .source-pill.curseforge { background: color-mix(in srgb, var(--warn) 15%, transparent); color: var(--warn); }
  .project-desc {
    margin-top: 6px;
    color: var(--text-dim);
    font-size: var(--fs-label);
    line-height: 1.65;
    user-select: text;
  }
  .project-tags { display: flex; flex-wrap: wrap; gap: 5px; margin-top: 8px; }
  .project-tags span {
    font-size: var(--fs-caption);
    padding: 2px 7px;
    border-radius: 4px;
    background: color-mix(in srgb, var(--primary) 12%, transparent);
    color: var(--primary-dim);
  }
  .project-stats {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 16px;
    margin-top: 10px;
    color: var(--text-dim);
    font-size: var(--fs-caption);
  }
  .stat { display: inline-flex; align-items: center; gap: 5px; }
  .project-actions { display: flex; gap: 20px; flex-wrap: wrap; }
  .project-actions .btn { min-width: 140px; }
  .project-actions .btn, .detail-footer .btn { min-height: max(35px, 1.9em); }

  .target-note {
    display: flex;
    flex-wrap: wrap;
    overflow-wrap: anywhere;
    align-items: center;
    gap: 7px;
    padding: 8px 11px;
    border-radius: 7px;
    border: 1px solid color-mix(in srgb, var(--ok) 20%, transparent);
    background: color-mix(in srgb, var(--ok) 7%, transparent);
    color: var(--text-dim);
    font-size: var(--fs-caption);
  }
  .target-note b { color: var(--text); }
  .target-note :global(svg) { flex: 0 0 auto; color: var(--ok); }
  .target-note.bad {
    border-color: color-mix(in srgb, var(--err) 28%, transparent);
    background: color-mix(in srgb, var(--err) 7%, transparent);
    color: var(--err);
  }
  .target-note.bad :global(svg) { color: var(--err); }
  .target-meta { margin-left: auto; color: var(--text-dim); }

  .version-toolbar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px;
    position: sticky;
    top: 0;
    z-index: 3;
  }
  .detail-footer .footer-selected { min-width: 5em; overflow-wrap: anywhere; }
  .detail-footer .btn { flex: none; }
  .file-filters { display: flex; flex: 1; flex-wrap: wrap; gap: var(--space-sm); min-width: 0; }
  .file-filters > * { flex: 1 1 10em; min-width: 0; }
  .mod-install-target { display: grid; gap: var(--space-sm); }
  .file-list-status, .file-pagination { display: flex; align-items: center; justify-content: center; gap: var(--space-sm); }
  .file-list-status { flex-wrap: wrap; color: var(--text-dim); }
  .version-chips { display: flex; align-items: center; gap: 3px; flex: 1; min-width:0; overflow-x: auto; padding: 3px; scrollbar-width: thin; }
  .version-chips :global(.selection-lens) { background:var(--pcl-active); box-shadow:none; }
  .version-chips .version-chip { border-radius:99px; min-height:30px; }
  .version-chip {
    flex: 0 0 auto;
    padding: 5px 10px;
    border-radius: 4px;
    font-size: var(--fs-caption);
    color: var(--text-dim);
    white-space: nowrap;
  }
  .version-chip:hover { background: var(--card-hover); color: var(--text); }
  .version-chip.active { color: var(--selected); font-weight: 650; }
  .version-total { flex: 0 0 auto; color: var(--text-dim); font-size: var(--fs-caption); }

  .project-groups { display: flex; flex-direction: column; gap: 15px; }
  .project-group-head {
    border-radius: var(--radius);
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 40px;
    padding: var(--space-xs) 13px;
    text-align: left;
  }
  .project-group-head:hover { background: var(--card-hover); }
  .group-title { font-size: var(--fs-label); font-weight: 600; }
  .group-count { font-size: var(--fs-caption); color: var(--text-dim); }
  .group-spacer { flex: 1; }
  .group-items { border-top: 1px solid var(--border); }
  .project-version {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    text-align: left;
    border-bottom: 1px solid var(--border);
  }
  .project-version:last-child { border-bottom: none; }
  .project-version:hover { background: var(--card-hover); }
  .project-version.selected {
    background: color-mix(in srgb, var(--primary) 8%, transparent);
    box-shadow: inset 3px 0 0 var(--primary);
  }
  .channel { flex: 0 0 auto; }
  .version-content { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .version-title { font-size: var(--fs-label); font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .version-meta {
    display: flex;
    overflow-wrap: anywhere;
    flex-wrap: wrap;
    gap: 2px 10px;
    color: var(--text-dim);
    font-size: var(--fs-caption);
    line-height: 1.5;
    user-select: text;
  }
  .version-meta > span:not(:first-child)::before {
    content: '·';
    margin-right: 6px;
    color: var(--text-dim);
  }
  .version-compat { color: var(--primary-dim); font-size: var(--fs-caption); }
  .channel-text { color: var(--text-dim); }
  .version-select { flex: 0 0 auto; display: flex; color: var(--text-dim); }
  .project-version.selected .version-select { color: var(--primary-dim); }
  .detail-error {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 30px 12px;
    text-align: center;
  }
  .footer-selected {
    margin-right: auto;
    align-self: center;
    max-width: 56%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-dim);
    font-size: var(--fs-caption);
  }
  .footer-selected b { color: var(--text); font-weight: 600; }
  .footer-warn { color: var(--err); font-weight: 600; }

  .mcmod-box {
    padding: 14px 20px;
    border-left: 3px solid var(--ok);
    border-radius: 8px;
  }
  .mcmod-head { display: flex; align-items: center; gap: 8px; margin-bottom: 7px; }
  .mcmod-logo {
    font-size: var(--fs-caption); font-weight: 700; color: var(--ok);
    background: color-mix(in srgb, var(--ok) 14%, transparent);
    border: 1px solid color-mix(in srgb, var(--ok) 32%, transparent);
    border-radius: 4px; padding: 1px 6px; letter-spacing: 0.3px;
  }
  .mcmod-caption { font-size: var(--fs-caption); color: var(--text-dim); }
  .mcmod-link { margin-left: auto; font-size: var(--fs-caption); color: var(--ok); }
  .mcmod-link:hover { text-decoration: underline; }
  .mcmod-title { font-size: var(--fs-label); font-weight: 600; margin-bottom: 4px; }
  .mcmod-body { font-size: var(--fs-label); line-height: 1.75; color: var(--text-dim); user-select: text; }
  .mcmod-body.dim { color: var(--text-dim); }

  .modpack-note {
    padding: var(--space-md) var(--space-lg);
    border: 1px solid color-mix(in srgb, var(--primary) 24%, transparent);
    border-radius: var(--radius);
    background: var(--content-solid);
    color: var(--muted);
    font-size: var(--fs-label);
    line-height: var(--lh-body);
  }
  .modpack-note-head { display: flex; align-items: flex-start; gap: 7px; }
  .modpack-note-head :global(svg) { flex: 0 0 auto; color: var(--primary-dim); margin-top: 1px; }
  .modpack-name-row {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    align-items:center;
    gap: 5px;
    margin-top: 10px;
  }
  .modpack-name-row .defer-assets { display:flex; align-items:center; gap:7px; min-height:28px; font-weight:400; cursor:pointer; }
  .defer-assets input { width:18px; height:18px; accent-color:var(--primary); }
  .modpack-name-row label { color: var(--text); font-weight: 600; }
  .modpack-name-row .input {
    width:100%; min-width:0;
    height: auto;
    min-height: 30px;
    padding-block: var(--space-xs);
    font-size: var(--fs-body);
    line-height: var(--lh-heading);
  }
  .modpack-name-row .defer-assets {grid-column:1;grid-row:2; margin-right:10px;}
  .modpack-name-hint { font-size: var(--fs-caption); line-height: var(--lh-caption); color: var(--muted); }
  .warn-box { background: color-mix(in srgb, var(--err) 13%, transparent); border: 1px solid color-mix(in srgb, var(--err) 35%, transparent); border-radius: 7px; padding: 10px 12px; color: var(--err); font-size: var(--fs-label); }
  .warn-sub { color: var(--err); font-size: var(--fs-caption); margin-top: 4px; }
  .dep-title { font-size: var(--fs-label); font-weight: 600; margin: 12px 0 7px; }
  .dep-list { display: flex; flex-direction: column; gap: 5px; }
  .dep-row { display: flex; align-items: center; gap: 8px; font-size: var(--fs-label); padding: 7px 9px; background: var(--bg-deep); border-radius: 6px; }
  .tip { color: var(--text-dim); font-size: var(--fs-label); line-height: 1.6; margin: 10px 0 0; }

  @media (max-width: 780px) {
    .project-hero { flex-direction: column; }
    .project-identity { width: 100%; }
    .project-actions { flex-direction: row; flex-wrap: wrap; }
    .target-meta { margin-left: 0; }
    .footer-selected { max-width: 100%; }
  }
</style>
