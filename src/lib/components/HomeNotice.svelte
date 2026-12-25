<script lang="ts">
  import { home, readNotice } from '$lib/stores/home';
  import MyCard from './MyCard.svelte';

  let remote = $state('');
  let pending = $state(false);
  let failure = $state('');
  let attempt = $state(0);
  const source = $derived($home.url && URL.canParse($home.url) ? new URL($home.url).hostname : '');
  $effect(() => {
    const url = $home.url;
    void attempt;
    failure = '';
    remote = '';
    pending = !!url;
    if (!url) return;
    const controller = new AbortController();
    let active = true;
    const timer = setTimeout(() => controller.abort(), 8000);
    void readNotice(url, controller.signal).then(text => {
      if (active) remote = text;
    }, err => {
      if (!active) return;
      failure = controller.signal.aborted ? '加载超时' :
        err instanceof TypeError ? '无法读取，请检查网络、跨域许可和文本编码' : err.message;
    }).finally(() => {
      clearTimeout(timer);
      if (active) pending = false;
    });
    return () => { active = false; clearTimeout(timer); controller.abort(); };
  });
</script>

{#if $home.text || $home.url}
  <MyCard title={$home.title || '主页公告'} subtitle={source ? '来自 ' + source : undefined} collapsible>
    {#snippet actions()}
      {#if source}
        <button class="btn btn-text" disabled={pending} onclick={() => attempt++}>
          {pending ? '读取中…' : failure ? '重新加载' : '刷新公告'}
        </button>
      {/if}
    {/snippet}
    {#if failure}<p class="error" role="status">{failure}{#if $home.text}，已显示本地内容{/if}</p>{/if}
    {#if remote || $home.text}<p class="notice">{remote || $home.text}</p>{/if}
  </MyCard>
{/if}

<style>
  p { margin: 0; overflow-wrap: anywhere; }
  .notice { user-select: text; white-space: pre-wrap; line-height: var(--lh-body); }
  .error { color: var(--warn); font-size: var(--fs-label); }
</style>
