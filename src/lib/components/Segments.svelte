<script lang="ts">
  import { glass } from '$lib/stores/glass';
  import type { SegmentsProps } from '$lib/glass';
  let {label,value,options,change}:SegmentsProps=$props();
  function attach(node:HTMLElement,props:SegmentsProps){return $glass?.mountSegments(node,props);}
</script>
{#if $glass}
  <div use:attach={{label,value,options,change}}></div>
{:else}
  <div role="group" aria-label={label} class="row">
    {#each options as opt}<button type="button" class="btn btn-secondary btn-sm" aria-pressed={opt.value===value} onclick={()=>change(opt.value)}>{opt.label}</button>{/each}
  </div>
{/if}
