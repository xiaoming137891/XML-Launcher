<script lang="ts">
  import { glass } from '$lib/stores/glass';
  import type { ToolsProps } from '$lib/glass';
  import type { LocalVersion } from '$lib/types';
  import { loaderLabel } from '$lib/stores/account';
  import MyCard from './MyCard.svelte';
  import NavIcon from './NavIcon.svelte';
  import VersionIcon from './VersionIcon.svelte';
  import { isModdedVersion, versionSubtitle } from '$lib/version-utils';

  type RowTool = ToolsProps['items'][number] & {run(): void};
  interface Props {
    versions: LocalVersion[];
    selected?: string;
    emptyText?: string;
    dense?: boolean;
    onSelect?: (v: LocalVersion) => void;
    onLaunch?: (v: LocalVersion) => void;
    onChangeIcon?: (v: LocalVersion) => void;
    tools?: (v: LocalVersion) => RowTool[];
    selectedTools?: (v: LocalVersion) => RowTool[];
  }

  let {
    versions,
    selected = '',
    emptyText = '还没有安装任何版本',
    dense = false,
    onSelect,
    onLaunch,
    onChangeIcon,
    tools, selectedTools
  }: Props = $props();

  function rowTools(v: LocalVersion, active: boolean): RowTool[] {
    const items: RowTool[] = [];
    if (onChangeIcon) items.push({
      id: 'image', icon: 'image', label: `更换 ${v.name} 的图标`, title: '更换版本图标',
      run: () => onChangeIcon?.(v)
    });
    if (tools) items.push(...tools(v));
    if (active && selectedTools) items.push(...selectedTools(v));
    return items;
  }

  function mountRowTools(node: HTMLElement, props: ToolsProps) {
    return $glass?.mountTools(node, props);
  }

  const groups = $derived.by(() => {
    const favorites = versions.filter(v => v.profile?.favorite && !v.profile.hidden);
    const hidden = versions.filter(v => v.profile?.hidden);
    const regular = versions.filter(v => !v.profile?.hidden && !v.profile?.favorite);
    const category = (v:LocalVersion) => v.profile?.category || (isModdedVersion(v) ? 'modded' : 'vanilla');
    const modded = regular.filter(v => category(v) === 'modded');
    const vanilla = regular.filter(v => category(v) === 'vanilla');
    const loaders = new Set(modded.map((v) => v.loader));
    const singleLoader = loaders.size === 1 && modded[0].loader;
    const moddedTitle = singleLoader && singleLoader !== 'vanilla' ? `${loaderLabel(singleLoader)} 版本` : '可安装 Mod';
    return [
      { key: 'favorites', title: '收藏夹', items: favorites },
      { key: 'modded', title: moddedTitle, items: modded },
      { key: 'vanilla', title: '常规版本', items: vanilla },
      { key: 'rare', title:'不常用版本', items:regular.filter(v => category(v)==='rare') },
      { key: 'special', title:'愚人节版本', items:regular.filter(v => category(v)==='special') },
      { key: 'hidden', title: '已从首页隐藏', items: hidden }
    ].filter((g) => g.items.length);
  });
</script>

