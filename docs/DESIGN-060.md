# XML 0.6 交互评审与实用功能核查

## 摘要

0.5.2 的本轮评审结论为需要改进（Needs work）。在 Windows WebView2 中启动隔离副本，使用 1024 × 660 窗口、六个测试版本及在线目录。目标是让 Minecraft 玩家选定或取得一个可启动的版本。保留 PCL 蓝白色、像素版本图标、双击启动和自绘窗口按钮。通过能跟随指针的选择器，把“我选的是哪一项”贯穿导航、登录方式和游戏版本。没有新增插画。

## 评审与方案

依次核查可访问性、平台交互、视觉层次、任务反馈和用词。下方行号对应 0.5.2，尺寸为 WebView 的 CSS 像素。Apple 的桌面建议控制区为 28 × 28 pt，最低 20 × 20 pt（`accessibility.md › Mobility`），在本项目按桌面逻辑尺寸适配。普通文字目标 4.5∶1，按 WCAG 计算，取自 `accessibility.md › Vision`。

- **中**　`src/lib/components/VersionList.svelte:135` 的 25 px 图标按钮小于建议值。扩至 30 px，保留恒定操作宽度和键盘焦点。`accessibility.md › Mobility` “Offer sufficiently sized controls.”
- **高**　`src/lib/components/TitleBar.svelte:84` 的蓝色通栏、每项独立背景与 `src/app.css:190` 的接近不透明侧栏缺少统一的层次。将导航集中为一组，用浮动材质承载固定控件，卡片为实底。`materials.md › Liquid Glass` “Don’t use Liquid Glass in the content layer.” `layout.md › Visual hierarchy` “Differentiate controls from content.”
- **高**　`src/routes/+page.svelte:281` 的随机提示占据版本列表前的首要位置。把这行用于本地版本、安装整合包和导入，首次安装给明确入口。保留版本的图标、名称、加载器和状态。`layout.md › Visual hierarchy` “Order content by relative importance.”
- **高**　`src/routes/download/+page.svelte:299,859,1686` 以本地游戏版本过滤整合包，进入详情却跳到首个文件。实测从 1.20.1 进入 Fabulously Optimized 默认选中 26.4.1 的 alpha。保留显式筛选，优先匹配正式文件，分开下载原包和安装游戏。判断来自实测。交互依据 `designing-for-ios.md › Best practices` “Help people concentrate on primary tasks and content”.
- **高**　`src-tauri/src/commands/download.rs:1127` 的依赖失败可能替换版本或静默跳过。缺少必需项应明确标出原因并可重试。属于产品可靠性判断。
- **中**　`src/lib/motion.ts:148` 页面切换已经可以中断，当前选中项却是突变。用同一个选中底片衔接点击、拖动和反转，减少动态时立即定位。键盘仍可独立使用。`motion.md › Providing feedback` “Let people cancel motion.” `accessibility.md › Speech` “Let people use the keyboard alone to navigate and interact with your app.”
- **中**　`src/app.css:300` 表单为固定字号和高度。改用随系统或用户设置缩放的字号，允许换行和增高。`typography.md › Supporting Dynamic Type` “Make sure your app’s layout adapts to all font sizes.”

## 设计约定

以下色值与尺寸是本项目选择。对比度为基准色与对应实底表面的计算值。自定义主题另行核验。

| 角色 | 浅色 | 对比度 | 深色 | 对比度 |
| --- | --- | --- | --- | --- |
| 背景卡片 | #FFFFFF | 基准 | #192332 | 基准 |
| 正文 | #162B43 | 14.38 | #EFF5FF | 14.44 |
| 说明 | #495F76 | 6.60 | #B4C5DC | 9.01 |
| 选中 | #095BB5 | 6.61 | #8EC4FF | 8.65 |
| 成功 | #14633E | 7.28 | #76DAA2 | 9.28 |
| 错误 | #B0323D | 6.23 | #FF9E9E | 8.01 |

