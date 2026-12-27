<script lang="ts">
  import { onMount } from 'svelte';
  import { hint } from '$lib/stores/hint';
  import { onEvent } from '$lib/api';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import Modal from '$lib/components/Modal.svelte';
  import { server, report, type Status } from './api';
  let open=$state(false), pending=$state(false), status=$state<Status>();
  let timer:ReturnType<typeof setTimeout>;
  const close=()=>{open=false;pending=false;clearTimeout(timer);};
  async function poll(){
    clearTimeout(timer);
    try{
      status=await server<Status>('status',{after:Number.MAX_SAFE_INTEGER});
      if(!open)return;
      if(!status.active&&!status.progress){const exit=pending;close();if(exit)await getCurrentWindow().close();return;}
      if(status.active?.force)pending=false;
      timer=setTimeout(poll,650);
    }catch(e){report(e);pending=false;}
  }
  async function stop(){
    if(!status?.active)return;
    try{await server(status.active.force?'force':'stop',{id:status.active.id});pending=true;await poll();}catch(e){report(e);}
  }
  onMount(()=>{
    const events=[onEvent('server-close-request',()=>{open=true;void poll();}),
      onEvent<{error:string}>('server-exit',e=>{if(!pending)hint(e.error?'error':'success',e.error||'服务器已停止');})];
    return ()=>{close();for(const event of events)void event.then(off=>off());};
  });
</script>
<Modal {open} title={status?.active?'服务器正在运行':'服务器任务进行中'} onClose={close} width={480}>
  <p>{status?.active?.force?'等待停服已超过 20 秒。强制结束进程可能丢失未保存的世界进度。':status?.active?.stopping?'正在等待服务器保存世界并退出…':status?.active?'关闭启动器会中断连接。可以最小化，让朋友继续游戏。':'请等待当前任务完成，或回到开服中心取消。'}</p>
  {#snippet footer()}
    <button class="btn btn-text" onclick={close}>取消</button>
    {#if status?.active}<button class="btn btn-danger" disabled={pending} onclick={stop}>{status.active.force?'强制结束并退出':'保存并停服退出'}</button>{/if}
    <button class="btn btn-primary" onclick={()=>{close();void getCurrentWindow().minimize();}}>最小化继续运行</button>
  {/snippet}
</Modal>
