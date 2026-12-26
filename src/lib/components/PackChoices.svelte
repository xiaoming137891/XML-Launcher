<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import Modal from './Modal.svelte';
  import { packChoices, resolveChoices } from '$lib/modpacks';

  function chooseAll(value: boolean) {
    if (!$packChoices) return;
    $packChoices.items = $packChoices.items.map(item => ({ ...item, selected: value }));
  }
</script>

<Modal open={!!$packChoices} title={$packChoices?.local ? '导入整合包' : '选择可选文件'} width={540}
    onClose={() => resolveChoices(null)}>
  {#if $packChoices}
    <div class="fields">
      <p>{$packChoices.meta}</p>
      {#if $packChoices.local}
        <label>安装后的版本名称
          <input class="input" bind:value={$packChoices.name} maxlength="80" placeholder="使用整合包名称" />
        </label>
        <label class="option"><input type="checkbox" bind:checked={$packChoices.deferAssets} />首次启动时再补齐游戏资源</label>
        <p>重名时自动加序号。只导入你信任的来源，游戏启动时会加载包内的 Mod。</p>
      {/if}
      {#if $packChoices.items.length}
        <div class="row gap-8">
          <strong>可选文件（{$packChoices.items.filter(i => i.selected).length} / {$packChoices.items.length}）</strong>
          <div class="grow"></div>
          <button class="btn btn-text" onclick={() => chooseAll(true)}>全选</button>
          <button class="btn btn-text" onclick={() => chooseAll(false)}>清空</button>
        </div>
        <p>必需文件会自动安装。以下选项只影响本次安装。</p>
        {#each $packChoices.items as item}
          <label class="option"><input type="checkbox" bind:checked={item.selected}/>{item.name}</label>
        {/each}
      {/if}
    </div>
  {/if}
  {#snippet footer()}
    <button use:glassButton class="btn btn-secondary" onclick={() => resolveChoices(null)}>取消</button>
    <button use:glassButton={'tinted'} class="btn btn-primary" onclick={() => resolveChoices($packChoices)}>开始安装</button>
  {/snippet}
</Modal>

<style>
  .fields, label { display: grid; gap: var(--space-sm); }
  p { margin: 0; color: var(--muted); font-size: var(--fs-label); }
  .option { display: flex; align-items: center; cursor: pointer; min-height: 32px; }
  input[type="checkbox"] { width: 19px; height: 19px; flex: none; }
  .row { flex-wrap: wrap; }
</style>
