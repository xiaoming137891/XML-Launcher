<script lang="ts">
  import { loaders,defaults,type Properties,type Server } from './api';
  import PathField from './PathField.svelte';
  let { data=$bindable(), values=$bindable(), entries=[], compact=false, query='' }: {data:Server;values:Properties;entries?:string[];compact?:boolean;query?:string}=$props();
  type Field = [string,string,string,(number|Record<string,string>)?,number?];
  const fields: [string,Field[]][]=[
    ['基本设置',[
      ['motd','服务器描述','在多人游戏列表中显示'],['server-port','端口','范围 1 至 65535',1,65535],['max-players','人数上限','可同时在线的人数',1,100000],['online-mode','正版验证','关闭后无法验证玩家身份，建议开启'],['white-list','白名单','仅允许名单中的玩家加入']]],
    ['玩法',[
      ['gamemode','默认模式','新玩家加入后的游戏模式',{survival:'生存',creative:'创造',adventure:'冒险',spectator:'旁观'}],
      ['difficulty','难度','世界的默认难度',{peaceful:'和平',easy:'简单',normal:'普通',hard:'困难'}],['hardcore','极限模式','死亡后只能旁观'],['pvp','玩家对战','允许玩家相互攻击'],['allow-flight','允许飞行','允许模组提供的飞行能力'],['enable-command-block','命令方块','允许世界内的命令方块运行'],['spawn-protection','出生点保护','出生点附近的保护半径，0 为关闭',0,100000]]],
    ['世界',[
      ['level-name','世界目录','修改后加载另一个目录，原存档保留'],['level-seed','世界种子','留空随机，仅生成世界时生效'],['level-type','世界类型','仅对新世界生效',{'minecraft:normal':'普通','minecraft:flat':'超平坦','minecraft:large_biomes':'大型生物群系','minecraft:amplified':'放大化','minecraft:single_biome_surface':'单一生物群系'}],['generate-structures','生成结构','村庄、要塞等天然建筑'],['view-distance','视距','发送给每位玩家的区块半径',2,32],['simulation-distance','模拟距离','减小可降低服务器负载',2,32]]]
  ];
  const matches=(text:string)=>text.toLowerCase().includes(query.trim().toLowerCase());
  const visible=$derived(fields.map(([title,list])=>({title,list:list.filter(field=>matches(title+' '+field.slice(0,3).join(' ')))})).filter(g=>g.list.length));
  const scripts=$derived(entries.filter(x=>/\.(bat|cmd)$/i.test(x)));
  const cores=$derived(entries.filter(x=>/\.(jar|txt)$/i.test(x)));
  let gc=$derived(data.jvm.match(/-XX:\+Use(G1|Z|Parallel)GC/)?.[1]??'');
  function setGC(value:string){data.jvm=(data.jvm.replace(/-XX:\+Use(G1|Z|Parallel)GC/g,'').trim()+(value?' -XX:+Use'+value+'GC':'')).trim();}
</script>
{#if !compact && matches('服务器名称 端口 公网 地址 域名 连接')}
  <div class="fields">
    <label>服务器名称<input class="input" bind:value={data.name}/></label>
    <label>公网地址或域名<input class="input" bind:value={data.publicAddress} placeholder="选填，含端口"/></label>
  </div>
{/if}
{#each visible as group (group.title)}
  <h3>{group.title}</h3>
  <div class="fields">
    {#each group.list as [key,label,help,kind,max] (key)}
      {#if typeof defaults[key]==='boolean'}
        <label class="check"><input type="checkbox" checked={String(values[key])==='true'} onchange={e=>values[key]=e.currentTarget.checked}/><span>{label}<small>{help}</small></span></label>
      {:else if typeof kind==='object'}
        <label>{label}<select class="select" value={String(values[key])} onchange={e=>values[key]=e.currentTarget.value}>
          {#if !(String(values[key]) in kind)}<option value={String(values[key])}>{values[key]}</option>{/if}
          {#each Object.entries(kind) as [value,caption]}<option {value}>{caption}</option>{/each}
        </select><small>{help}</small></label>
      {:else if typeof kind==='number'}
        <label>{label}<input class="input" type="number" min={kind} {max} value={Number(values[key])} oninput={e=>values[key]=e.currentTarget.value}/><small>{help}</small></label>
      {:else}
        <label>{label}<input class="input" value={String(values[key]??'')} oninput={e=>values[key]=e.currentTarget.value}/><small>{help}</small></label>
      {/if}
    {/each}
  </div>
{/each}
{#if !compact && matches('游戏版本 加载器 Mod 运行环境')}
  <div class="fields"><label>游戏版本<input class="input" bind:value={data.mc} placeholder="例如 1.21.1"/></label><label>加载器<select class="select" bind:value={data.loader}>{#each Object.entries(loaders) as [id,title]}<option value={id}>{title}</option>{/each}</select></label></div>
  <small>用于选择 Java 和匹配 Mod，修改这里不会安装或更换服务端。</small>
{/if}
{#if matches('运行环境 脚本 Java BAT CMD 启动 参数 内存 JVM GC JAR 入口')}
  <h3>运行环境</h3>
  {#if scripts.length}
    <div class="fields">
      <label>启动方式<select class="select" bind:value={data.original}><option value={false}>面板接管</option><option value={true}>原脚本</option></select></label>
      {#if data.original}<label>启动脚本<select class="select" bind:value={data.script}><option value="">请选择</option>{#each scripts as script}<option>{script}</option>{/each}</select></label>{/if}
    </div>
  {/if}
  {#if data.original}
    <p>Java、内存和运行参数由脚本控制。首次启动或文件发生变化时会再次确认原文。</p>
  {:else}
    {#if !compact}<label>服务端 JAR 或启动参数文件<select class="select" bind:value={data.entry}><option value="">请选择启动入口</option>{#each cores as core}<option>{core}</option>{/each}</select></label>{/if}
    <PathField label="Java 路径" bind:value={data.java} extensions={['exe']} placeholder="自动匹配并下载" />
    <div class="fields">

      <label>最大内存 · {data.ram} MB<input type="range" min="512" max={Math.max(16384,data.ram||0)} step="256" bind:value={data.ram}/></label>
      <label>自定义内存 (MB)<input class="input" type="number" min="512" max="131072" bind:value={data.ram}/></label>
      <label>垃圾收集器<select class="select" value={gc} onchange={e=>setGC(e.currentTarget.value)}><option value="">使用 Java 默认值</option><option value="G1">G1</option><option value="Z">ZGC</option><option value="Parallel">Parallel</option></select></label>
      <label>JVM 参数<input class="input" bind:value={data.jvm} placeholder="例如 -Xms1G"/></label>
      <label class="wide">附加启动参数<input class="input" bind:value={data.args} placeholder="自动添加 nogui，不用重复填写"/></label>
    </div>
  {/if}
{/if}
{#if !compact && matches('路径 备份 导出 存储')}
  <h3>文件位置</h3>
  <PathField label="世界备份目录" bind:value={data.backup} show/>
  <PathField label="导出目录" bind:value={data.export} show/>
  <small>备份按服务器编号分开存放。更改位置不会移动历史文件。</small>
{/if}
