<script lang="ts">
  import { glassButton } from '$lib/stores/glass';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import MyCard from '$lib/components/MyCard.svelte';
  import { call, CMD } from '$lib/api';
  import { hint } from '$lib/stores/app';
  import { APP_ATTRIBUTION, APP_NAME, APP_VERSION } from '$lib/version';

  import kitLicense from '../components/liquid-glass/LICENSE?raw';
  import dependencyLicenses from './ui-licenses.txt?raw';

  const CHANGELOG = [
    {
      version: '0.7.0',
      items: [
        '在「设置 → 个性化 → UI 排版」中，拖动账号、启动区和版本列表，分别调整位置和大小。',
        '纯色与磨砂模板已合并。开启液态玻璃后，常用小按钮和选中版本的操作栏也会显示折射效果。',
        '原版游戏和 Mod 默认显示全部正式版。可展开预览版，或显示 Mod 测试文件，下载时单独选择匹配的实例。',
        '整合包支持 Modrinth、Prism／MultiMC 和通用客户端 ZIP 导出，可自定包名、文件名和保存位置。',
        '版本隔离默认开启。关闭后将使用共享游戏目录，已有文件留在原处。',
        '本地皮肤支持自动识别手臂、保留原始外层和立体外层预览。关闭投影预览时释放已解码的贴图。'
      ]
    },
    {
      version: '0.6.3',
      items: [
        '游戏下载支持自动测速选源、持续低速切换和自适应并发。可在「设置 → 启动」中指定下载源与并发上限。',
        '右下角的下载任务合计内置下载器与 aria2 的速度。已知文件大小时按字节显示进度和预计剩余时间。',
        '断点续传会检查返回的字节范围。取消下载时会停止本批次的 aria2 进程。'
      ]
    },
    {
      version: '0.6.0',
      items: [
        '首页可直接下载或导入整合包。支持 Modrinth 和 CurseForge 原包另存、按游戏版本选文件、安装成独立版本及导出。',
        '新增版本收藏、隐藏、复制和独立启动选项。支持 Mod 多选、更新与撤销，以及资源包、光影和数据包导入。',
        '导航和设置开关可拖动，弹窗可下拉关闭。浮动控件适配浅色、深色、减少动态、减少透明度和高对比度。',
        '下载面板支持暂停、恢复和取消当前批次。按 F1 打开使用帮助。'
      ]
    },
    {
      version: '0.5.2',
      items: [
        '联机首页显示当前游戏版本，创建房间、加入房间和文件传输放在一起。',
        '改善联机页的键盘操作、文字对比度和大字号布局，区分未扫描、未发现房间和扫描失败。'
      ]
    },
    {
      version: '0.5.1',
      items: [
        '联机页移除了公共服务器列表，保留创建房间、加入房间和 P2P 文件传输。'
      ]
    },
    {
      version: '0.5.0',
      items: [
        '统一使用 XML.exe，启动后即可进入主页。',
        '更新设置支持 HTTPS 镜像，连接失败时自动切换到 GitHub。',
        '发布更新时自动读取所选程序的版本号。'
      ]
    },
    {
      version: '0.4.0',
      items: [
        '启动器更名为 XML，换用像素头像图标，并在关于页标明改编来源。',
        '启动器改用 GitHub Releases 发布更新。'
      ]
    },
    {
      version: '0.3.1',
      items: [
        '重做资源详情页：整合包、Mod、资源包与光影统一使用项目头部、游戏版本筛选和按 MC 版本折叠的下载列表。',
        '下载列表显示正式版/测试版/早期测试版标记、加载器、文件名、下载次数、更新时间和文件大小。',
        '启动页与版本管理改为分组版本列表，支持折叠“可安装 Mod / 常规版本”。',
        '新增 Fabric、Forge、NeoForge、Quilt 标志图标；原版显示草方块，并支持为任意版本更换自定义图标。',
        '修复整合包文件损坏重试、CurseForge 版本号混入加载器、详情请求竞态和启动版本选择未保存等问题。',
        '删除/重命名会检查并同步依赖版本，避免破坏继承关系；运行中的版本禁止删除或重命名。',
        '修复根文件下载失败误报成功、加载器/整合包检查完整性失败、安装期间切换选择导致目标错乱。',
        '依赖确认和覆盖确认绑定到原安装项目；CurseForge 指定文件失败不再静默换成最新文件。',
        '修复强制终止后立即重开的状态竞态、日志页误改启动版本、Mod 列表请求竞态和 .JAR 拖入。',
        '版本号、窗口标题、关于页与更新日志统一为 0.3.1。'
      ]
    },
    {
      version: '0.3.0',
      items: [
        '移除未使用的本地推理功能及其设置页、前端面板与后端命令。',
        '设置 → 启动新增 GPU 渲染：可选自动 / 独立显卡 / 集成显卡，并显示检测到的显卡型号与类型。',
        '启动器通过 WebView2 参数整体选择 GPU，投影 3D 预览按偏好申请高性能或低功耗 WebGL 上下文。',
        '切换显卡后重启启动器完全生效；其他模块与用户数据保持不变。',
        '版本号、窗口标题、关于页与更新日志统一为 0.3.0。'
      ]
    },
    {
      version: '0.2.5',
      items: [
        '投影扫描改为递归读取全部子文件夹，保留文件夹层级并支持展开/折叠。',
        '支持 .litematic / .schem / .schematic / .schematica / .nbt 五种投影格式。',
        '新增投影 3D 预览：实体/线框、拖拽旋转、滚轮缩放、选区高亮与方块点选。',
        '投影解析在后台线程执行，大投影按非空气方块抽样并分帧构建，避免细结构丢失和界面卡顿。',
        '皮肤库读取官方默认皮肤并生成 3D 全身缩略图，支持 使用 / 复制 / 细纤皮肤。',
        '当前皮肤大预览改为官方启动器风格的正视视角，默认关闭自动旋转。'
      ]
    },
    {
      version: '0.2.0',
      items: [
        '新增皮肤页：Three.js 3D 双层皮肤/披风预览、本地皮肤库与账号绑定。',
        '账号头像改为当前皮肤头部裁剪，离线与正版账号不再显示字母占位。',
        '自定义 UI 支持纯色/图片背景、文字样式、导航与小 UI 配色。',
        'aria2 下载加速、Forge 下载地址修复、P2P 更新文件夹发布。'
      ]
    }
  ];

  function visitAuthor() {
    openUrl('https://meloong.com/afd/a/LTCat').catch(() => hint('error', '无法打开赞助页面，请检查默认浏览器设置。'));
  }

  async function openDir(kind: 'data' | 'game') {
    const r =
      kind === 'data'
        ? await call<string>(CMD.getLauncherDir)
        : await call<string>(CMD.getGameDir);
    if (r.code !== 200 || !r.data) {
      hint('error', r.msg || '读取目录失败');
      return;
    }
    const o = await call(CMD.openPath, { path: r.data });
    if (o.code !== 200) hint('error', o.msg);
  }
