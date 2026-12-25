<script lang="ts">
  import { slideSwitch } from '$lib/fluid-controls';
  import { open } from '@tauri-apps/plugin-dialog';
  import Modal from '$lib/components/Modal.svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  import { call, CMD } from '$lib/api';
  import { settings, currentAccount, hint } from '$lib/stores/app';
  import { refreshVersions } from '$lib/version-selection';
  import type { InstanceProfile, LocalVersion } from '$lib/types';

  let { target, disabled }: { target: LocalVersion; disabled?: boolean } = $props();
  const defaults: InstanceProfile = {
    description: '', category:'', favorite: false, hidden: false, memory_mb: null, fullscreen: null,
    java_path: '', jvm_args: '', game_args: '', server: '', width:null,height:null,window_title:'',login_mode:'',disable_mod_updates:false
  };
  let options = $state<InstanceProfile>({...defaults});
  let editing = $state(false);
  let saving = $state(false);
  let error = $state('');
  let alert = $state<HTMLParagraphElement>();
  $effect(() => {
    if (editing && error) alert?.scrollIntoView({ block: 'nearest', behavior: 'instant' });
  });
  const current = $derived(target.profile ?? defaults);
  const custom = $derived(current.memory_mb || current.java_path || current.jvm_args ||
    current.game_args || current.server || current.login_mode || current.width || current.height || current.window_title ||
    current.disable_mod_updates || current.fullscreen !== null);
  const preview = $derived(options.window_title?.trim().replace(/\{(name|version|user)\}/g, (_, key) => {
    if (key === 'name') return target.name;
    if (key === 'version') return target.game_version || target.name;
    return $currentAccount?.name || 'Player';
  }));

  function change() {
    if (saving || disabled) return;
    options = {...defaults, ...current};
    error = '';
    editing = true;
  }
  async function chooseJava() {
    try {
      const path = await open({title:'选择 Java', multiple:false, filters:[{name:'Java',extensions:['exe']}]});
      if (typeof path === 'string') options.java_path = path;
    } catch (e) { error = '选择 Java 失败：' + String(e); }
  }
  async function save(profile: InstanceProfile) {
    if (saving) return;
    saving = true;
    const version = target.name;
    const justHidden = profile.hidden && !current.hidden;
    try {
      const r = await call(CMD.saveInstanceProfile, {version,profile});
      if (r.code !== 200) {
        if (editing) error = r.msg;
        else hint('error',r.msg);
        return;
      }
      editing = false;
      await refreshVersions();
      if (justHidden) hint('success', '已从首页隐藏，可在版本选择中找回');
      else hint('success', version + ' 的设置已保存');
    } finally { saving = false; }
  }
</script>

