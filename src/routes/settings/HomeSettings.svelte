<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { get } from 'svelte/store';
  import { MAIN_ITEMS } from '$lib/stores/nav';
  import { slideSwitch } from '$lib/fluid-controls';
  import { defaults, home, saveHome, sidebarGroups, type Home } from '$lib/stores/home';
  import { foldLayout, surface } from '$lib/motion';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import { hint } from '$lib/stores/hint';
  import MyCard from '$lib/components/MyCard.svelte';

  const tabs = MAIN_ITEMS.filter(t => t.href !== '/' && t.href !== '/settings');
  let draft = $state<Home>({ ...get(home) });
  let busy = $state(false);
  let expanded = $state(false);
  const hiddenCount = $derived(sidebarGroups.flatMap(group => group.items.map(item => item.href))
    .filter(href => draft.hidden.includes(href)).length);
  const changed = $derived(draft.title !== $home.title || draft.url !== $home.url ||
    draft.text !== $home.text || draft.hidden.join() !== $home.hidden.join());

  function toggle(href: string, show: boolean) {
    draft.hidden = show ? draft.hidden.filter(h => h !== href) : [...draft.hidden, href].sort();
  }

  async function submit() {
    if (busy || !changed) return;
    busy = true;
    try {
      const { hidden, title, text, url } = $state.snapshot(draft);
      if (await saveHome({ hidden, title, text, url })) {
        draft = { ...get(home) };
        hint('success', '主页和导航已保存');
      }
    } finally { busy = false; }
  }
</script>

{#snippet switches(items: { href: string; title: string }[])}
  <div class="choices">
    {#each items as item (item.href)}
      <label>
        <input type="checkbox" role="switch" use:slideSwitch checked={!draft.hidden.includes(item.href)}
          onchange={(event) => toggle(item.href, event.currentTarget.checked)} />
        {item.title}
      </label>
    {/each}
  </div>
{/snippet}

<MyCard title="主页和导航" subtitle="选择标题栏和侧栏入口，或在版本列表上方显示文字公告" collapsible collapsed>
  <form onsubmit={e => { e.preventDefault(); void submit(); }}>
    <fieldset disabled={busy}>
      <fieldset>
        <legend>在标题栏中显示</legend>
        {@render switches(tabs)}
      </fieldset>
      <div class="fold-panel" class:collapsed={!expanded} use:foldLayout={!expanded}>
        <div class="choices">
          <button type="button" class="btn btn-text" aria-expanded={expanded} onclick={() => expanded = !expanded}>
            <span class="chevron" class:expanded><NavIcon name="chevron" size={12} /></span>
            侧栏分类{hiddenCount ? '（已隐藏 ' + hiddenCount + ' 项）' : ''}
          </button>
          <button type="button" class="btn btn-text" disabled={!draft.hidden.length}
            onclick={() => draft.hidden = []}>显示全部入口</button>
        </div>
        {#if expanded}
          <div class="groups fold-body" transition:surface={'fold'}>
            {#each sidebarGroups as group (group.title)}
              <fieldset>
                <legend>{group.title}</legend>
                {@render switches(group.items)}
              </fieldset>
            {/each}
          </div>
        {/if}
      </div>
      <p>启动和设置始终可用。通过快捷方式打开隐藏的分类时，入口会暂时显示，离开后自动隐藏。</p>
      <label class="line">公告标题<input class="input" maxlength="48" placeholder="主页公告" bind:value={draft.title} /></label>
      <label class="line">本地内容<textarea class="input" rows="3" maxlength="4000" bind:value={draft.text}
        placeholder="可填写游玩计划、服务器地址或整合包说明"></textarea></label>
      <label class="line">在线文本地址（可选）<input class="input" type="url" maxlength="2048" spellcheck="false"
        placeholder="https://example.org/news.txt" bind:value={draft.url} /></label>
      <p>设置后，每次打开主页会访问该站点。请使用允许跨域读取的公开 HTTPS 纯文本，不含账号和参数，最大 16 KB。读取失败时显示本地内容。两项都留空即可隐藏公告。</p>
      <div class="choices">
        <button use:glassButton class="btn btn-secondary" disabled={!changed} type="submit">保存主页和导航</button>
        <button class="btn btn-text" disabled={!changed} type="button" onclick={() => draft = { ...get(home) }}>撤销更改</button>
        <button class="btn btn-text" type="button" onclick={() => draft = defaults()}>填入默认值</button>
      </div>
    </fieldset>
  </form>
</MyCard>

<style>
  fieldset { margin: 0; padding: 0; border: 0; min-width: 0; display: grid; gap: var(--space-sm); }
  legend { margin-bottom: var(--space-xs); padding: 0; }
  p { margin: 0; color: var(--muted); font-size: var(--fs-label); }
  .choices, .choices label { display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-xs) var(--space-lg); }
  .choices label { cursor: pointer; gap: var(--space-sm); min-height: 34px; flex-wrap: nowrap; }
  .groups { display: grid; gap: var(--space-md); margin-top: var(--space-sm); }
  .chevron { display: inline-flex; transition: transform var(--dur-reveal) var(--spring-ui); }
  .chevron.expanded { transform: rotate(180deg); }
  .line { display: grid; gap: var(--space-xs); min-width: 0; }
  textarea.input { height: auto; min-height: 5em; resize: vertical; line-height: var(--lh-body); }
</style>
