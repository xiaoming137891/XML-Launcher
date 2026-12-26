<script lang="ts">
  import { selection as slideSelection } from '$lib/selection';
  import { page } from '$app/state';
  import { goto } from '$app/navigation';
  import { arrowFocus, navigatePane } from '$lib/motion';
  import { home } from '$lib/stores/home';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import AccountSettings from './account.svelte';
  import JavaSettings from './java.svelte';
  import LaunchSettings from './launch.svelte';
  import UpdateSettings from './update.svelte';
  import AppearanceSettings from './appearance.svelte';
  import AboutPanel from '$lib/AboutPanel.svelte';

  const tabs = [
    { id: 'launch', label: '启动', icon: 'launchSettings', slot: 'tab3', panel: LaunchSettings },
    { id: 'account', label: '账号', icon: 'account', slot: 'tab1', panel: AccountSettings },
    { id: 'java', label: 'Java', icon: 'java', slot: 'tab2', panel: JavaSettings },
    { id: 'ui', label: '个性化', icon: 'ui', slot: 'tab5', panel: AppearanceSettings },
    { id: 'update', label: '更新', icon: 'update', slot: 'tab4', panel: UpdateSettings },
    { id: 'about', label: '关于', icon: 'about', slot: 'tab6', panel: AboutPanel }
  ];
  const selected = $derived(tabs.find((t) => t.id === page.url.searchParams.get('tab')) ?? tabs[0]);
  const visibleTabs = $derived(tabs.filter(tab =>
    tab === selected || !$home.hidden.includes('/settings?tab=' + tab.id)));
  let pane = $state<HTMLElement>();

  // 保留可中断的内容容器，切换分类时从顶部开始。
  $effect(() => {
    if (pane && selected) pane.scrollTop = 0;
  });
</script>

<div class="pcl-split">
  <nav class="pcl-sidebar" use:slideSelection={'y'} aria-label="设置分类" use:arrowFocus={'vertical'}>
    {#each visibleTabs as tab (tab.id)}
      <button class="pcl-nav-item" class:active={selected === tab}
        aria-current={selected === tab ? 'page' : undefined}
        onclick={() => goto('/settings?tab=' + tab.id, { replaceState: true, keepFocus: true })}>
        <span data-icon-slot={tab.slot}><NavIcon name={tab.icon} size={16} /></span>
        {tab.label}
      </button>
    {/each}
  </nav>
  <section class="pcl-pane" data-glass-scroll bind:this={pane} aria-label={selected.label} use:navigatePane={[0, tabs.indexOf(selected)]}>
    <selected.panel />
  </section>
</div>

<style>
  .pcl-nav-item {
    min-height: 36px;
    font-size: min(var(--fs-body), 18px);
    padding-inline: clamp(12px, 100px - 5 * var(--fs-body), 20px) 10px;
  }
  .pcl-pane { font-variant-numeric: tabular-nums; }
  .pcl-pane :global(.stack) { gap: var(--section-gap); }
</style>