<MyCard title="版本设置" subtitle={custom ? '此版本使用独立启动选项' : '跟随全局启动设置'}>
  <div class="options">
    <!-- Keep the modal trigger focusable while the list refreshes after a save. -->
    <button class="btn btn-secondary" onclick={change} disabled={disabled} aria-disabled={saving || undefined}>
      <NavIcon name="launchSettings" size={15}/>启动选项与描述
    </button>
    <button class="btn btn-secondary" aria-pressed={current.favorite} disabled={saving}
      onclick={() => save({...current, favorite: !current.favorite})}>
      <NavIcon name="star" size={16}/>{current.favorite ? '取消收藏' : '加入收藏夹'}
    </button>
    <button class="btn btn-secondary" aria-pressed={current.hidden} disabled={saving}
      onclick={() => save({...current, hidden: !current.hidden})}>{current.hidden ? '在首页显示' : '从首页隐藏'}</button>
  </div>
  {#if current.description}<p class="description">{current.description}</p>{/if}
</MyCard>

<Modal open={editing} title={'启动选项 · ' + target.name} width={576} onClose={() => editing = false}>
  <div class="fields">
    <label>版本描述<input class="input" bind:value={options.description} maxlength="128" placeholder="在版本名称下方显示" /></label>
    <label>版本分类
      <select class="select" bind:value={options.category}>
        <option value="">自动分类</option><option value="modded">可安装 Mod</option><option value="vanilla">常规版本</option>
        <option value="rare">不常用版本</option><option value="special">愚人节版本</option>
      </select>
    </label>
    <div class="pair">
      <label>最大内存（MB）
        <input class="input" type="number" min="512" max="131072" step="1"
          value={options.memory_mb ?? ''} placeholder={$settings?.auto_memory ? '跟随全局 · 自动分配' : '跟随全局 · ' + ($settings?.memory_mb ?? 4096)}
          oninput={(e) => options.memory_mb = e.currentTarget.value ? Number(e.currentTarget.value) : null}/>
      </label>
      <label>游戏窗口
        <select class="select" bind:value={options.fullscreen}>
          <option value={null}>跟随全局</option><option value={false}>窗口</option><option value={true}>全屏</option>
        </select>
      </label>
    </div>
    <div class="pair">
      <label>窗口宽度
        <input type="number" class="input" min="320" max="16384" value={options.width ?? ''}
          placeholder={'跟随全局 · ' + ($settings?.window_width || 854)}
          oninput={(e)=>options.width=e.currentTarget.value ? Number(e.currentTarget.value) : null}/>
      </label>
      <label>窗口高度
        <input type="number" class="input" min="240" max="16384" value={options.height ?? ''}
          placeholder={'跟随全局 · ' + ($settings?.window_height || 480)}
          oninput={(e)=>options.height=e.currentTarget.value ? Number(e.currentTarget.value) : null}/>
      </label>
    </div>
    <label for="instance-title">游戏窗口标题</label>
    <input id="instance-title" class="input" bind:value={options.window_title} maxlength="100"
      placeholder="留空保留游戏原标题" aria-describedby="instance-title-hint" />
    <div id="instance-title-hint" class="title-hint">
      {'可用 {name} 表示版本名，{version} 表示游戏版本，{user} 表示玩家名。'}
      {#if preview}<div>标题预览　{preview}</div>{/if}
    </div>
    <label for="instance-java">Java 路径</label>
    <div class="options">
      <input id="instance-java" class="input grow" bind:value={options.java_path} placeholder="跟随全局，匹配版本所需的 Java"/>
      <button class="btn btn-secondary" onclick={chooseJava}>浏览</button>
    </div>
    <label>自动进入服务器<input class="input" bind:value={options.server} placeholder="留空则进入主菜单" maxlength="255" /></label>
    <label>允许的登录方式
      <select class="select" bind:value={options.login_mode}>
        <option value="">正版或离线</option><option value="microsoft">仅微软正版</option><option value="offline">仅离线</option>
      </select>
    </label>
    <details>
      <summary>高级参数与 Mod 更新</summary>
      <label class="options"><input type="checkbox" role="switch" use:slideSwitch bind:checked={options.disable_mod_updates}/> 禁用此版本的 Mod 更新</label>
      <label>JVM 参数<input class="input" bind:value={options.jvm_args} placeholder="留空跟随全局，填写后替换全局附加参数"/></label>
      <label>游戏参数<input class="input" bind:value={options.game_args} placeholder="留空跟随全局，含空格的参数请加双引号"/></label>
    </details>
    {#if error}<p class="error" role="alert" bind:this={alert}>{error}</p>{/if}
  </div>
  {#snippet footer()}
    <button class="btn btn-text" onclick={() => {options = {...defaults,description:options.description,category:options.category,hidden:options.hidden,favorite:options.favorite};error='';}}>恢复全局设置</button>
    <div class="grow"></div>
    <button class="btn btn-secondary" onclick={() => editing = false}>取消</button>
    <button class="btn btn-primary" disabled={saving} onclick={() => save(options)}>保存设置</button>
  {/snippet}
</Modal>

<style>
  .options { display: flex; flex-wrap: wrap; align-items: center; gap: 9px; }
  .description, .error { margin: 10px 0 0; color: var(--muted); overflow-wrap: anywhere; }
  .error { color: var(--err); }
  .fields, label { display: grid; gap: var(--space-xs); min-width: 0; }
  .fields { gap: 7px; font-size: var(--fs-label); }
  .title-hint { color: var(--muted); font-size: var(--fs-caption); overflow-wrap: anywhere; }
  .pair { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  summary { min-height: 31px; cursor: pointer; color: var(--primary-dim); }
  details label { margin-top: 6px; }
</style>

