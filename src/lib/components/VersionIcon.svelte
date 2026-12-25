<script lang="ts">
  interface Props {
    loader?: string;
    kind?: string;
    icon?: string;
    size?: number;
    title?: string;
  }

  let { loader = 'vanilla', kind = 'release', icon = '', size = 40, title }: Props = $props();
  const clipId = $props.id();
  let brokenIcon = $state('');

  // PCL ModMinecraft.vb 中的版本图标映射。Quilt 使用启动器已有的图标。
  const block = $derived.by(() => {
    switch (loader.toLowerCase()) {
      case 'forge': return 'Anvil';
      case 'neoforge': return 'NeoForge';
      case 'fabric': return 'Fabric';
      case 'quilt': return null;
      case 'optifine': return 'GrassPath';
      case 'optifabric': return 'OptiFabric';
      case 'liteloader': return 'Egg';
    }
    switch (kind.toLowerCase()) {
      case 'snapshot': return 'CommandBlock';
      case 'old_alpha':
      case 'old_beta': return 'CobbleStone';
      case 'fool': return 'GoldBlock';
      case 'error': return 'RedstoneBlock';
      default: return 'Grass';
    }
  });
</script>

<span class="vicon" style:width={`${size}px`} style:height={`${size}px`} {title} aria-hidden={title ? undefined : 'true'}>
  {#if icon && icon !== brokenIcon}
    <img src={icon} alt="" draggable="false" onerror={() => (brokenIcon = icon)} />
  {:else if block}
    <img src={`/pcl/Blocks/${block}.png`} alt="" draggable="false" />
  {:else}
    <svg viewBox="0 0 64 64" aria-hidden="true">
      <defs>
        <clipPath id={clipId}>
          <rect x="8" y="8" width="48" height="48" rx="9" />
        </clipPath>
      </defs>
      <g clip-path={`url(#${clipId})`}>
        <rect x="8" y="8" width="24" height="24" fill="#6c5ad4" />
        <rect x="32" y="8" width="24" height="24" fill="#3ca7a4" />
        <rect x="8" y="32" width="24" height="24" fill="#e18a5c" />
        <rect x="32" y="32" width="24" height="24" fill="#d9c85c" />
        <path d="M32 8v48M8 32h48" stroke="#f3ecdf" stroke-width="2" stroke-dasharray="3 3" opacity=".9" />
        <path d="M8 8h48v48H8Z" fill="none" stroke="#443b31" stroke-width="1.2" opacity=".35" />
        <path d="m11 13 6 6M47 11l6 6M11 47l6 6M47 47l6 6" stroke="#f3ecdf" stroke-width="1.2" opacity=".35" />
      </g>
      <rect x="8" y="8" width="48" height="48" rx="9" fill="none" stroke="#5b4c3a" stroke-width="1.2" opacity=".5" />
    </svg>
  {/if}
</span>

<style>
  .vicon { display: inline-flex; flex: none; }
  img, svg { width: 100%; height: 100%; object-fit: contain; }
</style>