系统字体。默认标题 22/1.25，组标题 16/1.36，正文 14/1.55，说明 12/1.45。数字等宽。每页保留一个主操作。按 `color.md › Liquid Glass color` “Refrain from adding color to the background of multiple controls.” 仅给主操作、状态与选中项使用强调色。常规玻璃采用技能 `liquid-glass.md › Tauri and Electron` 建议的 24px 模糊及 1.4 饱和度。状态变化仅动透明度和变换。按下 100ms，主选择 340ms，松手弹簧 360ms，折叠 210ms，减少动态时淡入 90ms。

```text
960 × 620                          1024 × 660 及更宽
XML  [启动 下载 联机 设置 更多]  窗口   XML     [启动 下载 联机 设置 更多]    窗口
[账号]  本地版本    下载整合包 导入     [账号]  本地版本           下载整合包 导入
[头像]  [图标 版本 / 加载器     ✓]      [头像]  [图标 版本 / 加载器   ✓ 操作区]
[启动]  [常规版本              ]      [启动]  [常规版本                    ]
```

用与游戏相关的版本选择、安装和导入替代单独的欢迎装饰。Windows 上保留原窗口操作、键盘及现有个性化设置，默认跟随系统。依据 `designing-for-macos.md › Best practices` “Handle keyboard shortcuts to help people accelerate actions” 与 `sidebars.md › Best practices` “Consider letting people hide the sidebar.” 此处是 WebView2 对材质的近似实现。

## 0.6.0 验收

**复评为良好（Good）。** 首页可以直接进入整合包目录，选择游戏版本会保留到详情。同名安装自动编号。选定项和悬停项在导航、版本列表和登录选项中有不同标记。采用系统字体、Windows 窗口按钮和现有像素资源。

| 交互 | 0.5.2 → 0.6.0 | 落点 |
| --- | --- | --- |
| 即时反馈与目标 | 固定选中背景 → 按下即反馈，拖动中选择框跟随指针，抬起才提交。保留双击启动区 | selection.ts、VersionList、TitleBar、LeftNav |
| 跟手与反转 | 多组按钮独立切换 → 共享选择框，从当前显示位置重新抓取，支持取消、键盘和方向反转 | selection.ts、fluid-controls.ts、gesture.ts |
| 惯性与边界 | 离散跳转 → 最近 80ms 采样，识别约 10px，越界渐进阻尼。以每秒像素计速，按 d=0.998 投射，除以剩余位移作为弹簧初速度 | gesture.ts、Modal、SchematicManager |
| 连续过渡 | 点击开关和弹窗 → 开关可滑动，弹窗从触发点出现，下拉关闭，取消则返回。相邻折叠内容用位移衔接 | motion.ts、Modal、MyCard、Hint |
| 材质与性能 | 通栏和内容层视觉接近 → 分组的浮动导航，内容卡片不透明。材质保持固定，过渡使用变换和透明度 | app.css、TitleBar、DownloadIndicator |
| 反馈和错误 | 整合包缺件缺少上下文 → 展示具体依赖，区分非正式文件，支持保留、展开与复制错误。删除或更新 Mod 可撤销 | download、Hint、version-setup |
| 辅助偏好与排版 | 固定高度控件 → 统一字号、行高、对比度与键盘焦点。系统偏好与自选主题同时保留 | app.css、+layout、settings |
| 导航与发现 | 找入口依赖栏目记忆 → 首页直接安装、帮助页深链接、正式版和快照分开提醒 | +page、help、gameUpdates.ts |

常规弹簧阻尼比 1，响应 340ms。手势释放阻尼比 0.8，响应 360ms。按压、淡入、短反馈、展开分别为 100、90、160、210ms，使用 --dur-press、--dur-fade、--dur-fast、--dur-reveal。--dur-ui 搭配 --spring-ui，--ease-out 用于短反馈。--surface、--sidebar、--frost、--glass-rim、--glass-inset、--shadow-1 至 --shadow-3 控制材质和层级。--fs-body 到 --fs-title、--lh-body 到 --lh-title 控制字体。减少动态时取消弹簧，减少透明度和增强对比度时去除模糊。

在 960 × 620 与 1024 × 660 的 Edge 生产预览中分组检查浅色、深色、跟随系统、自定义、减少动态、减少透明、增强对比度与 22px 字号。用隔离数据测试横纵导航、开关、下拉弹窗、键盘焦点归还和多选。技能的对比度脚本核对表内的基准正文、说明和主色，最低为 6.60∶1。浅蓝背景上的蓝字为 5.80∶1。自定义图片和任意颜色组合未逐一核验。

