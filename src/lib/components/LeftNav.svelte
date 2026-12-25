<script lang="ts">
  import { selection as slideSelection } from '$lib/selection';
  import { page } from '$app/state';
  import { MORE_ITEMS, go } from '$lib/stores/nav';
  import { home } from '$lib/stores/home';
  import { arrowFocus } from '$lib/motion';
  import NavIcon from './NavIcon.svelte';

  const visible = $derived(MORE_ITEMS.filter(item =>
    item.href === '/logs' || item.href === page.url.pathname || !$home.hidden.includes(item.href)));
</script>

<nav class="pcl-sidebar" use:slideSelection={'y'} use:arrowFocus={'vertical'} aria-label="更多">
  {#each visible as item (item.href)}
    <button class="pcl-nav-item" class:active={page.url.pathname === item.href}
      aria-current={page.url.pathname === item.href ? 'page' : undefined}
      onclick={() => go(item.href)}>
      <span data-icon-slot={item.slot}><NavIcon name={item.icon} size={16} /></span>
      {item.title}
    </button>
  {/each}
</nav>

<style>
  .pcl-nav-item {
    min-height: 36px;
    font-size: min(var(--fs-body), 18px);
    padding-inline: clamp(12px, 100px - 5 * var(--fs-body), 20px) 10px;
  }
</style>
