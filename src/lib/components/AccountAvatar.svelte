<script lang="ts">
  import { onMount } from 'svelte';
  import { defaultSkinDataUrl } from '$lib/skin-utils';
  import { call, CMD } from '$lib/api';
  import type { Account, AccountSkin } from '$lib/types';

  interface Props {
    account?: Account | null;
    size?: number;
  }

  let { account = null, size = 46 }: Props = $props();
  let skin = $state('');
  const defaultSkin = defaultSkinDataUrl();
  let request = 0;
  let legacy = $state(false);
  let mounted = false;
  let lastId = '';

  onMount(() => {
    mounted = true;

    lastId = account?.id ?? '';
    void load(account);
    const onUpdated = (event: Event) => {
      const id = (event as CustomEvent<string>).detail;
      if (!id || id === account?.id) void load(account);
    };
    window.addEventListener('skin-updated', onUpdated);
    return () => window.removeEventListener('skin-updated', onUpdated);
  });

  $effect(() => {
    const id = account?.id ?? '';
    if (!mounted || id === lastId) return;
    lastId = id;
    void load(account);
  });

  async function load(acc: Account | null) {
    const token = ++request;
    skin = '';
    legacy = false;
    if (!acc) return;
    const r = await call<AccountSkin>(CMD.getAccountSkin, {
      accountId: acc.id,
      refresh: false
    });
    if (token !== request) return;
    if (r.code === 200 && r.data) {
      const url = r.data.skin || '';
      skin = url;
      if (!url) {
        legacy = false;
        return;
      }
      const img = new Image();
      img.onload = () => {
        if (skin === url) legacy = img.naturalHeight > 0 && img.naturalHeight <= 32;
      };
      img.onerror = () => {
        if (skin === url) legacy = false;
      };
      img.src = url;
    } else {
      skin = '';
      legacy = false;
    }
  }

  const title = $derived(account ? `${account.name} 的皮肤头像` : '默认皮肤头像');
  const avatarStyle = $derived(
    `width:${size}px;height:${size}px;--skin:url("${skin || defaultSkin}");` +
      `--skin-size:${legacy ? '800% 400%' : '800% 800%'};` +
      `--skin-pos:${legacy ? '14.2857% 33.3333%' : '14.2857% 14.2857%'};` +
      `--hat-pos:${legacy ? '71.4286% 33.3333%' : '71.4286% 14.2857%'}`
  );
</script>

<span
  class="acc-avatar"
  style={avatarStyle}
  {title}
  role="img"
  aria-label={title}
></span>

<style>
  .acc-avatar {
    position: relative;
    display: inline-block;
    flex: 0 0 auto;
    border-radius: 8px;
    overflow: hidden;
    background-color: var(--bg-deep);
    background-image: var(--skin);
    background-size: var(--skin-size, 800% 800%);
    /* 64×64 皮肤中头部正面位于 (8,8)；64×32 时按 800% 400% 缩放 */
    background-position: var(--skin-pos, 14.2857% 14.2857%);
    background-repeat: no-repeat;
    image-rendering: pixelated;
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.07);
  }
  .acc-avatar::after {
    content: '';
    position: absolute;
    inset: 0;
    background-image: var(--skin);
    background-size: var(--skin-size, 800% 800%);
    /* 帽子/头发覆盖层位于 (40,8) */
    background-position: var(--hat-pos, 71.4286% 14.2857%);
    background-repeat: no-repeat;
    image-rendering: pixelated;
    pointer-events: none;
  }
</style>
