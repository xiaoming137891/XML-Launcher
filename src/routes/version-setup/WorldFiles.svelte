<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { open } from '@tauri-apps/plugin-dialog';
  import { goto } from '$app/navigation';
  import { call,CMD } from '$lib/api';
  import { hint } from '$lib/stores/app';
  import Modal from '$lib/components/Modal.svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  let {version,disabled=false,pendingFile='',onDone}:{
    version:string;disabled?:boolean;pendingFile?:string;onDone?:()=>void;
  } = $props();
  let worlds=$state<string[]>([]);
  let selected=$state('');
  let active=$state(false);
  let busy=$state(false);
  let failed=$state('');

  $effect(()=>{
    const name=version;
    const file=pendingFile;
    let valid=true;
    worlds=[]; selected=''; failed=''; active=!!file;
    void call<string[]>(CMD.listWorlds,{version:name}).then(r=>{
      if (!valid) return;
      if (r.code===200 && r.data) {
        worlds=r.data;
        if (worlds.length===1) selected=worlds[0];
      } else failed=r.msg;
    });
    return ()=>{valid=false;};
  });

  function close(){active=false;onDone?.();}
  async function install(){
    if (busy || !selected) return;
    busy=true;
    const target=version;
    const world=selected;
    try{
      const path=pendingFile || await open({title:'选择数据包',multiple:false,filters:[{name:'数据包',extensions:['zip']}]});
      if(typeof path!=='string') return;
      const r=await call<string>(CMD.importDataPack,{version:target,world,path});
      if(r.code===200){hint('success','已导入到 '+ world + '/datapacks：'+r.data);close();}
      else failed=r.msg;
    } catch(e) {failed=String(e);}
    finally {busy=false;}
  }
</script>

{#if !pendingFile}
  <MyCard title="存档与数据包" subtitle={worlds.length ? '此版本共有 ' + worlds.length + ' 个本地存档' : '创建存档后可直接安装数据包'}>
    <div class="line">
      <button use:glassButton class="btn btn-secondary" onclick={()=>{active=true;failed='';}} disabled={disabled || !worlds.length}>导入数据包</button>
      <button use:glassButton class="btn btn-secondary" onclick={()=>goto('/download?tab=datapack')}>下载数据包</button>
    </div>
  </MyCard>
{/if}
<Modal open={active} title="安装数据包" onClose={close} width={450}>
  <label for="target-save">保存到 {version} 的存档</label>
  <select class="select" id="target-save" bind:value={selected} disabled={busy}>
    <option value="">{worlds.length?'请选择存档':'此版本暂无存档'}</option>
    {#each worlds as world}<option value={world}>{world}</option>{/each}
  </select>
  {#if failed}<p role="alert">{failed}</p>{/if}
  {#snippet footer()}
    <button use:glassButton class="btn btn-secondary" onclick={close}>取消</button>
    <button use:glassButton={'tinted'} class="btn btn-primary" onclick={install} disabled={busy || disabled || !selected}>{pendingFile?'安装数据包':'选择文件并安装'}</button>
  {/snippet}
</Modal>

<style>
  .line{display:flex;gap:var(--space-sm);flex-wrap:wrap}
  select{width:100%;margin-top:var(--space-sm)}
  p{color:var(--err)}
</style>
