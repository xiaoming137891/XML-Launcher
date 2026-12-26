<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { goto } from '$app/navigation';
  import { onMount } from 'svelte';
  import NavIcon from '$lib/components/NavIcon.svelte';
  import MyCard from '$lib/components/MyCard.svelte';
  import { currentVersion } from '$lib/stores/app';

  const topics = [
    ['第一次玩，怎么安装游戏？','打开下载页，选择原版游戏和版本号。需要 Mod 时选择与 Mod 匹配的 Fabric、Forge、NeoForge 或 Quilt。安装完成后回到启动页，选择账号并启动。','下载游戏','/download'],
    ['怎样下载或导入整合包？','从 Modrinth 或 CurseForge 搜索整合包，进入详情，先选 Minecraft 版本，再选文件。仅下载会保留原始压缩包。安装整合包会创建独立版本。已有 .mrpack 或 .zip 可以直接拖到窗口。','下载整合包','/download?tab=modpack'],
    ['怎样导入现成的游戏客户端？','拖入含一个游戏实例的 ZIP，保留 versions/版本名/版本名.json 目录结构。也可以导入内含 modpack.zip 或 modpack.mrpack 的外层包。游戏本体和加载器会重新获取。只导入你信任的 Mod，原包请保留。','导入整合包','/download?tab=modpack'],
    ['怎样更换加载器？','在版本设置的高级管理中选择「更换加载器」。XML 会新建独立副本，保留原版本。跨加载器时请先装好兼容的 Mod 再打开存档。','版本设置','/version-setup'],
    ['启动卡住了，如何取消？','返回启动页查看当前步骤和文件进度。在游戏进程创建前可点「取消启动」。下一次启动时会重新检查已有文件。','查看启动进度','/'],
    ['怎样设置限速、常用目录和简体中文？','在启动设置中为游戏目录命名并加入常用。下载限速和并发文件数填 0 可恢复默认值。首次启动使用简体中文只对没有游戏设置的版本生效。改好后点「保存启动设置」。','启动设置','/settings?tab=launch'],
    ['隐藏导航后如何恢复？','进入个性化中的「主页和导航」，打开要恢复的入口并保存。还可以在这里编辑本地公告或指定在线文本地址。','个性化','/settings?tab=ui'],
    ['找不到已安装的版本','打开版本选择，检查已隐藏分组。还可以到设置的启动页切换 .minecraft 目录。目录应当直接包含 versions 文件夹。','查看所有版本','/version-manage'],
    ['下载中断或校验失败','在右下角展开下载任务，查看失败的文件。切换下载源后重试。若整合包缺少必需的依赖，请改选作者发布的其他版本。已有游戏可在版本设置中补全文件。','检查下载源','/settings?tab=launch'],
    ['Java 不匹配或内存不足','先让启动器自动匹配 Java。大型整合包可在版本设置中提高最大内存，给 Windows 和其他程序留出空间。指定 Java 时要选对应版本的 java.exe。','管理 Java','/settings?tab=java'],
    ['怎样找到导致崩溃的 Mod？','先备份存档，打开崩溃报告，查找报错的 Mod 名称或缺少的依赖。也可以复制版本，再分批禁用最近安装的 Mod，逐步缩小范围。','查看日志','/logs'],
    ['怎样更新、停用或恢复 Mod？','在版本设置的 Mod 管理中检查更新，或通过多选批量启用和禁用。更新和移除会保留旧文件，可在当前页面撤销。离开后仍可在版本目录的 xml-backups 文件夹中找回。','管理 Mod','/version-setup?tab=mods'],
    ['导入光影、资源包或数据包','把 ZIP 拖到窗口。资源包和光影会进入当前版本的相应文件夹。数据包需要选择一个已有存档。部分光影还需要安装 Iris 等支持组件。','管理版本文件','/version-setup'],
    ['如何为版本导出启动脚本？','在版本设置的快捷方式中导出 .cmd。双击后由本机 XML 使用当前账号和版本配置启动。移动程序、修改版本名或更换游戏目录后需要重新导出。','版本设置','/version-setup'],
    ['怎么和朋友联机？','双方使用相同的游戏版本和 Mod。房主用 XML 启动游戏，对局域网开放世界，在创建房间页填入端口，把邀请码私发给朋友。朋友加入后复制本机地址到游戏的直接连接。同一局域网也可扫描房间。','打开联机','/multiplayer'],
    ['怎样检查启动器更新？','在设置的更新页检查新版本。下载后验证通过才能安装。先退出游戏，再安装并重启。升级只替换启动器程序，原有游戏目录和配置保留。','检查启动器更新','/settings?tab=update'],
    ['如何只用键盘操作？','按 Tab 或 Shift + Tab 移动焦点，方向键切换导航项。用 Enter 或空格激活控件。按 Esc 关闭弹窗或返回上一层。F1 可随时打开帮助，Ctrl + F 定位当前页搜索框。','返回启动页','/']
  ];
  let query = $state('');
  let search:HTMLInputElement;
  const matches = $derived(topics.filter(item => item.join(' ').toLowerCase().includes(query.trim().toLowerCase())));
  onMount(()=>search?.focus({preventScroll:true}));
</script>

<section class="pcl-pane" aria-label="使用帮助">
  <header>
    <h1>使用帮助</h1>
    <label>
      <NavIcon name="search" size={17}/>
      <input class="input" aria-label="搜索帮助" type="search" placeholder="搜索问题或功能" bind:this={search} bind:value={query}/>
    </label>
  </header>
  {#each matches as item (item[0])}
    <MyCard title={item[0]} collapsible collapsed={!query.trim()}>
      <p>{item[1]}</p>
      <button class="btn btn-text" onclick={()=>goto(item[3].startsWith('/version-setup') && !$currentVersion ? '/version-manage' : item[3])}>
        {item[3].startsWith('/version-setup') && !$currentVersion ? '先选择游戏版本' : item[2]}<NavIcon name="chevron" size={13}/>
      </button>
    </MyCard>
  {:else}
    <MyCard title="没有找到相关问题">
      <button use:glassButton class="btn btn-secondary" onclick={()=>{query=''; search.focus();}}>查看全部帮助</button>
    </MyCard>
  {/each}
</section>

<style>
  header {display:flex;gap:var(--space-md);align-items:center;justify-content:space-between;flex-wrap:wrap;}
  h1 {font-size:var(--fs-title);line-height:var(--lh-title);letter-spacing:var(--tracking-title);margin:0;}
  label {display:flex;align-items:center;position:relative;min-width:0;max-width:100%;color:var(--muted);}
  label :global(svg){position:absolute;left:10px;pointer-events:none;}
  input {width:min(320px, 100%); padding-left:36px;}
  p {margin:0 0 var(--space-sm);user-select:text;color:var(--muted);line-height:var(--lh-body);}
</style>
