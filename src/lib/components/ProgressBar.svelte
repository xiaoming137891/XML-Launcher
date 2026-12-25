<script lang="ts">
  interface Props {
    percent: number;
    label?: string;
    sub?: string;
  }
  let { percent, label = '', sub = '' }: Props = $props();
  let pct = $derived(Math.max(0, Math.min(100, Number.isFinite(percent) ? percent : 0)));
</script>

<div class="wrap">
  {#if label || sub}
    <div class="head">
      <span class="label">{label}</span>
      <span class="pct">{pct.toFixed(0)}%</span>
    </div>
    {#if sub}<div class="sub truncate">{sub}</div>{/if}
  {/if}
  <div class="track" role="progressbar" aria-label={label || sub || '进度'} aria-valuenow={Math.round(pct)}>
    <div class="bar" style:transform={`scaleX(${pct / 100})`}></div>
  </div>
</div>

<style>
  .wrap { width: 100%; font-variant-numeric: tabular-nums; }
  .head { display: flex; justify-content: space-between; font-size: var(--fs-caption); color: var(--text-dim); margin-bottom: 6px; }
  .pct { color: var(--primary); }
  .sub { font-size: var(--fs-caption); color: var(--text-dim); margin-bottom: 6px; }
  .track { height: 8px; background: var(--pcl-active); border-radius: var(--radius-sm); overflow: hidden; }
  .bar {
    height: 100%;
    background: var(--primary);
    transform-origin: left center;
    transition: transform var(--dur-fast) var(--ease-out);
  }
</style>
