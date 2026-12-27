<script lang="ts">
  import { resolveIcon } from '$lib/pcl-icons';

  let { name, size = 18 }: { name: string; size?: number } = $props();
  const icon = $derived(resolveIcon(name));
</script>

{#if icon}
  <svg class="nav-icon" width={size} height={size} viewBox={icon.box} aria-hidden="true"
    fill="currentColor" fill-rule={icon.nonzero ? 'nonzero' : 'evenodd'}>
    <path d={icon.d} />
  </svg>
{:else}
  <svg class="nav-icon" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true"
    fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round">
    {#if name === 'java'}
      <path d="M4 9h13v5a5 5 0 0 1-5 5H9a5 5 0 0 1-5-5zM17 10h1.5a3 3 0 0 1 0 6H17M5 22h12M8 6c-2-2 2-2 0-4m5 4c-2-2 2-2 0-4"/>
    {:else if name === 'server'}
      <rect x="3" y="3" width="18" height="7" rx="2"/><rect x="3" y="14" width="18" height="7" rx="2"/><path d="M7 6.5h.5M7 17.5h.5M12 10v4"/>
    {:else if name === 'transfer'}
      <path d="M3 7h17l-4-4m5 14H4l4 4"/>
    {:else if name === 'external'}
      <path d="M13 4h7v7M20 4L9 15M9 4H4v16h16v-5" />
    {:else if name === 'radio'}
      <circle cx="12" cy="12" r="10" />
    {:else if name === 'copy'}
      <rect x="8" y="8" width="13" height="14" rx="2" />
      <path d="M4 16H3V2h13v2" />
    {:else if name === 'maximize'}
      <rect x="2" y="2" width="20" height="20" />
    {:else if name === 'restore'}
      <path d="M7 7V2h15v15h-5M2 7h15v15H2z" />
    {:else if name === 'star'}
      <path d="m12 3 2.9 5.8 6.4.9-4.6 4.5 1.1 6.4-5.8-3-5.8 3 1.1-6.4-4.6-4.5 6.4-.9Z" />
    {:else if name === 'add'}
      <path d="M3 12h18M12 3v18" />
    {:else}
      <circle cx="12" cy="12" r="9"/><path d="M12 7v1m0 4v5" />
    {/if}
  </svg>
{/if}

<style>
  .nav-icon { display: block; flex: none; pointer-events: none; }
</style>