{#if !versions.length}
  <div class="vempty">{emptyText}</div>
{:else}
  <div class="vlist" class:dense>
    {#each groups as group (group.key)}
      <MyCard title={`${group.title} (${group.items.length})`} collapsible padded={false}>
        <div class="vgroup-items" class:long={group.items.length > 50}>
          {#each group.items as v (v.name)}
            {@const active = v.name === selected}
            <div class="vitem" class:active>
              <button
                type="button"
                class="vmain"
                onclick={() => onSelect?.(v)}
                ondblclick={() => onLaunch?.(v)}
                aria-pressed={active}
                title={[v.name, v.profile?.description, versionSubtitle(v)].filter(Boolean).join(' · ')}
              >
                <VersionIcon loader={v.loader} kind={v.kind} icon={v.icon} size={dense ? 28 : 32} />
                <span class="vtext">
                  <span class="vname truncate">{v.name}</span>
                  <span class="vsub truncate">{v.profile?.description ? v.profile.description + ' · ' : ''}{versionSubtitle(v)}{v.mods ? `，${v.mods} 个 Mod` : ''}</span>
                </span>
                {#if active}<span class="chosen-mark" aria-hidden="true"><NavIcon name="check" size={16} /></span>{/if}
                {#if v.installing}
                  <span class="status">安装中</span>
                {:else if !v.has_jar}
                  <span class="status error">缺少 jar</span>
                {/if}
              </button>
              {#if onChangeIcon || tools || selectedTools}
                {@const items = rowTools(v, !!selectedTools && active)}
                <div class="vactions" style:--slots={Math.max(items.length, selectedTools ? 3 : 1)}>
                  {#if active && $glass && items.length}
                    <div use:mountRowTools={{label: v.name + ' 的操作', size: 'sm', iconsOnly: true, items,
                      onAction: (id) => items.find(item => item.id === id)?.run()}}></div>
                  {:else}
                    {#each items as item (item.id)}
                      <button type="button" class="btn-icon" class:remove={item.danger}
                        title={item.title || item.label} aria-label={item.label}
                        disabled={item.disabled} onclick={() => item.run()}>
                        <NavIcon name={item.icon} size={14} />
                      </button>
                    {/each}
                  {/if}
                </div>
              {/if}
            </div>
          {/each}
        </div>
      </MyCard>
    {/each}
  </div>
{/if}

<style>
  .vlist { display: flex; flex-direction: column; flex: none; gap: var(--section-gap); min-width: 0; }
  .vgroup-items { padding: 0 10px 10px; }
  .dense .vgroup-items { padding: 0 12px 10px; --version-height: max(44px, calc(var(--row-height) - 8px)); }
  /* Keep every keyboard target. Let the browser skip offscreen row contents,
     except the active row whose toolbar may draw beyond its bounds. */
  .long .vitem:not(.active) {
    content-visibility: auto;
    contain-intrinsic-block-size: auto max(var(--version-height, var(--row-height)), calc(var(--fs-body) * var(--lh-title) + var(--fs-caption) * var(--lh-heading) + 8px));
  }
  .vitem {
    display: flex;
    align-items: center;
    min-width: 0;
    border-radius: var(--radius-sm);
    font-variant-numeric: tabular-nums;
  }
  .vitem.active { background: var(--pcl-active); box-shadow: inset 3px 0 var(--selected); }
  .chosen-mark { color: var(--selected); padding-inline: 5px; }
  .vitem:not(.active):is(:hover, :focus-within) { background: var(--pcl-hover); }
  .vmain {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    min-height: var(--version-height, var(--row-height));
    gap: 12px;
    padding: 3px var(--space-sm);
    --press-scale: 1;
    text-align: left;
  }
  .vmain[aria-pressed="true"], .vmain:hover { color: var(--primary-dim); }
  .vmain[aria-pressed="true"] .vname { font-weight: 600; }
  .vtext { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .vname { font-size: var(--fs-body); line-height: var(--lh-title); }
  .vsub, .status { font-size: var(--fs-caption); line-height: var(--lh-heading); color: var(--muted); }
  .status { color: var(--primary); white-space: nowrap; }
  .error { color: var(--err); }
  /* Keep the double-click target stable as selection reveals two more actions. */
  .vactions {
    --action-size: 30px;
    display: flex;
    flex: none;
    min-width: calc(var(--slots) * var(--action-size) + 9px);
    align-items: center;
    padding-right: 5px;
    transition: opacity var(--dur-fast) var(--ease-out);
  }
  .vactions .btn-icon { width: var(--action-size); height: var(--action-size); flex: none; border-radius: 50%; }
  .remove:hover:not(:disabled) { color: var(--err); }
  @media (hover: hover) {
    .vitem:not(.active, :hover, :focus-within) .vactions {
      opacity: 0;
      pointer-events: none;
    }
  }
  .vempty { color: var(--text-dim); font-size: var(--fs-label); padding: var(--panel-pad) 2px; }
</style>
