<script lang="ts">
  import { browse, reveal } from './api';
  let {label,value=$bindable(''),placeholder='',extensions=[],start='',show=false,chosen}: {label:string;value?:string;placeholder?:string;extensions?:string[];start?:string;show?:boolean;chosen?:(path:string)=>void}=$props();
  async function pick(){const path=await browse(label,extensions,start||value);if(path){value=path;chosen?.(path);}}
</script>
<div class="field wide">
  <label>{label}<input class="input" bind:value {placeholder} title={value} /></label>
  <button class="btn btn-secondary btn-sm" type="button" onclick={pick}>浏览</button>
  {#if show && value}<button class="btn btn-text" type="button" onclick={()=>reveal(value)}>打开</button>{/if}
</div>
