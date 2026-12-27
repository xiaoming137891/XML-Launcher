<script lang="ts">
  import Modal from '$lib/components/Modal.svelte';
  import { hint } from '$lib/stores/hint';
  import { onMount } from 'svelte';
  import { server, report } from './api';
  type Tree = { [key:string]:Tree|string|number|boolean|null };
  type Doc = {source:string;codec:string;hash:string;tree:Tree;error:string;undo:boolean};
  let {id,files,refresh}:{id:string;files:string[];refresh:()=>Promise<void>}=$props();
  let file=$state('server.properties'), doc=$state<Doc>(), source=$state(''),tree=$state<Tree>({});
  let visual=$state(false), query=$state(''),filter=$state(''), preview=$state<string>(), saving=$state(false);
  let dirty=$derived(!!doc && (visual?JSON.stringify(doc.tree)!==JSON.stringify(tree):source!==doc.source));
  let changes=$derived.by(()=>{
    if(preview===undefined||!doc)return [];
    const a=doc.source.split(/\r?\n/), b=preview.split(/\r?\n/);
    return Array.from({length:Math.max(a.length,b.length)},(_,i)=>i).filter(i=>a[i]!==b[i]).map(i=>`${i+1}  − ${a[i]??''}\n     + ${b[i]??''}`);
  });
  async function load(path:string){
    saving=true;
    try{const value=await server<Doc>('read',{id,file:path});file=path;doc=value;source=value.source;tree=structuredClone(value.tree);visual=!!value.tree && typeof value.tree==='object' && source.length<200000;preview=undefined;query='';}
    catch(e){report(e);}finally{saving=false;}
  }
  onMount(()=>{void load(file);});
  async function apply(op:'validate'|'config'|'undo'){
    if(!doc)return;saving=true;
    try{
      const result=await server<string>(op,{id,file,source,hash:doc.hash,tree,visual});
      if(op==='validate'){preview=result;return;}
      hint('success',op==='undo'?'已恢复上次保存前的配置':'已保存并备份，重启服务器生效');
      await load(file);await refresh();
    }catch(e){report(e);}finally{saving=false;}
  }
</script>
{#snippet branch(obj:Tree, prefix:string,depth:number)}
  {#each Object.keys(obj) as k (k)}
    {@const path=prefix?`${prefix}.${k}`:k}
    {@const value=obj[k]}
    {#if value!==null && typeof value==='object'}
      {#if depth<20}<details open={depth<1||!!query}><summary>{k} · {Object.keys(value).length}</summary><div class="tree">{@render branch(value,path,depth+1)}</div></details>{:else}<small>层级较深，请在源码模式编辑。</small>{/if}
    {:else if (path+' '+String(value)).toLowerCase().includes(query.toLowerCase())}
      {#if typeof value==='boolean' || (file.endsWith('.properties') && ['true','false'].includes(String(value)))}
        <label class="check"><input type="checkbox" checked={String(value)==='true'} onchange={e=>obj[k]=typeof value==='boolean'?e.currentTarget.checked:String(e.currentTarget.checked)}/>{k}</label>
      {:else if typeof value==='number'}
        <label>{k}<input class="input" type="number" step="any" value={value} oninput={e=>{if(Number.isFinite(e.currentTarget.valueAsNumber))obj[k]=e.currentTarget.valueAsNumber;}}/></label>
      {:else if value!==null}
        <label>{k}<input class="input" value={value} oninput={e=>obj[k]=e.currentTarget.value}/></label>
      {:else}<small>{k} · null（请在源码模式编辑）</small>{/if}
    {/if}
  {/each}
{/snippet}
<div class="panel stack">
  <h2>配置文件</h2>
  <div class="fields">
    <label>查找文件<input class="input" type="search" bind:value={filter} placeholder="名称或相对路径"/></label>
    <label>当前配置<select class="select" value={file} disabled={saving||dirty} onchange={e=>load(e.currentTarget.value)}>{#each files.filter(f=>f===file||f.toLowerCase().includes(filter.toLowerCase())) as f}<option>{f}</option>{/each}</select></label>
  </div>
  {#if doc}
    <div class="row">
      <button class="btn btn-secondary btn-sm" aria-pressed={visual} disabled={dirty||!doc.tree||typeof doc.tree!=='object'||source.length>=200000} onclick={()=>visual=true}>可视化</button>
      <button class="btn btn-secondary btn-sm" aria-pressed={!visual} disabled={dirty} onclick={()=>visual=false}>源码</button>
      <small>{doc.codec} · {dirty?'请先保存或撤销编辑再切换':'更改通常在重启后生效'}</small>
    </div>
    {#if doc.error}<p class="warn">{doc.error}，可在源码中修复。</p>{/if}
    {#if visual}
      <input class="input" type="search" bind:value={query} placeholder="搜索键或值" aria-label="搜索键或值"/>
      <div class="tree">{@render branch(tree,'',0)}</div>
    {:else}
      <textarea class="input source" aria-label="配置源码" spellcheck={false} bind:value={source}></textarea>
    {/if}
    <div class="row end"><button class="btn btn-text" disabled={saving} onclick={()=>load(file)}>{dirty?'撤销编辑':'重新载入'}</button>
      <button class="btn btn-secondary btn-sm" disabled={dirty||saving||!doc.undo} onclick={()=>apply('undo')}>回退上次保存</button>
      <button class="btn btn-primary" disabled={saving||!dirty} onclick={()=>apply('validate')}>预览更改</button>
    </div>
  {/if}
</div>
<Modal open={preview!==undefined} title="确认配置更改" width={600} onClose={()=>preview=undefined}>
  <p>{file} · {changes.length} 行变化。将自动备份当前文件。</p>
  <pre class="diff">{changes.slice(0,200).join('\n')}{changes.length>200?'\n仅显示前 200 行':''}</pre>
  {#snippet footer()}<button class="btn btn-secondary" onclick={()=>preview=undefined}>返回</button><button class="btn btn-primary" disabled={saving} onclick={()=>apply('config')}>备份并保存</button>{/snippet}
</Modal>
<style>
  .tree{display:grid;gap:var(--space-sm);padding-inline-start:var(--space-sm);border-inline-start:1px solid var(--divider);min-width:0}
  .source,.diff{font:var(--fs-label)/1.6 Consolas,monospace;min-height:220px;width:100%;white-space:pre-wrap;overflow-wrap:anywhere;user-select:text;max-height:45vh;overflow:auto}
</style>
