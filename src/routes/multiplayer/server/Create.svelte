<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { CMD,fmtSize } from '$lib/api';
  import { currentVersion, versions } from '$lib/stores/account';
  import { glassButton } from '$lib/stores/glass';
  import { browse, defaults, fresh, join, loaders, report, request, server, type Library,type Results,type Instance,type Server } from './api';
  import Segments from '$lib/components/Segments.svelte';
  import Settings from './Settings.svelte';
  import PathField from './PathField.svelte';
  let {lib,mode,dropped,busy,run,created}: {lib:Library;mode:string;dropped:string;busy:boolean;run:(task:()=>Promise<void>)=>Promise<void>;created:(s:Server)=>Promise<void>}=$props();
  let data=$state<Server>(untrack(()=>fresh(lib)));
  let values=$state({...defaults});
  let source=$state(''), inspected=$state(''), preview=$state<Results>(), rootIndex=$state(0), attach=$state(false);
  let selection=$state('');
  const root=$derived(preview?.options[rootIndex]);
  const parsed=$derived(preview?.scripts[(root?.root? root.root+'/':'')+selection]);
  const cores=$derived(root?.entries.filter(v=>/\.(jar|txt)$/i.test(v))??[]);
  const importing=$derived(mode==='import');
  const local=$derived(mode==='instance');
  let manual=$state(false);
  let mcList=$state<string[]>(['1.21.1','1.20.1','1.18.2']);
  let choices=$state<{version:string;stable:boolean}[]>([]), loading=$state(false), network=$state('');
  let instance=$state<Instance>(),copyConfig=$state(true),world=$state('');
  let generation=0;
  function choose(entry:string){
    selection=entry;const script=/\.(bat|cmd)$/i.test(entry);
    data.script=script?entry:'';data.original=script;
    data.entry=script?cores.find(v=>v===parsed?.entry)??(cores.length===1?cores[0]:''):entry;
    data.java=parsed?.java??'';data.ram=parsed?.ram||4096;data.jvm=parsed?.jvm??'';data.args=parsed?.args??'';
  }
  function selectRoot(i:number){rootIndex=i;data.mc=root?.mc||'';data.loader=root?.loader||'vanilla';choose(root?.entries[0]??'');}
  async function inspect(path:string){
    if(!path||busy)return;
    source=path;preview=undefined;attach=false;rootIndex=0;
    await run(async()=>{
      const result=await server<Results>('inspect',{source:path});
      if(source!==path)return;
      preview=result;inspected=path;selectRoot(0);
      data.name=root?.root.split('/').pop()|| (result.folder||path).split(/[\\/]/).pop()?.replace(/\.(zip|7z|rar)$/i,'')||'我的服务器';
    });
  }
  async function releases(){
    try{const list=await request<{id:string;kind:string}[]>(CMD.fetchRemoteVersions);
      mcList=list.filter(v=>{const [major,minor,patch=0]=v.id.split('.').map(Number);return v.kind==='release'&&(major>1||minor>18||minor===18&&patch>=2);}).map(v=>v.id);
    }catch{manual=true;network='暂时无法获取完整正式版列表，可手动输入版本号。';}
  }
  async function refreshLoaders(prefer=''){
    const rev=++generation;network='';choices=[];data.loaderVersion=prefer;data.ram=data.loader==='vanilla'?2048:4096;
    if(data.loader==='vanilla'){loading=false;return;}
    loading=true;
    try{const values=await request<typeof choices>(CMD.fetchLoaderVersions,{mcVersion:data.mc,loader:data.loader});if(rev!==generation)return;
      choices=values;data.loaderVersion=prefer||values.find(v=>v.stable)?.version||values[0]?.version||'';
      if(!data.loaderVersion)network='这个版本没有可用的加载器，请换一个组合。';
    } catch(e){if(rev===generation)report(e);}finally{if(rev===generation)loading=false;}
  }
  async function pickLocal(name:string){
    const v=$versions.find(row=>row.name===name);if(!v)return;
    data.instance=name;data.name=name+' 服务器';data.mc=v.game_version;data.loader=v.loader||'vanilla';data.mods=[];world='';instance=undefined;
    if(!(data.loader in loaders)){network='此实例的加载器不在支持范围内，可导入现有服务端。';return;}
    network='';void refreshLoaders(v.loader_version);
    await run(async()=>{instance=await server<Instance>('instance',{name});data.mods=instance.mods.filter(m=>m.side==='server').map(m=>m.name);});
  }
  onMount(()=>{
    if(importing){if(dropped)void inspect(dropped);}
    else if(local)void pickLocal($currentVersion||$versions[0]?.name);
    else void releases();
  });
  function submit(){
    if(importing && (!preview||source!==inspected||!root))return;
    void run(async()=>{
      const s=await server<Server>('create',{server:data,source:importing?source:'',root:root?.root??'',attach,properties:values,world,copyConfig});
      await created(s);
    });
  }
