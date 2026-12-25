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
