<script lang="ts">
  import { onMount,tick } from 'svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import Modal from '$lib/components/Modal.svelte';
  import { glassButton } from '$lib/stores/glass';
  import { hint } from '$lib/stores/hint';
  import { CMD, fmtSize } from '$lib/api';
  import Create from './Create.svelte';
  import Editor from './Editor.svelte';
  import Files from './Files.svelte';
  import Settings from './Settings.svelte';
  import { browse,copy,defaults,delta,duration,loaders,report,request,reveal,server,type Library,type Server,type Script,type Status,type Properties,type Details } from './api';
  import './server.css';
  let {lan,enabled}:{lan:string;enabled:boolean}=$props();
  const categories:Record<string,string>={overview:'运行概览',console:'控制台',players:'玩家管理',settings:'可视化配置',config:'配置文件',mods:'Mod 管理',files:'备份与迁移',export:'导出服务器'};
  const actions:Record<string,string>={create:'新建服务器',instance:'从实例创建',import:'导入已有服'};
  let lib=$state<Library>(), selected=$state(''), tab=$state('create'), dropped=$state(''), dropNo=$state(0);
  let detail=$state<Details>(), draft=$state<Server>(), values=$state<Properties>({}), status=$state<Status>();
  let busy=$state(false), query=$state(''), filter=$state(''), command=$state(''), player=$state(''), lines=$state<string[]>([]), logBox=$state<HTMLElement>();
  let confirm=$state(''), eula=$state(false), approved=$state(false), script=$state<Script>(), restart=$state(''), failure=$state('');
  let room=$state<{dedicated:boolean;code?:string;peers:unknown[]}|null>(null);
  let pane=$state<HTMLElement>();
  let logHeight=$state(0), expanded=$state(false), height=$state(0), paneHeight=$state(0), paused=$state(false);
  const limit=$derived(Math.max(260,paneHeight*2));
  function resize(node:HTMLDivElement){
    let start=0, initial=0, next=0, frame=0;
    const clamp=(v:number)=>Math.round(Math.min(limit,Math.max(140,v)));
    const keyName='xml.server.console.'+selected;function store(){localStorage.setItem(keyName,String(height));}
    function down(e:PointerEvent){if(!e.isPrimary||e.button!==0)return;node.setPointerCapture(e.pointerId);start=e.clientY;initial=next=logBox?.offsetHeight||180;}
    function move(e:PointerEvent){if(!node.hasPointerCapture(e.pointerId))return;next=clamp(initial+e.clientY-start);if(!frame)frame=requestAnimationFrame(()=>{frame=0;height=next;});}
    function end(){cancelAnimationFrame(frame);frame=0;height=next;store();}
    function resetSize(){height=0;store();}
    function key(e:KeyboardEvent){if(e.key==='Home'){resetSize();return;}if(!['ArrowUp','ArrowDown'].includes(e.key))return;e.preventDefault();height=clamp((logBox?.offsetHeight||180)+(e.key==='ArrowUp'?-24:24));store();}
    node.onpointerdown=down;node.onpointermove=move;node.onlostpointercapture=end;node.ondblclick=resetSize;node.onkeydown=key;
    return {destroy(){cancelAnimationFrame(frame);}};
  }
  function bottom(){if(logBox)logBox.scrollTop=logBox.scrollHeight;paused=false;}
  function escape(e:KeyboardEvent){if(expanded&&e.key==='Escape'&&!e.isComposing&&!confirm&&!document.querySelector('[aria-modal=true]')){e.preventDefault();e.stopImmediatePropagation();expanded=false;}}
  const data=$derived(lib?.items.find(s=>s.id===selected));
  const active=$derived(status?.active?.id===selected?status.active:null);
  const port=$derived(active?.port||detail?.properties['server-port']||25565);
  const log=$derived(lines.filter(line=>line.toLowerCase().includes(filter.toLowerCase())).join('\n'));
  const peers=$derived([...new Set([...(active?.players??[]),...([...(detail?.ops??[]),...(detail?.bans??[]),...(detail?.whitelist??[])].map(p=>p.name))])]);
  const diff=$derived(delta(values,{...defaults,...detail?.properties}));
  const edits=$derived({...diff,...(draft&&data?Object.fromEntries(Object.entries(draft).filter(([key,v])=>JSON.stringify(v)!==JSON.stringify(data[key as keyof Server]))):{})});
  const addresses=$derived([['本机',`127.0.0.1:${port}`],['局域网',lan?`${lan}:${port}`:''],['公网',data?.publicAddress||'']]);
  let disposed=false, polling=false, last=0, cursor=0;
  async function run(task:()=>Promise<void>){
    if(busy)return;busy=true;failure='';
    const progressTimer=setTimeout(()=>void poll(),400);
    try{await task();}catch(e){report(e);failure=e instanceof Error?e.message:String(e);}finally{clearTimeout(progressTimer);busy=false;void poll();}
  }
  function navigate(next:string){expanded=false;paused=false;tab=next;if(next==='console')void tick().then(bottom);query='';failure='';if(pane)pane.scrollTop=0;}
  function reset(){draft=data?JSON.parse(JSON.stringify(data)):undefined;values={...defaults,...detail?.properties};}
  async function refresh(){
    lib=await server<Library>('list');
    if(!data)return;
    const result=await server<Details>('detail',{id:selected});
    detail=result;reset();
  }
  async function select(id:string){
    if(restart&&restart!==id){hint('info','请等待当前服务器重启完成');return;}
    selected=id;height=Number(localStorage.getItem('xml.server.console.'+id))||0;detail=undefined;draft=undefined;filter='';lines=[];command='';cursor=0;player='';navigate('overview');
    if(id){await refresh();if(detail){const item=detail as Details;lines=item.history;cursor=status?.id===id?status.seq:0;}}
    else navigate('create');
  }
  async function forget(){confirm='';await server('forget',{id:selected});await removed();}
  async function removed(){localStorage.removeItem('xml.server.console.'+selected);lib=await server<Library>('list');await select(lib.items[0]?.id||'');}
  async function created(item:Server){await select(item.id);hint('success','服务器已添加，确认配置后即可启动');}
  async function roomStatus(){room=await request(CMD.getGameRoom);}
  async function poll(){
    if(disposed||polling)return;polling=true;
    try{
      const current=selected;const snap=await server<Status>('status',{after:cursor,sample:!document.hidden});
      if(disposed||current!==selected)return;
      const was=!!active;status=snap;
      if(snap.id===current && snap.lines.length){
        const follow=!logBox||logBox.scrollTop+logBox.clientHeight>=logBox.scrollHeight-35;
        lines=[...lines,...snap.lines].slice(-1000);if(follow){await tick();if(logBox)logBox.scrollTop=logBox.scrollHeight;}
      }
      cursor=snap.seq;
      if((was||restart===current&&!!current)&&!snap.active && !busy){
        if(restart===current){restart='';void run(async()=>{await refresh();await prepareStart();});}
        else if(tab==='overview'||tab==='players')void run(refresh);
      }
      if(Date.now()-last>4000&&enabled){last=Date.now();await roomStatus();}
    }catch(e){if(!status)report(e);}finally{polling=false;}
  }
  function drop(e:Event){if(busy){hint('info','请等待当前操作完成');return;}
    dropped=(e as CustomEvent<string>).detail;dropNo++;navigate('import');}
  onMount(()=>{
    window.addEventListener('server-drop',drop);window.addEventListener('keydown',escape,true);
    void run(async()=>{lib=await server<Library>('list');await poll();await select(status?.active?.id||lib.items[0]?.id||'');});
    let timer:ReturnType<typeof setTimeout>;
    function schedule(){timer=setTimeout(async()=>{
      if(!document.hidden || busy || restart)await poll();
      if(!disposed)schedule();
    },busy?350:status?.active?900:3000);}
    schedule();
    return ()=>{disposed=true;clearTimeout(timer);window.removeEventListener('server-drop',drop);window.removeEventListener('keydown',escape,true);};
  });
  async function prepareStart(){
    if(!data||!detail)return;
    eula=false;approved=false;
    script=data.original?await server<Script>('script',{id:selected}):undefined;
    if(!detail.eula || (script&&!script.approved)){confirm='start';return;}
    await start();
  }
  async function start(){
    confirm='';lines=[];cursor=status?.seq??0;
    await server('start',{id:selected,eula,approve:approved?script?.hash:''});
    await refresh();navigate('console');
  }
  function stop(again=false){void run(async()=>{await server('stop',{id:selected});restart=again?selected:'';hint('info',again?'保存世界后重启…':'正在保存世界并停服…');});}
  function send(line:string){if(!line.trim())return;void run(async()=>{await server('send',{id:selected,line});command='';hint('success','指令已发送，执行结果见控制台');});}
  function save(){confirm='';void run(async()=>{await server('save',{id:selected,server:draft,properties:diff,hash:detail?.hash});await refresh();hint('success',active?'已保存，停服再启动后生效':'配置已保存');});}
  function invite(){void run(async()=>{if(room?.dedicated){await request(CMD.leaveGameRoom,{dedicated:true});room=null;}else room=await request(CMD.createGameRoom,{port:active?.port,assist:false,dedicated:true});});}