仍需实机观察低配置电脑的大投影帧率、真实局域网和公网联机。WebView2 以模糊、边缘反光与指针反馈模拟材料，无法提供原生系统光学折射或触觉。纯色模板主动停用模糊。原版功能差异见 [常用功能对照](PCL-COVERAGE.md)。

## 0.6.1 复评

**良好（Good）。** 对 Minecraft 玩家，首页最重要的任务依然是从已装版本或在线整合包进入游戏。此次复评聚焦两件事，拖动过程中能否反向操作，以及准备时间较长时能否看清进展并取消。保留标题栏、桌面窗口按钮、140px 分类导航和现有像素标志。没有添加装饰图片。

- **高，已改**　原先只认目标按钮的边界。移动中的选中框在另一个按钮上方时，按下可能抓不到它。现在按可见位置开始抓取，垂直导航沿垂直方向伸缩，关闭动效时只在松手后改变选择。见 `src/lib/selection.ts:78`，依据 `motion.md › Providing feedback` “Let people cancel motion.”
- **高，已改**　等待游戏校验期间只能看到忙碌状态。首页现在显示准备阶段、当前文件数和取消入口，从帮助页返回仍能看到同一任务。进度条只在知道总数时出现。见 `src/routes/+page.svelte:313`，依据 `feedback.md › Best practices` “Consider integrating status feedback into your interface.”
- **中，已改**　切换加载器时，原存档和 Mod 的兼容性无法预先保证。改为独立副本，跨类型不带入旧 Mod，复制存档后明确提示安装依赖。见 `src/routes/version-setup/LoaderCopy.svelte`。这是项目的保护措施。
- **低，保留限制**　任意用户配色、外部公告站点和非标准整合包没有统一的可用性保证。保留系统主题、恢复默认值、公告回退和原包不变等恢复路径。

### 交互与实现核查

表中的数值为项目选择。主要文件使用相对 src 的路径。风险列说明需要关注的情况，包含已经覆盖的回归场景。

| 原则 | 优先级 | 原有表现 → 当前处理 | 主要文件 | 风险 |
| --- | --- | --- | --- | --- |
| 1 即时响应 | P0 | 点击才变化 → 按下即可见反馈，抬起再提交 | app.css | 手势外移误触 |
| 2 直接操控 | P1 | 选择框跳转 → 指针捕获，保留抓取偏移 | lib/selection.ts、lib/gesture.ts | 滚动和拖动冲突 |
| 3 可中断 | P0 | 终点才可抓 → 读取屏幕位置，支持中途反转 | lib/selection.ts、lib/motion.ts | 重复快速触发 |
| 4 弹簧 | P0 | 固定曲线 → 默认阻尼比 1、340ms，释放 0.8、360ms | lib/gesture.ts、app.css | 秒和毫秒混读 |
| 5 速度交接 | P1 | 松手速度归零 → 取最近 80ms，按剩余位移归一化 | lib/gesture.ts | 接近零的位移 |
| 6 落点投射 | P1 | 只按位置 → 使用 d=0.998 投射，限制一次滑过的项目 | lib/selection.ts | 快速跨项 |
| 7 空间关系 | P0 | 从屏幕中央出现 → 弹窗从触发点出现，关闭归还焦点 | lib/components/Modal.svelte | 触发按钮消失 |
| 8 方向提示 | P1 | 一律横向变化 → 按横纵导航方向拉伸 | lib/selection.ts | 列表反向拖动 |
| 9 边界阻尼 | P1 | 硬停 → 手势越界后逐步减速，保留原生列表滚动 | lib/gesture.ts | 反弹中再次按下 |
| 10 手势细节 | P0 | 选中后区域变化 → 版本行留定宽操作区，拖动容差约 10px | lib/components/VersionList.svelte、lib/selection.ts | 双击右侧误触 |
| 11 每帧开销 | P1 | 布局跳变 → 邻接卡片位移衔接，固定模糊半径 | lib/motion.ts、app.css | 低配机帧率未测 |
| 12 材质层级 | P0 | 导航和内容同层 → 浮动导航、实底内容、压暗遮罩 | app.css、lib/components/TitleBar.svelte | 自选背景干扰 |
| 13 反馈 | P0 | 仅忙碌指示 → 启动步骤、取消动作、可复制错误 | routes/+page.svelte、lib/components/Hint.svelte | 无系统触觉 |
| 14 辅助偏好 | P0 | 统一动画 → 减少动态用 90ms 淡入，增强对比度或减少透明度用实底 | app.css、lib/motion.ts | 自定义样式覆盖 |
| 15 排版 | P1 | 部分固定小字 → 统一字阶、行高、等宽数字 | app.css、routes/settings/launch.svelte | 22px 时需滚动 |
| 16 设计原则 | P1 | 用户容易丢失当前版本 → 操作生成副本，文字说明后果，始终保留设置入口 | routes/version-setup/LoaderCopy.svelte、routes/settings/HomeSettings.svelte | 存档依赖缺失 |
| 17 过程 | P2 | 只核对构建 → 检查生产交互、视觉状态和隔离实例 | 更新测试目录中的验收记录 | 不代表所有硬件 |

