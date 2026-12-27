<script lang="ts">
  import { untrack } from 'svelte';
  import { hint } from '$lib/stores/hint';
  import Modal from '$lib/components/Modal.svelte';
  import { server,join,reveal,browse,type Server,type Details } from './api';
  import OnlineMods from './OnlineMods.svelte';
  import Remove from './Remove.svelte';
  import {glassButton} from '$lib/stores/glass';
  import PathField from './PathField.svelte';
  let {data,detail,refresh,run,busy,running,tab,forget,removed}:{data:Server;detail:Details;refresh:()=>Promise<void>;run:(task:()=>Promise<void>)=>Promise<void>;busy:boolean;running:boolean;tab:string;forget:()=>Promise<void>;removed:()=>Promise<void>}=$props();
  let name=$state(untrack(()=>data.name)), path=$state(untrack(()=>data.export)), dest=$state(''), filter=$state('');
  let preset=$state('full'),confirm=$state(''),restore=$state(''),result=$state('');
  const groups:Record<string,string>={runtime:'运行文件',mods:'Mod 与插件',config:'配置',scripts:'启动脚本',world:'世界',players:'玩家数据',admins:'管理员、封禁与白名单',logs:'日志与崩溃报告',backup:'历史备份'};
  const standard=Object.keys(groups).slice(0,7);
  let selected=$state([...standard]);
  function execute(op:string,p:Record<string,unknown>,msg:string){
    confirm='';void run(async()=>{const value=await server<string>(op,{id:data.id,...p});hint('success',msg);if(op==='export')result=value;await refresh();});
  }
  const blocked=$derived(busy||running);
</script>
<div class="panel stack">
  {#if running}<p class="warn">请先停服，以免写入时文件发生变化。</p>{/if}
  {#if tab==='mods'}
    <OnlineMods {data} {blocked} {refresh} {run}/>
    <div class="row"><h2>服务器 Mod · {detail.mods.length}</h2><button class="btn btn-secondary" use:glassButton={'tinted'} disabled={blocked} onclick={async()=>{const file=await browse('导入 Mod',['jar']);if(file)execute('mod',{file},'已复制到服务器');}}>导入 Mod</button></div>
    <input type="search" class="input" bind:value={filter} aria-label="搜索 Mod" placeholder="搜索文件名"/>
    {#each detail.mods.filter(m=>m.toLowerCase().includes(filter.toLowerCase())) as mod (mod)}
      <label class="check"><input type="checkbox" checked={!mod.endsWith('.disabled')} disabled={blocked} onchange={e=>{e.currentTarget.checked=!mod.endsWith('.disabled');execute('mod',{name:mod},'Mod 状态已更新');}}/>{mod}</label>
    {:else}<p>没有符合条件的 Mod。原版服务端不会加载 Mod。</p>{/each}
  {:else if tab==='files'}
    <div class="row"><h2>世界备份</h2><button class="btn btn-primary" use:glassButton={'tinted'} disabled={blocked} onclick={()=>execute('backup',{},'世界已备份')}>立即备份</button></div>
    <p>备份当前世界目录及玩家进度。恢复会先备份现有世界。</p>
    <button class="btn btn-text" use:glassButton={'tinted'} onclick={()=>reveal(join(data.backup,data.id))}>打开备份目录</button>
    {#each detail.backups as item}<div class="row"><span class="grow">{item}</span><button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} disabled={blocked} onclick={()=>{restore=item;confirm='restore';}}>恢复</button></div>{:else}<small>暂无备份</small>{/each}
    <h3>迁移服务器</h3><p>复制并校验后才切换路径，原目录保留。</p>
    <PathField label="新的空目录" bind:value={dest}/>
    <div class="row end"><button class="btn btn-secondary" use:glassButton={'tinted'} disabled={blocked||!dest} onclick={()=>execute('migrate',{path:dest},'已切换到新目录，原文件已保留')}>复制并切换</button></div>
    <h3>从列表移除</h3><p>仅取消管理，所有服务器文件仍保留在磁盘上。</p>
    <button class="btn btn-secondary" use:glassButton={'tinted'} disabled={blocked} onclick={()=>confirm='forget'}>仅从列表移除</button>
    <Remove {data} {blocked} {run} {removed}/>
  {:else}
    <h2>导出服务器</h2>
    <div class="fields"><label>导出方式<select class="select" bind:value={preset}><option value="full">整服迁移</option><option value="share">分享模板</option><option value="custom">自定义</option></select></label>
      <label>压缩包名称<input class="input" bind:value={name} placeholder="自动补上 .zip"/></label></div>
    <PathField label="导出位置" bind:value={path} show/>
    {#if preset==='share'}<p>仅打包服务端 JAR、依赖与 Mod，不含世界、玩家数据、配置和脚本。请确认有权分发所选文件。</p>
    {:else}<p>默认不含缓存、日志、历史备份与 EULA 文件。迁移包可能包含私密设置，请勿直接公开。</p>
      <div class="fields">{#each Object.entries(groups) as [key,title]}
        <label class="check"><input type="checkbox" disabled={preset!=='custom'} checked={(preset==='full'?standard:selected).includes(key)} onchange={e=>selected=e.currentTarget.checked?[...selected,key]:selected.filter(k=>k!==key)}/>{title}</label>
      {/each}</div>
    {/if}
    {#if result}<p class="selectable">已导出至 {result}</p>{/if}
    <div class="row end"><button class="btn btn-primary" use:glassButton={'tinted'} disabled={blocked||!path||!name} onclick={()=>execute('export',{path,name,share:preset==='share',groups:preset==='full'?standard:selected},'ZIP 导出完成')}>导出 ZIP</button></div>
  {/if}
</div>
<Modal open={!!confirm} title={confirm==='restore'?'恢复世界':'移除服务器记录'} onClose={()=>confirm=''}>
  {confirm==='restore'?`先备份当前世界，再恢复 ${restore}。`:`将从列表中移除「${data.name}」，磁盘上的文件会保留。`}
  {#snippet footer()}<button class="btn btn-secondary" use:glassButton={'tinted'} onclick={()=>confirm=''}>取消</button><button class="btn btn-primary" use:glassButton={'tinted'} onclick={()=>confirm==='restore'?execute('restore',{name:restore},'已恢复世界'):run(forget)}>确认</button>{/snippet}
</Modal>
