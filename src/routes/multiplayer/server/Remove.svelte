<script lang="ts">
  import { fmtSize } from '$lib/api';
  import { glassButton } from '$lib/stores/glass';
  import { hint } from '$lib/stores/hint';
  import Confirm from '$lib/components/Confirm.svelte';
  import {server,type Server} from './api';
  let {data,blocked,run,removed}:{data:Server;blocked:boolean;run:(task:()=>Promise<void>)=>Promise<void>;removed:()=>Promise<void>}=$props();
  type Target={path:string;bytes:number};
  type Preview={token:string;bytes:number;targets:Target[];exports:(Target&{valid:boolean})[]};
  let preview=$state<Preview>(), name=$state(''), exports=$state<string[]>([]), confirm=$state(false);
  const total=$derived((preview?.bytes??0)+(preview?.exports.filter(e=>exports.includes(e.path)).reduce((n,e)=>n+e.bytes,0)??0));
  const attached=$derived(!data.origin||data.origin==='attached');
  function inspect(){name='';exports=[];void run(async()=>{preview=await server<Preview>('deletePreview',{id:data.id});});}
  function remove(){
    confirm=false;if(!preview||name!==data.name||blocked)return;
    const token=preview.token;preview=undefined;
    void run(async()=>{await server('delete',{id:data.id,name,exports,token});hint('success','已删除服务器和所选文件');await removed();});
  }
</script>
<h3>危险操作</h3>
<p class="warn">{attached?'此服可能直接使用原目录，彻底删除会永久删除原件。':'彻底删除会清除当前目录、存档、Mod、日志和本服备份。'}</p>
{#if preview}
  <div class="stack summary">
    <strong>将永久删除 · 预计释放 {fmtSize(total)}</strong>
    {#each preview.targets as item}<div class="row"><span class="grow selectable">{item.path}</span><small>{fmtSize(item.bytes)}</small></div>{/each}
    <strong>导出的 ZIP · 默认保留</strong>
    {#each preview.exports as item}
      <label class="check"><input type="checkbox" disabled={!item.valid||blocked} bind:group={exports} value={item.path}/><span class="selectable">{item.path}<small>{item.valid?fmtSize(item.bytes):'文件已变化或无法确认归属，将保留'}</small></span></label>
    {:else}<small>没有可确认归属的导出包。旧版未记录的文件会保留。</small>{/each}
    <label>输入「{data.name}」确认删除<input class="input" autocomplete="off" bind:value={name}/></label>
    <div class="row end"><button class="btn btn-secondary" use:glassButton onclick={()=>preview=undefined}>取消</button><button class="btn btn-danger" disabled={blocked||name!==data.name} onclick={()=>confirm=true}>永久删除所列文件</button></div>
  </div>
{:else}<div class="row"><button class="btn btn-danger" disabled={blocked} onclick={inspect}>彻底删除…</button></div>{/if}
<Confirm open={confirm} title={`永久删除「${data.name}」？`} description={`将删除 ${data.dir} 下的全部内容、本服备份和 ${exports.length} 个已勾选的导出包。此操作无法撤销。`} confirmLabel="彻底删除" danger disabled={blocked||name!==data.name} onCancel={()=>confirm=false} onConfirm={remove}/>
