# XML 启动器

XML 是一款面向 Windows x64 的 Minecraft Java 版绿色启动器。**本启动器由 PCL 改编，是第三方独立制作的非官方版本。** 界面布局与部分图标移植自龙腾猫跃开发的 Plain Craft Launcher（PCL）。

[赞助原作者龙腾猫跃](https://meloong.com/afd/a/LTCat) · [查看原版 PCL](https://github.com/Meloong-Git/PCL) · [PCL 许可与使用指南](static/pcl/LICENCE.txt)

## XML 0.8.0

在「联机 → 一键开服」创建或导入服务端，直接安装 Mod 和前置，调整控制台高度，管理玩家、配置、备份与迁移。导入时默认复制一份。**接管原路径后，彻底删除会删除原服。** 只想取消管理时请选择「仅从列表移除」。详见[开服指南](docs/SERVER.md)。

V0.7.0 可通过「设置 → 更新」下载完整新版程序。同为 V0.8.0 的本地测试版请手动换包。从此版起，后续更新有匹配补丁时优先增量下载，仍会校验完整程序。详见[升级与发布说明](docs/UPDATE.md)。

启动页默认左侧显示账号、当前版本和启动操作，右侧显示版本列表及整合包工具。在「设置 → 个性化 → UI 排版」可以分别移动账号、启动区和版本列表，拖动角标调整宽高。单击选择版本，双击直接启动。

「设置 → 个性化」的「主题配色」集中提供纯色和磨砂玻璃模板。可选择紧凑、标准或宽松的间距。液态玻璃默认关闭，开启后用于主导航、常用操作栏、小按钮和简短确认框。详见[外观说明](docs/UI-THEME.md)。

此版本也包含[下载测速选源与断点续传保护](docs/ARIA2.md)和[联机辅助直连](docs/P2P.md)。旧版在线更新只替换主程序。使用辅助直连需要完整包内的 EasyTier 文件夹。

现在可以导入只有一个实例的客户端 ZIP、为已有版本创建使用其他加载器的副本，在游戏启动前查看准备进度并取消。下载限速、最大并发文件数、常用目录和首次启动简体中文位于「设置 → 启动」。主页公告、标题栏和侧栏入口可在「设置 → 个性化」单独保存。游戏窗口标题可在「版本设置 → 概览 → 启动选项与描述」预览和修改。

[常用功能对照](docs/PCL-COVERAGE.md) · [界面评审与交互方案](docs/DESIGN-060.md) · [更新记录](docs/CHANGELOG.md)

## 开始使用

1. 从 [GitHub Releases 下载 XML.zip](https://github.com/xiaoming137891/XML-Launcher/releases/latest/download/XML.zip)，完整解压到可写目录，运行 `XML\XML.exe`。保留同目录下的 `aria2` 和 `EasyTier` 文件夹。
2. 在「启动」页登录微软账号或填写离线名称。请支持 Minecraft 正版。
3. 从「启动 → 下载整合包」选择来源、游戏版本和加载器。打开项目详情后，可用「仅下载」保存原文件，或用「安装整合包」建立独立版本。已有 .mrpack 或 .zip 可以直接拖到窗口。只想玩原版时，打开「下载 → 原版游戏」。
4. 回到「启动」，在右侧选好版本后点「启动游戏」。双击版本也可直接启动。

默认游戏目录是程序旁的 `.minecraft`，设置、账号和日志保存在 `PCLLauncherData`。可在「设置 → 关于」打开实际目录。迁移前请备份个人数据。分发时使用打包脚本生成的 ZIP，避免分享本机目录。

## 更新

打开「设置 → 更新」即可检查更新。已发布的 v0.7.0 可在「更新镜像」中填写 `https://xiaoming137891.github.io/XML-Launcher`，点击「保存并检查更新」。镜像不可用时会尝试 GitHub Releases。

从当前主分支构建的 XML 默认自动选择[更新镜像](https://xiaoming137891.github.io/XML-Launcher/)和 GitHub 两条线路，镜像地址可以留空。更新前会校验签名和文件完整性。退出游戏并确认后才会替换启动器。

已安装 V0.7.0 的用户可在线升级到 V0.8.0。同版本修订请手动换包，先停服、退出启动器，备份并保留原有数据目录。

「查看原版更新」仅打开 PCL 原版仓库。XML 独立发布。详见[更新与发布指南](docs/UPDATE.md)和[更新日志](docs/CHANGELOG.md)。

## 常用功能

- **版本与资源**　管理本地版本，从 Modrinth、CurseForge 查找 Mod、整合包、资源包和光影。Mod 可浏览全部文件后另存，或安装到兼容的游戏实例。支持 Forge、NeoForge、Fabric 和 Quilt。选择 Fabric 时可以同时安装 OptiFabric，OptiFine 本体请从官网获取。
- **联机与文件互传**　可通过局域网直连。双方使用 XML 并开启 P2P 后，也能通过私人邀请码连接开放的世界，或使用分享码传文件。接收的文件不会自动运行。
- **整合包**　可选安装内容、延后下载游戏资源、避免同名覆盖。支持 Modrinth .mrpack、Prism／MultiMC ZIP 和通用客户端 ZIP，可指定包名、文件名和保存位置。分享前请核对配置、存档与各项资源的分发许可。只安装来自可信作者的包和 Mod。
- **下载任务**　右下角查看速度、暂停、继续和取消支持控制的下载批次。遇到限流或超时时会尝试重新获取文件清单。
- **版本设置**　支持复制版本、收藏和隐藏、独立启动参数、导出本机启动脚本、批量管理 Mod，以及管理资源包、光影、存档和投影。投影支持 3D 预览、切层、方块列表和截图。
- **版本隔离**　在「版本设置 → 概览」单独为每个版本切换，默认开启。开启时从游戏根目录下的 `versions/<版本名>` 读取游戏数据，关闭时从游戏根目录读取，关闭隔离的版本会共用其中的存档、Mod 和配置。切换只改变读取和写入位置，已有文件会保留在原处。不同 Minecraft 版本或加载器可能不兼容，打开旧存档前请先备份。
- **启动器设置**　扫描 Java，调整内存、JVM 参数、窗口、GPU 和[下载引擎](docs/ARIA2.md)。在「设置 → 个性化」调整主题、背景、字体和首页排版。
- **更多**　F1 搜索帮助。游戏日志和崩溃报告支持本地分析。可管理本地皮肤和披风并进行 3D 预览。

[外观主题](docs/UI-THEME.md) · [皮肤与披风](docs/SKIN.md) · [联机与文件传输](docs/P2P.md)

## 开发与构建

前端使用 Svelte 5、SvelteKit、TypeScript 和 Vite，后端使用 Tauri 2 与 Rust。可选的 [Liquid Glass UI](https://github.com/bilalgursen/liquid-glass) 控件由 React 19 与 Tailwind CSS 4 构建，使用本地资源按需加载。Windows 开发环境需要 Node.js、npm、Rust、MSVC C++ 构建工具和 WebView2。

```powershell
npm ci
npm run check
npm run tauri dev
```

项目使用同一套构建。日常检查和安装更新无需发布签名文件。已配置发布签名的电脑还会在「设置 → 更新」显示可折叠的发布工具。

运行 Rust 单元测试可使用 `cargo test --manifest-path src-tauri/Cargo.toml --locked --lib`。

源码仓库包含更新验签公钥。自行编译不需要发布密钥。可选的 aria2 可执行文件随绿色包提供，单独制作绿色包时按 [aria2 说明](aria2/说明.txt) 将对应的 Windows x64 程序放入 `aria2/aria2c.exe`。

| 命令 | 用途 |
| --- | --- |
| `npm run version:check` | 核对 npm、Cargo、Tauri 和界面版本 |
| `npm run build:xml` | 同步并构建当前版本 |
| `npm run build:next` | 自动递增补丁版本并构建，不会发布 |
| `npm run mirror:export -- <正式版附件目录>` | 验签后生成本地静态镜像文件 |

构建产物在 `src-tauri\target\release\mc-launcher.exe`。打包、发布和镜像操作见[更新指南](docs/UPDATE.md)。公开发布前请核对 [PCL 使用指南](static/pcl/LICENCE.txt)中的命名、署名、源码公开及正版与赞助劝导要求。

## 改编说明

本项目保留 XML 名称、蓝色默认界面及可选外观。PCL 仓库的重度使用指南要求名称采用 PCL 前缀，并对 Windows 主色作出限制。XML 的现有命名与可自定义色相和这两项要求存在差异。请阅读项目随附的原文。此项目未获得原作者背书。

## 代码与资源

- `src/routes` 存放页面，`src/lib` 存放组件、状态和接口封装。`src-tauri/src/commands` 实现后端命令，其中 `update` 负责 GitHub Releases 更新。
- 顶栏和页面图标取自 PCL 的 XAML 与 VB 几何数据，保存在 `src/lib/pcl-icons.ts`。版本和发布类型图标位于 `static/pcl`。Quilt、最大化等原版缺少对应图标的功能使用独立图标。
- 默认头像位于 `src/lib/assets/Steve.png`，Windows 程序图标位于 `src-tauri/icons/icon.ico`。