</script>
{#if lib}
  <div class="server-ui" class:expanded>
    <aside class="stack" aria-label="服务器导航">
      {#if lib.items.length}
        <label>我的服务器<select title={data?.name} class="select" value={selected} disabled={busy} onchange={e=>run(()=>select(e.currentTarget.value))}>
          {#each lib.items as item}<option value={item.id}>{item.id===status?.active?.id?'● ':''}{item.name}</option>{/each}
        </select></label>
        <div>{#each Object.entries(categories) as [key,label]}<button class="pcl-nav-item" class:active={tab===key} aria-current={tab===key?'page':undefined} disabled={busy} onclick={()=>navigate(key)}>{label}</button>{/each}</div>
      {/if}
      <div><small>添加服务器</small>
        {#each Object.entries(actions) as [key,label]}<button class="pcl-nav-item" class:active={tab===key} aria-current={tab===key?'page':undefined} disabled={busy} onclick={()=>{dropped='';navigate(key);}}>{label}</button>{/each}
      </div>
    </aside>
    <div class="server-pane stack" class:console={tab==='console'} data-glass-scroll bind:this={pane} bind:clientHeight={paneHeight}>
      {#if status?.progress}
        {@const job=status.progress}
        <div role="status" class="panel stack job"><div class="row"><span class="grow">{job.msg}</span><button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} onclick={()=>server('cancel').catch(report)}>取消任务</button></div>
          {#if job.total}<progress max={job.total} value={job.done}></progress><small>{fmtSize(job.done)} / {fmtSize(job.total)}</small>{/if}
        </div>
      {:else if busy}<div class="activity" role="status">处理中…</div>{/if}
      {#if failure}<div class="panel warn" role="alert">{failure}</div>{/if}
      {#if tab in actions}
        {#key tab+dropNo}<Create {lib} mode={tab} {dropped} {busy} {run} {created}/>{/key}
      {:else if data&&detail&&draft}
        {#key selected}
          {#if tab==='overview'||tab==='console'}
            <div class="panel stack">
              <div class="row">
                <div class="grow"><h2>{data.name}</h2><small>{data.original?'原脚本 · '+data.script:`${loaders[data.loader]||data.loader} ${data.mc} ${data.loaderVersion} · ${data.ram} MB`}</small></div>
                {#if active}
                  {#if active.force}<button class="btn btn-danger" onclick={()=>confirm='force'}>强制结束</button>
                  {:else}<button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} disabled={busy||active.stopping} onclick={()=>stop(true)}>重启</button>{/if}
                  <button class="btn btn-secondary" use:glassButton={'tinted'} disabled={busy||active.stopping} onclick={()=>stop()}>{active.stopping?'正在保存…':'保存并停服'}</button>
                {:else}
                  <button class="btn btn-primary" use:glassButton={'tinted'} disabled={busy||!!status?.active} onclick={()=>run(prepareStart)}>{status?.active?'另一个服运行中':'启动服务器'}</button>
                {/if}
              </div>
              {#if !expanded}<div class="metrics">
                <span><small>{active?.stopping?'停服中':active?.ready?'运行中':active?'进程已启动':'已停止'}</small>{duration(active?.seconds??0)}</span>
                <span><small>在线玩家</small>{active?.players.length??0} / {detail.properties['max-players']??20}</span>
                <span><small>内存</small>{active?fmtSize(active.memory):'—'}</span><span><small>CPU</small>{active?active.cpu.toFixed(1)+'%':'—'}</span>
              </div>
              {/if}{#if status?.id===selected&&status.error}<p class="warn">{status.error}</p>{/if}
              {#if tab==='overview'}<div class="row"><small class="grow selectable">{data.dir}</small><button class="btn btn-text" use:glassButton={'tinted'} onclick={()=>reveal(data.dir)}>打开目录</button></div>{/if}
            </div>
          {/if}
          {#if tab==='overview'}
            <div class="panel stack">
              <h2>连接地址</h2>
              <p>服务器独立运行，退出游戏后仍可联机。请在游戏的「多人游戏 → 直接连接」中粘贴地址。</p>
              {#each addresses as [label,address]}
                <div class="row"><small>{label}</small><span class="grow selectable">{address||'未设置'}</span>
                  {#if address}<button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} onclick={()=>copy(address)}>复制{label}地址</button>
                  {:else if label==='公网'}<button class="btn btn-text" use:glassButton={'tinted'} onclick={()=>navigate('settings')}>填写域名或地址</button>{/if}
                </div>
              {/each}
              <small>公网直连需要自行配置网络。XML 不会更改路由器或防火墙。</small>
              {#if room?.dedicated&&room.code&&active}
                <div class="row"><button class="btn btn-secondary" use:glassButton={'tinted'} onclick={()=>copy(room?.code||'')}>复制 XML 邀请码</button><button class="btn btn-text" use:glassButton={'tinted'} disabled={busy} onclick={invite}>关闭邀请，保持开服</button></div>
              {:else}<div class="row"><button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} disabled={!enabled||!active||!!room||busy||active.stopping} onclick={invite}>生成 XML 邀请码</button><small>{!enabled?'在启动设置中开启 P2P 后可用':room?'请先退出当前房间':'可选，朋友可通过 XML 加入'}</small></div>{/if}
            </div>
          {:else if tab==='console'}
            <div class="panel stack console-body" class:custom={height>0&&!expanded}>
              <div class="row"><span class="grow search-shell" use:glassButton={'tinted'}><input type="search" class="input server-search" placeholder="搜索最近 1000 行" aria-label="搜索控制台" bind:value={filter}/></span><button class="btn btn-text" use:glassButton={'tinted'} onclick={()=>copy(log)}>复制</button><button class="btn btn-text" use:glassButton={'tinted'} onclick={()=>{lines=[];paused=false;}}>清屏</button>
                <button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} aria-pressed={expanded} onclick={()=>{expanded=!expanded;if(pane)pane.scrollTop=0;}}>{expanded?'还原':'展开'}</button></div>
              <pre class="log" id="server-output" bind:offsetHeight={logHeight} style:height={height&&!expanded?Math.min(height,limit)+'px':undefined} onscroll={e=>{const box=e.currentTarget;paused=box.scrollTop+box.clientHeight<box.scrollHeight-35;}} bind:this={logBox}>{log||'暂无输出'}</pre>
              {#if !expanded}
                <!-- A resizable ARIA separator needs keyboard focus for ArrowUp, ArrowDown and Home. -->
                <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
                <div use:resize class="grip" role="separator" tabindex="0" aria-controls="server-output" aria-label="拖动调整控制台高度，双击恢复" aria-orientation="horizontal" aria-valuenow={Math.round(logHeight||150)} aria-valuemin="140" aria-valuemax={Math.round(limit)} title="上下拖动调整高度，双击恢复自适应"><span use:glassButton={'tinted'}></span></div>{/if}
              <form class="row" onsubmit={e=>{e.preventDefault();send(command);}}><input class="input grow" aria-label="服务器指令" placeholder="发送指令，例如 list" bind:value={command}/><button class="btn btn-secondary" use:glassButton={'tinted'} disabled={!active||busy||!command.trim()}>发送</button></form>
              <div class="row"><button class="btn btn-text" use:glassButton={'tinted'} disabled={!active||busy} onclick={()=>send('save-all flush')}>立即存档</button><button class="btn btn-text" use:glassButton={'tinted'} disabled={!active||busy} onclick={()=>send('list')}>查询玩家</button>{#if paused}<button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} onclick={bottom}>回到底部 ↓</button>{/if}</div>
            </div>
          {:else if tab==='players'}
            <div class="panel stack">
              <h2>玩家与权限</h2><p>选择一名玩家，或输入玩家名。执行结果在控制台查看。</p>
              <div class="row"><input class="input grow" bind:value={player} placeholder="玩家名" aria-label="玩家名"/><button class="btn btn-text" use:glassButton={'tinted'} onclick={()=>run(refresh)}>刷新名单</button></div>
              <div class="row">{#each [['kick','踢出'],['ban','封禁'],['pardon','解禁'],['op','授予 OP'],['deop','撤销 OP'],['whitelist add','加入白名单'],['whitelist remove','移出白名单']] as [cmd,label]}
                <button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} disabled={busy||!active||!/^\w{1,16}$/.test(player)} onclick={()=>send(cmd+' '+player)}>{label}</button>
              {/each}</div>
              {#each peers as name}<button class="pcl-nav-item" class:active={player===name} onclick={()=>player=name}>{name} {active?.players.includes(name)?' · 在线':''}{detail.ops.some(o=>o.name===name)?' · OP':''}{detail.bans.some(o=>o.name===name)?' · 已封禁':''}{detail.whitelist.some(o=>o.name===name)?' · 白名单':''}</button>{:else}<small>暂无玩家记录</small>{/each}
              <h3>世界规则</h3><div class="row">{#each ['开启','关闭'] as state,i}<button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} disabled={!active||busy} onclick={()=>send('gamerule keepInventory '+(i===0))}>{state}死亡不掉落</button>{/each}</div>
            </div>
          {:else if tab==='settings'}
            <div class="panel stack">
              <div class="row sticky-edit"><h2>可视化配置</h2><button class="btn btn-primary" use:glassButton={'tinted'} disabled={busy||!Object.keys(edits).length} onclick={()=>confirm='save'}>预览并保存</button></div>
              <p>运行中保存的配置在重启后生效。游戏规则可在「玩家管理」中即时调整。</p>
              <div class="row"><input class="input grow" type="search" aria-label="搜索设置" placeholder="搜索设置，例如视距、Java" bind:value={query}/>
                <button class="btn btn-text" use:glassButton={'tinted'} onclick={reset}>撤销编辑</button><button class="btn btn-text" use:glassButton={'tinted'} onclick={()=>values={...defaults}}>恢复玩法默认值</button></div>
              <button class="btn btn-secondary btn-sm" use:glassButton={'tinted'} disabled={busy} onclick={async()=>{const path=await browse('选择 64×64 服务器图标',['png']);if(path)void run(async()=>{await server('icon',{id:selected,path});hint('success','图标已保存，重启后生效');});}}>更换服务器图标 · 64×64 PNG</button>
              <Settings bind:data={draft} bind:values entries={detail.entries} {query}/>

            </div>
          {:else if tab==='config'}
            <Editor id={selected} files={detail.files} {refresh}/>
          {:else}
            {#key tab}<Files {data} {detail} {refresh} {run} {busy} running={!!active} {tab} {forget} {removed}/>{/key}
          {/if}
        {/key}
      {:else if !busy}<button class="btn btn-secondary" use:glassButton={'tinted'} onclick={()=>run(refresh)}>重试加载</button>{/if}
    </div>
  </div>
{:else}<p>{failure||'读取服务器列表…'}</p>{/if}
<Modal open={!!confirm} title={confirm==='start'?'确认启动服务器':confirm==='force'?'强制结束进程':'确认配置更改'} width={570} onClose={()=>confirm=''}>
  {#if confirm==='start'}
    {#if !detail?.eula}<p>启动前需本人同意 Minecraft 最终用户许可协议。</p><button class="btn btn-text" use:glassButton={'tinted'} onclick={()=>openUrl('https://www.minecraft.net/eula').catch(report)}>阅读 Minecraft EULA</button><label class="consent"><input type="checkbox" bind:checked={eula}/>我已阅读并同意 Minecraft EULA</label>{/if}
    {#if script&&!script.approved}<p>{data?.script} · {script.codec}。脚本将以你的权限执行，请核对完整内容和它调用的文件。</p><pre class="preview">{script.source}</pre><label class="consent"><input type="checkbox" bind:checked={approved}/>我已检查并信任这个脚本</label>{/if}
  {:else if confirm==='force'}<p>服务器没有正常退出。强制结束可能损坏未保存的世界进度。</p>
  {:else if confirm==='save'}<p>配置文件会先备份，重启服务器后生效。</p><pre class="preview">{Object.entries(edits).map(([k,v])=>`${k}   ${detail?.properties[k]??data?.[k as keyof Server]??defaults[k]??'—'} → ${v}`).join('\n')}</pre>{/if}
  {#snippet footer()}<button class="btn btn-secondary" use:glassButton={'tinted'} onclick={()=>confirm=''}>取消</button>
    {#if confirm==='start'}<button class="btn btn-primary" use:glassButton={'tinted'} disabled={busy||(!detail?.eula&&!eula)||(!!script&&!script.approved&&!approved)} onclick={()=>run(start)}>确认启动</button>
    {:else if confirm==='force'}<button class="btn btn-danger" onclick={()=>{confirm='';restart='';void run(()=>server('force',{id:selected}));}}>强制结束</button>
    {:else}<button class="btn btn-primary" use:glassButton={'tinted'} onclick={save}>保存更改</button>{/if}
  {/snippet}
</Modal>
<style>
  .consent{display:flex;gap:var(--space-sm);align-items:center;padding-block:var(--space-sm)}
  .preview{white-space:pre-wrap;overflow:auto;max-height:32vh;user-select:text;overflow-wrap:anywhere;font:var(--fs-label)/1.6 Consolas,monospace;background:var(--bg-deep);padding:var(--space-sm);border-radius:var(--radius-sm)}
</style>
