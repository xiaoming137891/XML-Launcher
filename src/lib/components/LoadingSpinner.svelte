<script lang="ts">
  import NavIcon from './NavIcon.svelte';

  interface Props {
    text?: string;
    inline?: boolean;
    size?: number;
  }
  let { text = '加载中…', inline = false, size }: Props = $props();
  const iconSize = $derived(size ?? (inline ? 16 : 35));
</script>

<span class="loader" class:inline role="status">
  <span class="scene" style:font-size={`${iconSize}px`} aria-hidden="true">
    <span class="pickaxe"><NavIcon name="pickaxe" size={iconSize} /></span>
    <span class="chip left"></span>
    <span class="chip right"></span>
  </span>
  {#if text}<span>{text}</span>{/if}
</span>

<style>
  .loader {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 36px 0;
    font-size: 16px;
    color: var(--primary);
    text-align: center;
  }
  .inline {
    display: inline-flex;
    flex-direction: row;
    padding: 0;
    gap: 8px;
    font-size: 13px;
  }
  /* MyLoading 的 60 × 47 画布以 35px 镐头为基准，内联时等比缩放。 */
  .scene {
    position: relative;
    flex: none;
    width: 1.7143em;
    height: 1.3429em;
  }
  .scene::after {
    content: '';
    position: absolute;
    bottom: 0;
    left: 0;
    width: .7143em;
    height: max(1px, .0571em);
    background: currentColor;
  }
  .pickaxe {
    position: absolute;
    left: .2857em;
    top: .1714em;
    transform-origin: .8571em .8571em;
    transform: rotate(55deg);
    animation: swing 1.5s infinite;
  }
  .pickaxe :global(svg) { overflow: visible; fill: none; stroke: currentColor; stroke-width: 51; }
  .chip {
    position: absolute;
    bottom: .0571em;
    width: .0857em;
    height: .1429em;
    background: currentColor;
    clip-path: polygon(0 0, 100% 0, 50% 100%);
    opacity: 0;
    animation: scatter 1.5s infinite;
  }
  .left { left: .2em; --direction: -.2em; --angle: -45deg; }
  .right { left: .4em; --direction: .2em; --angle: 45deg; }
  @keyframes swing {
    0%, 16.7% { transform: rotate(55deg); animation-timing-function: cubic-bezier(.6,-.2,.85,.35); }
    40% { transform: rotate(-20deg); animation-timing-function: ease-out; }
    70% { transform: rotate(60deg); }
    100% { transform: rotate(55deg); }
  }
  @keyframes scatter {
    0%, 39%, 65%, 100% { opacity: 0; }
    40% { opacity: 1; transform: translate(0) rotate(var(--angle)); }
    65% { transform: translate(var(--direction), -.31em) rotate(var(--angle)); }
  }
  @media (prefers-reduced-motion: reduce) {
    .pickaxe, .chip { animation: none; }
  }
</style>