</script>
<div class="panel stack">
  <h2>{importing?'导入已有服务器':local?'从游戏实例创建':'新建服务器'}</h2>
  {#if importing}
    <p>拖入文件夹、服务端 JAR、BAT、CMD 或单卷未加密的 ZIP、7Z、RAR。导入时不会运行文件。</p>
    <div class="row">
      <button class="btn btn-secondary" use:glassButton={'tinted'} disabled={busy} onclick={async()=>{const path=await browse('选择服务器目录');if(path)void inspect(path);}}>选择文件夹</button>
      <button class="btn btn-secondary" use:glassButton={'tinted'} disabled={busy} onclick={async()=>{const path=await browse('选择服务器文件',['jar','bat','cmd','zip','7z','rar']);if(path)void inspect(path);}}>选择文件或压缩包</button>
    </div>
    <div class="field"><label>来源<input class="input" placeholder="也可粘贴完整路径" bind:value={source}/></label><button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} disabled={!source||busy} onclick={()=>inspect(source)}>识别</button></div>
    {#if preview && inspected===source && root}
      <div class="summary stack">
        <label>服务器根目录 · 共 {fmtSize(preview.bytes)}<select class="select" value={rootIndex} onchange={e=>selectRoot(Number(e.currentTarget.value))}>{#each preview.options as option,i}<option value={i}>{option.root||preview.folder||'压缩包根目录'}</option>{/each}</select></label>
        <p>{loaders[root.loader]||'待确认'} {root.mc||''}（推测） · {root.mods} 个 Mod · {root.worlds.length?'世界 '+root.worlds.join('、'):'未发现存档'}</p>
        <label>启动文件<select class="select" value={selection} onchange={e=>choose(e.currentTarget.value)}><option value="">请选择</option>{#each root.entries as entry}<option>{entry}</option>{/each}</select></label>
        {#if data.script}
          <div class="row"><label class="check"><input type="radio" bind:group={data.original} value={true}/>原脚本</label><label class="check"><input type="radio" bind:group={data.original} value={false}/>面板接管</label></div>
          {#if !parsed||parsed.complex}<p class="warn">脚本包含无法直接接管的命令。使用面板时只运行下面选定的 Java 入口，请核对参数。</p>
          {:else}<p>已识别 {parsed.java||'系统 Java'} · {parsed.ram?parsed.ram+' MB':'脚本未指定内存'} · {parsed.entry}</p>{/if}
          {#if !data.original}<label>接管入口<select class="select" bind:value={data.entry}><option value="">请选择 JAR 或参数文件</option>{#each cores as core}<option>{core}</option>{/each}</select></label>{/if}
        {/if}
        {#if !preview.archive}
          <div class="row"><strong>导入方式</strong><Segments label="导入方式" options={[{value:'copy',label:'复制一份'},{value:'attach',label:'接管原路径'}]} value={attach?'attach':'copy'} change={v=>attach=v==='attach'}/></div>
          <small class="selectable">{attach?'直接修改原目录':'保留原件，复制自'} · {root.root?join(preview.folder,root.root):preview.folder}</small>
          <small>直接选择 JAR 或脚本也会读取其所在的整个目录。请确保这里仅放置本服文件。</small>
        {/if}
      </div>
    {/if}
  {:else if local}
    <label>已安装的实例或整合包<select class="select" disabled={busy} value={data.instance} onchange={e=>pickLocal(e.currentTarget.value)}><option value="">请选择实例</option>{#each $versions as v}<option value={v.name}>{v.name} · {v.game_version}</option>{/each}</select></label>
    {#if !$versions.length}<p>当前游戏目录没有可用实例。可在左侧新建或导入已有服务器。</p>{/if}
    {#if instance}
      <p>{data.mc} · {loaders[data.loader]} {data.loaderVersion}。仅复制选中内容，原实例保持不变。</p>
      <label>单人世界<select class="select" bind:value={world}><option value="">生成新世界</option>{#each instance.worlds as save}<option>{save}</option>{/each}</select></label>
      <label class="check"><input type="checkbox" bind:checked={copyConfig}/>复制配置与整合包脚本</label>
      {#if instance.mods.length}
        <details open><summary>复制 Mod · 已选 {data.mods.length} / {instance.mods.length}</summary>
          <p>仅客户端的 Mod 已排除。用途未知的 Mod 需要你自行确认。</p>
          <div class="scroll-list">{#each instance.mods as mod}<label class="check"><input type="checkbox" bind:group={data.mods} value={mod.name} disabled={mod.side==='client'}/>{mod.name} · {mod.side==='client'?'仅客户端':mod.side==='server'?'可用于服务端':'未知'}</label>{/each}</div>
        </details>
      {/if}
    {/if}
  {:else}
    <div class="fields">
      <label>正式版{#if manual}<input class="input" bind:value={data.mc} onchange={()=>refreshLoaders()}/>{:else}<select class="select" bind:value={data.mc} onchange={e=>{data.mc=e.currentTarget.value;void refreshLoaders();}}>{#each mcList as mc}<option>{mc}</option>{/each}</select>{/if}</label>
      <label>服务端类型<select class="select" bind:value={data.loader} onchange={e=>{data.loader=e.currentTarget.value;void refreshLoaders();}}>{#each Object.entries(loaders) as [id,name]}<option value={id}>{name}</option>{/each}</select></label>
      {#if data.loader!=='vanilla'}<label class="wide">加载器版本<select class="select" bind:value={data.loaderVersion}><option value="">{loading?'正在查询…':'请选择'}</option>{#each choices as item}<option value={item.version}>{item.version}{item.stable?'':' · 测试版'}</option>{/each}</select></label>{/if}
    </div>
  {/if}
  {#if network}<p class="warn">{network}</p>{/if}
  {#if !importing || (root && source===inspected)}
    <label>服务器名称<input class="input" bind:value={data.name}/></label>
    {#if !attach}
      <PathField label={importing && preview?.archive?'解压到空目录':'服务器目录'} bind:value={data.dir} start={lib.last} placeholder={'留空自动创建在 '+lib.home}/>
      {#if lib.last}<button class="btn btn-text" use:glassButton={'tinted'} onclick={()=>data.dir=join(lib.last,data.name)}>放到上次位置的同名子目录</button>{/if}
    {:else}<p class="warn">将直接接管 {preview?.folder}\{root?.root}</p>{/if}
    {#if importing}
      <div class="fields"><label>游戏版本<input class="input" placeholder="留空尝试从 JAR 识别" bind:value={data.mc}/></label><label>加载器<select class="select" bind:value={data.loader}>{#each Object.entries(loaders) as [id,title]}<option value={id}>{title}</option>{/each}</select></label></div>
      {#if data.original}<p>原脚本控制 Java 和内存。启动前会显示原文，确认后才执行。</p>
      {:else}
        <div class="fields"><label>内存 (MB)<input class="input" type="number" bind:value={data.ram}/></label></div>
        <PathField label="Java 路径" bind:value={data.java} extensions={['exe']} placeholder="留空自动匹配"/>
        <label>JVM 参数<input class="input" bind:value={data.jvm}/></label>
        <label>附加启动参数<input class="input" bind:value={data.args}/></label>
      {/if}
      <p>保留原有 server.properties。导入后可在「可视化配置」中更改。</p>
    {:else}
      <details><summary>自定义玩法与启动参数 · {values['server-port']} 端口 · {values['max-players']} 人 · {data.ram} MB</summary><div class="stack"><Settings bind:data bind:values compact/></div></details>
    {/if}
    <details><summary>备份与导出目录</summary><div class="stack"><PathField label="世界备份" bind:value={data.backup} placeholder="留空使用启动器数据目录"/><PathField label="导出目录" bind:value={data.export} placeholder="留空使用启动器数据目录"/></div></details>
    <div class="row end"><button class="btn btn-primary" use:glassButton={'tinted'} disabled={busy||loading||!data.name.trim()||(importing?!selection||(!data.original&&!data.entry):((local&&!instance)||(data.loader!=='vanilla'&&!data.loaderVersion)))} onclick={submit}>{importing?(preview?.archive?'解压并导入':'确认导入'):'创建服务器'}</button></div>
  {/if}
</div>