### 五项约束

| 约束 | 优先级 | 当前处理 | 主要文件与风险 |
| --- | --- | --- | --- |
| 布局与主操作 | P0 | 保留自绘窗口和页面结构，弹窗单独保留主操作 | TitleBar、LoaderCopy，大字号下可滚动 |
| 外观 | P0 | 复用语义色和现有系统字体 | app.css，极端自定义配色需用户检查 |
| 依赖与边界 | P0 | 未引入 npm 依赖。后续的整合包、下载与启动功能需要新增 Rust 命令和前端映射，未改动原命令名 | src-tauri/src、lib/api.ts，需同时升级前后端 |
| 动画 | P1 | 仅过渡变换和透明度，没有常驻 will-change，固定材质半径 | app.css、lib/selection.ts，实机合成成本有差异 |
| 无障碍 | P0 | 导航、弹窗和开关提供键盘路径，兼容三种辅助偏好 | lib/motion.ts、app.css，未实测屏幕阅读器 |

Edge 隔离生产预览检查八组主题与偏好、两种窗口尺寸，另在浅色、深色和 22px 自定义模式检查新增设置。移动中按下选中框并反向拖回测试，以 0.0001 倍速观察重新抓取时的几何位置，末轮偏移约 0.04 CSS px。该数值只用于定位跳变，不能用来估计帧率。第 21 行按 Esc 返回保留原位置与焦点，Tab 到第 22 行。普通和减少动态模式的页面、弹窗与遮罩时长分别为 340ms 和 90ms。

### 保存、恢复与阅读

- **高，已改**　版本设置关闭时，刷新列表会短暂禁用触发按钮，导致键盘焦点落到页面空白处。现在刷新期间保留按钮的键盘焦点并阻止重复提交。保存失败时让具体错误进入可见范围，保留未提交的输入。依据 `accessibility.md › Speech` 和 `feedback.md › Best practices`。文件为 `src/routes/version-setup/InstanceOptions.svelte`。
- **中，已改**　根节点与正文连续使用 0.875rem，默认正文实际为 12.25px。现在根节点保留浏览器基准字号，正文恢复到 14px。下载来源和加载器行使用动态字阶与最小高度。依据 `typography.md › Supporting Dynamic Type`。文件为 `src/app.css` 和 `src/routes/download/+page.svelte`。
- **中，已改**　隐藏侧栏分类可能让选中项失去位置提示。现在从快捷入口或 F1 跳转时临时显示当前分类，离开后恢复精简的导航。还原导航不删除主页公告。文件为 `src/lib/stores/home.ts`、`HomeSettings.svelte`、`LeftNav.svelte` 以及下载与设置页。

生产网页在七组显示偏好下检查标题输入、输入法组合、保存失败、再次提交、取消和恢复设置。上述关闭路径均将焦点交还触发按钮。普通与 22px 模式的侧栏隐藏、快捷入口和全部恢复共 12 项通过。OptiFabric 选择器在浅色、深色、自定义大字号下验证了版本无结果、重试、匹配游戏版本与安装顺序。这些交互检查使用模拟后端，独立桌面测试结果见发布验收记录。