</script>

<MyCard title="原作者与改编声明">
  <div class="about-head">
    <img width="46" height="46" src="/pcl/Heads/LTCat.jpg" alt="" />
    <div class="about-info">
      <div class="app-name">龙腾猫跃</div>
      <div class="app-desc">Plain Craft Launcher（PCL）原作者</div>
    </div>
    <button use:glassButton={'tinted'} class="btn btn-primary" onclick={visitAuthor}>赞助原作者</button>
  </div>
  <p class="attribution">{APP_ATTRIBUTION}界面布局与部分图标移植自 PCL。</p>
</MyCard>

<MyCard title="关于本版本">
  <div class="about-head">
    <img class="app-mark" src="/launcher-icon.png" alt="" />
    <div class="about-info">
      <div class="app-name">{APP_NAME}</div>
      <div class="app-version">v{APP_VERSION}</div>
      <div class="app-desc">
        基于 Tauri、SvelteKit 和 Rust 开发的 Minecraft Java 版启动器。
        在“设置 → 更新”中可查看 GitHub Releases 上的新版。
      </div>
    </div>
  </div>

  <div class="about-actions">
    <button use:glassButton class="btn btn-secondary btn-sm" onclick={() => openDir('data')}>打开数据目录</button>
    <button use:glassButton class="btn btn-secondary btn-sm" onclick={() => openDir('game')}>打开游戏目录</button>
  </div>

  <details>
    <summary>界面组件开源许可</summary>
    <pre>Liquid Glass UI · bilalgursen/liquid-glass
{kitLicense}
{dependencyLicenses}</pre>
  </details>

  <div class="changelog">
    <div class="changelog-title">更新日志</div>
    {#each CHANGELOG as release (release.version)}
      <section class="release">
        <div class="release-version">v{release.version}</div>
        <ul>
          {#each release.items as item}
            <li>{item}</li>
          {/each}
        </ul>
      </section>
    {/each}
  </div>

</MyCard>

<style>
  .about-head { display: flex; align-items: flex-start; gap: 13px; }
  .app-mark { image-rendering: pixelated; border-radius: 6px; width: 46px; height: 46px; flex: none; }
  .about-info { flex: 1; min-width: 0; }
  .app-name { font-size: var(--fs-heading); line-height: var(--lh-heading); font-weight: 600; }
  .app-version { font-variant-numeric: tabular-nums; font-size: var(--fs-caption); color: var(--text-dim); margin-top: 3px; }
  .app-desc { font-size: var(--fs-caption); color: var(--muted); line-height: var(--lh-body); margin-top: 7px; max-width: 620px; }
  .about-actions { display: flex; gap: 7px; flex-wrap: wrap; margin-top: 13px; }
  .changelog { margin-top: 16px; padding-top: 13px; border-top: 1px solid var(--border); }
  details { margin-top: var(--panel-pad); font-size: var(--fs-label); }
  summary { cursor: pointer; padding-block: var(--space-sm); }
  pre { font: inherit; white-space: pre-wrap; user-select: text; overflow-wrap: anywhere; }
  .changelog-title { font-size: var(--fs-heading); font-weight: 600; margin-bottom: 9px; }
  .release { padding-block: var(--space-sm); border-top: 1px solid var(--divider); }
  .release-version { font-variant-numeric: tabular-nums; font-size: var(--fs-label); font-weight: 600; color: var(--primary); margin-bottom: 6px; }
  .release ul { margin: 0; padding-left: 18px; }
  .release li { font-size: var(--fs-caption); line-height: var(--lh-body); color: var(--muted); }
  .attribution { font-size: var(--fs-label); line-height: var(--lh-body); margin: 12px 0 0; }
</style>
