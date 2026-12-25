<script lang="ts">
  interface Props {
    format: string;
    size?: number;
  }
  let { format, size = 20 }: Props = $props();

  const META: Record<string, { label: string; color: string; name: string }> = {
    litematic: { label: 'L', color: '#4a9eff', name: 'Litematica' },
    schem: { label: 'S', color: '#39c5a4', name: 'Sponge / WorldEdit' },
    schematic: { label: 'W', color: '#f0a33c', name: 'WorldEdit / MCEdit' },
    schematica: { label: 'SC', color: '#b07cff', name: 'Schematica' },
    nbt: { label: 'N', color: '#e46d8a', name: '结构 NBT' }
  };
  const meta = $derived(META[format] || { label: '?', color: '#7a8599', name: format });
</script>

<span
  class="fmt-icon"
  style={`--fmt-color:${meta.color};--fmt-size:${size}px`}
  title={meta.name}
  aria-label={meta.name}
>
  <svg viewBox="0 0 20 20" width={size} height={size} aria-hidden="true">
    <path d="M10 1.8l7 4v8.4l-7 4-7-4V5.8z" fill="none" stroke="currentColor" stroke-width="1.2" />
    <path d="M3 5.8l7 4 7-4M10 9.8v8.4" fill="none" stroke="currentColor" stroke-width="1.2" />
  </svg>
  <span>{meta.label}</span>
</span>

<style>
  .fmt-icon {
    position: relative;
    width: var(--fmt-size);
    height: var(--fmt-size);
    flex: 0 0 var(--fmt-size);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--fmt-color);
    border-radius: 5px;
    background: color-mix(in srgb, var(--fmt-color) 14%, transparent);
    font-size: calc(var(--fmt-size) * 0.36);
    font-weight: 700;
    line-height: 1;
  }
  .fmt-icon svg { opacity: 0.55; }
  .fmt-icon span {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--fmt-color);
  }
</style>
