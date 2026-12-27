<script lang="ts">
  import { CMD,fmtSize } from '$lib/api';
  import { hint } from '$lib/stores/hint';
  import { glassButton } from '$lib/stores/glass';
  import Segments from '$lib/components/Segments.svelte';
  import type { SearchHit,ProjectVersion } from '$lib/types';
  import { request,server,loaders,join,type Server } from './api';
  let {data,blocked,run,refresh}:{data:Server;blocked:boolean;run:(task:()=>Promise<void>)=>Promise<void>;refresh:()=>Promise<void>}=$props();
  type Plan={items:{id:string;file:string;bytes:number;installed:boolean;unknown:boolean}[];optional:{id:string;title:string}[];conflicts:string[];dir:string};
  type Hit=SearchHit & {server_side?:string};
  let source=$state('modrinth'), q=$state(''), hits=$state<Hit[]>(), page=$state(0), total=$state(0);
  let selected=$state<Hit>(), files=$state<ProjectVersion[]>([]), file=$state(''), optional=$state<string[]>([]), preview=$state<Plan>();
  const options=[{value:'modrinth',label:'Modrinth'},{value:'curseforge',label:'CurseForge'}];
  const filter=$derived({gameVersion:data.mc,loader:data.loader});
  const args=$derived({id:data.id,project:selected?.project_id,file,source,optional});
  const pending=$derived(preview?.items.filter(i=>!i.installed)??[]);
  function reset(){selected=undefined;preview=undefined;files=[];optional=[];file='';}
  function search(index=0){void run(async()=>{
    reset();hits=undefined;
    const res=await request<{hits:Hit[];total_hits:number}>(source==='modrinth'?CMD.searchModrinth:CMD.searchCurseforge,{query:q.trim(),projectType:'mod',...filter,offset:index*10,limit:10});
    hits=res.hits.filter(h=>h.server_side!=='unsupported');page=index; total=res.total_hits;
  });}
  async function plan(){preview=undefined;preview=await server<Plan>('planMods',args);}
  function open(hit:Hit){void run(async()=>{
    reset();selected=hit;
    files=(await request<ProjectVersion[]>(source==='modrinth'?CMD.getProjectVersions:CMD.getCurseforgeVersions,{projectId:hit.project_id,...filter})).filter(f=>f.filename.toLowerCase().endsWith('.jar')&&f.game_versions.includes(data.mc)&&f.loaders.some(l=>l.toLowerCase()===data.loader));
    if(files.length){file=files[0].id;await plan();}
  });}
  function install(){void run(async()=>{
    const n=await server<number>('installMods',{...args,preview});reset();hits=undefined;await refresh();hint('success',`已为「${data.name}」安装 ${n} 个 Mod`);
  });}
</script>
<div class="stack catalogue">
  <div class="row"><h2>在线下载</h2><small>{data.name} · {data.mc||'版本未知'} · {loaders[data.loader]}</small></div>
  {#if !data.mc||!data.loader||data.loader==='vanilla'}
    <p>原版服务端无法加载 Mod。若导入时识别有误，请在「可视化配置」里核对游戏版本和加载器。</p>
  {:else if selected}
    <div class="row"><button class="btn btn-secondary btn-sm" use:glassButton disabled={blocked} onclick={reset}>返回结果</button><strong>{selected.title}</strong></div>
    <small>{selected.description}</small>
    {#if files.length}
      <label>文件版本<select class="select" value={file} disabled={blocked} onchange={e=>{file=e.currentTarget.value;optional=[];void run(plan);}}>{#each files as v}<option value={v.id}>{v.name} · {v.version_type||'release'} · {fmtSize(v.file_size||0)}</option>{/each}</select></label>
      {#if preview}
        {#each preview.items as item,i}<div class="row"><span class="grow selectable">{item.file}</span><small>{item.installed?'已安装':i===0?'主文件':optional.includes(item.id)?'可选前置':'必需前置'} · {fmtSize(item.bytes)}</small></div>{/each}
        {#each preview.optional as dep}<label class="check"><input type="checkbox" checked={optional.includes(dep.id)} disabled={blocked} onchange={e=>{optional=e.currentTarget.checked?[...optional,dep.id]:optional.filter(id=>id!==dep.id);void run(plan);}}/>可选前置 · {dep.title}</label>{/each}
        {#if preview.items.some(i=>i.unknown)}<small>部分文件未声明服务器兼容性，请核对项目说明。</small>{/if}
        {#if preview.conflicts.length}<p class="warn">请检查已安装的冲突项目 · {preview.conflicts.join('、')}</p>{/if}
        <small class="selectable">安装到 {join(data.dir,'mods')}</small>
        <div class="row end"><button use:glassButton={'tinted'} class="btn btn-primary" disabled={blocked||!pending.length} onclick={install}>{pending.length?`安装 ${pending.length} 个文件 · ${fmtSize(pending.reduce((v,i)=>v+i.bytes,0))}`:'已全部安装'}</button></div>
      {:else if !blocked}<button class="btn btn-secondary" use:glassButton onclick={()=>run(plan)}>重新检查前置</button>{/if}
    {:else if !blocked}<p>没有找到兼容文件，请核对游戏版本和加载器。</p><button class="btn btn-secondary" onclick={()=>selected&&open(selected)}>重试</button>{/if}
  {:else}
    <form class="row" onsubmit={e=>{e.preventDefault();if(!blocked)search();}}>
      <div inert={blocked}><Segments label="Mod 下载源" {options} value={source} change={v=>{source=v;hits=undefined;page=0;}}/></div>
      <span class="grow search-shell" use:glassButton={'tinted'}><input type="search" class="input server-search" aria-label="在线搜索 Mod" placeholder="搜索名称，留空浏览热门" disabled={blocked} bind:value={q} oninput={()=>hits=undefined}/></span>
      <button class="btn btn-primary" use:glassButton={'tinted'} disabled={blocked}>搜索</button>
    </form>
    {#if hits}
      {#each hits as hit (hit.project_id)}
        <button class="hit" disabled={blocked} onclick={()=>open(hit)}><span class="row"><strong class="grow">{hit.title}</strong><small>{hit.downloads.toLocaleString()} 次下载</small></span><small>{hit.description}</small></button>
      {:else}<p>本页没有可用于此服务器的项目。</p>{/each}
      <div class="row end"><button class="btn btn-secondary btn-sm" disabled={blocked||page===0} onclick={()=>search(page-1)}>上一页</button><small>第 {page+1} 页</small><button class="btn btn-secondary btn-sm" disabled={blocked||(page+1)*10>=total} onclick={()=>search(page+1)}>下一页</button></div>
    {/if}
  {/if}
</div>
<style>
  .catalogue{border-bottom:1px solid var(--divider);padding-bottom:var(--space-md)}
  .hit{text-align:left;background:var(--soft);border:0;color:var(--text);padding:var(--space-md);border-radius:var(--radius-sm);cursor:pointer;overflow-wrap:anywhere}
  .hit:hover{background:var(--pcl-active)}.hit:active{opacity:.72}.hit>small{overflow:hidden;display:-webkit-box;line-clamp:2;-webkit-line-clamp:2;-webkit-box-orient:vertical}
</style>
