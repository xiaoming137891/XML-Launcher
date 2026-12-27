# XML 更新与发布指南

XML 由龙腾猫跃的 Plain Craft Launcher（PCL）改编，是第三方独立制作的非官方版本。[XML 更新仓库](https://github.com/xiaoming137891/XML-Launcher) 与 [PCL 原版仓库](https://github.com/Meloong-Git/PCL) 分别维护。「查看原版更新」只在浏览器中打开原版仓库。

## 安装和升级

1. 首次安装时，完整解压 `XML.zip` 到可写目录，运行 `XML\XML.exe`。所有人使用同一个程序。
2. 从旧版迁移时，先关闭程序并备份 `.minecraft` 和 `PCLLauncherData`。用新程序和所需的 `aria2` 文件替换旧文件，保留原数据目录。启动器优先读取 `PCLLauncherData/updater.json`，缺少时可沿用原来的 `publisher.json`。保存后统一写入 `updater.json`。
3. 打开「设置 → 更新」，默认仓库是 `xiaoming137891/xml-launcher`。启用自动检查后，启动器会在后台检查新版本。首次正式发布前，会显示「仓库已连接，暂无正式版本」。
4. 发现新版后查看说明，点击「下载更新」。程序会验证清单签名、仓库、版本、大小和 SHA-256。退出游戏后点「安装并重启」，再确认安装。更新只替换启动器，保留游戏、设置与 aria2。
5. 重启后在「设置 → 关于」核对版本。Windows 更新助手会保留旧版备份。新版启动失败时会尝试恢复并重启旧版。

## 下载慢时如何设置

已发布的 v0.7.0 在「设置 → 更新 → 更新镜像」填写 `https://xiaoming137891.github.io/XML-Launcher`，点击「保存并检查更新」。此版本优先从镜像下载，失败后尝试 GitHub。清空后仅使用 GitHub。镜像提供启动器在线更新所需的两个文件，首次安装仍请下载完整的 `XML.zip`。

从当前主分支构建的 XML 使用以下规则。

- 默认仓库留空镜像或填写上面的内置地址即可自动选线。启动器同时请求镜像和 GitHub 的签名清单。下载时保留先收到 128 KiB 程序数据的连接，取消另一条请求。传输中断或完整性校验失败时，改用另一条线路重新下载。两条线路的速度都受当地网络影响。
- 自定义镜像优先使用填写的地址，失败时切回 GitHub。请填写直接返回文件的公网 HTTPS 根地址。不要填写令牌、查询参数、单个文件地址、仓库网页或通用代理链接。镜像请求不跟随重定向。
- 其他仓库留空时只使用 GitHub。GitHub 直连失败时，启动器会尝试通过官方 API 查找附件。无需登录 GitHub。

## 增量更新

V0.7.0 升级到 V0.8.0 时下载完整程序。V0.8.0 测试版与正式版版本号相同，需要手动换包。仅更高版本的正式发布会触发更新。请在安装更新前退出游戏、停服，并等待服务器操作完成。

从 V0.8.0 开始，两种发布入口都能生成差分。`XML-update.json` 的字段和验签方式保持兼容。发布更高版本时，签名工具联网读取最近三个支持差分的正式版，逐一校验旧版签名和 EXE 哈希，用最终带仓库信息的程序作为差分目标。历史附件无法验证时需检查网络或修复历史发布后重试。使用 Zstandard 参考前缀，窗口上限 128 MiB。底包或目标超过 64 MiB、补丁超过目标大小的 80% 时跳过对应差分。没有适用补丁时仅发布完整程序。

每个补丁均在签名前试还原。`XML-delta.json` 使用独立的签名域，绑定仓库、目标版本与哈希、旧版本与底包哈希、每个补丁的长度和哈希。启动器按实际运行的 EXE 选取补丁，支持跳过中间版本。下载到临时文件后，校验补丁和底包，再生成新文件并按完整更新清单验证。补丁不可用、哈希不符、下载或合成失败时切回完整下载，也可手动选「使用完整包」。安装时保留旧版备份，失败时尝试还原。

用 GitHub CLI 发版时，请一并上传签名目录中生成的 `XML-delta.json` 和全部 `XML-旧版本-to-新版本.patch`。GitHub Pages 自动校验并将这些可选附件与 EXE 放在同一版本目录。手动镜像时也应把可选附件放入导出脚本的输入目录。

## 构建与打包

在项目根目录使用 PowerShell 7。首次构建需要 Node.js、npm、Rust、Windows C++ 构建工具及 WebView2。

| 操作 | 命令 |
| --- | --- |
| 检查版本一致性 | `npm run version:check` |
| 重新构建当前版本 | `npm run build:xml` |
| 下一个补丁版本，例如从 0.5.0 变为 0.5.1 | `npm run build:next` |
| 需要增加次版本时 | `node scripts/version.mjs minor`，然后运行 `npm run build:xml` |

版本脚本以 `package.json` 为准，同步 npm 与 Cargo 的清单和锁文件、Tauri 配置、窗口标题和前端版本。版本在构建开始前递增，如果构建中断，请用 `npm run build:xml` 重试。上述命令只生成本地文件。发布者需按本次改动编写更新说明。

构建完成后可按下列步骤生成新的 ZIP。目标文件已存在时脚本会停止，防止覆盖旧包。

```powershell
$version = (Get-Content -Raw package.json | ConvertFrom-Json).version
.\scripts\package-xml.ps1 -Executable .\src-tauri\target\release\mc-launcher.exe -Destination ".\发布包\XML-$version.zip"
```

ZIP 包含 `XML.exe`、必要的 aria2 文件、使用说明、PCL 许可和单独生成的 `PCLLauncherData/updater.json`。只打包公开仓库地址和自动检查选项。不要直接压缩日常使用过的启动器目录。

## 发布前准备

- 请先核对目标仓库、源码范围和远端发布权限。绿色包仅包含打包脚本列出的公开文件。
- 对照 [PCL 使用指南](../static/pcl/LICENCE.txt) 核对命名、原作者署名与赞助入口、源码公开、正版与赞助劝导等要求。XML 是第三方改编版，名称未使用重度使用指南要求的 PCL 前缀，可选外观也允许调整主色。
- 本机发布签名私钥位于 `%LOCALAPPDATA%\XML-Launcher\keys\update.pk8`。请加密离线备份，禁止上传、提交或随程序分发。`src-tauri/update-public.key` 是内置的验签公钥。更换电脑后恢复原私钥，不能覆盖已有公钥，否则旧客户端无法验证后续更新。
- 发布工具根据本机签名文件是否存在显示，发布时还会核对密钥和目标仓库的 GitHub 写入权限。查看版本、安装更新和启动游戏都无需签名私钥或 GitHub 账号。

## 发布正式版

1. 打开「设置 → 更新」，核对仓库地址并展开「发布启动器更新」。选择刚构建的 Windows x64 EXE。启动器自动读取该程序的版本号。已发布过的签名副本和 ZIP 不能用于再次发布。
2. 填写更新说明，按界面提示使用仅对目标仓库有 Contents 读写权限的 GitHub 令牌。可使用本次输入或本地环境中的 `GH_TOKEN`、`GITHUB_TOKEN`。GitHub CLI 可通过以下命令行流程单独发布。
3. 点击「预览并发布」，核对版本、文件、仓库和公开说明。点击「确认发布」才会向 GitHub 提交。版本须高于已发布的所有正式版本，EXE 最大 256 MiB，说明最多 16 KiB。
4. 程序在副本中写入带签名的仓库信息，生成清单，创建 GitHub 草稿并核对 `XML.exe`、`XML-update.json` 和所有可选差分附件，再公开为正式版。原始构建文件保持不变。发布中断时先在 GitHub 检查同版本草稿及附件，确认状态后处理。
5. 在旧版本上验证检查、下载、安装和重启。重启失败时查看程序旁的 `XML.exe.update-*.log` 和对应的 `.bak`。

## 用 GitHub CLI 发布

维护者也可以在本机先签名，再使用已登录的 GitHub CLI 上传附件。先构建待发布版本，准备 UTF-8 格式的 `notes.txt`。以下命令要求 `signed` 目录尚不存在，签名工具会核对程序版本、内置公钥与仓库，并保留原始编译文件。

```powershell
cargo run --manifest-path src-tauri/Cargo.toml --locked --example sign-release --features release-tools -- .\src-tauri\target\release\mc-launcher.exe .\notes.txt .\signed
.\scripts\package-xml.ps1 -Executable .\signed\XML.exe -Destination .\signed\XML.zip
```

把对应版本的源码提交到发布仓库。用 `gh release create` 创建草稿，标签应为 `v` 加程序版本号，指向同一份源码提交。上传 `signed` 中的 `XML.exe`、`XML-update.json` 和 `XML.zip`。核对哈希和版本后再发布为正式版。有差分附件时一并上传，绿色包供首次安装使用。

## 自动同步更新镜像

[XML update mirror](https://github.com/xiaoming137891/XML-Launcher/actions/workflows/update-mirror.yml) 会在正式版发布或编辑后同步最新正式版，每天另检查两次，补上替换同版本附件时可能遗漏的同步。也可以在 Actions 页面选择 main 分支，点击「Run workflow」立即重建。对旧版本的编辑不会把镜像切换到该版本。

工作流使用公开验签密钥校验 GitHub 最新正式版的标签、清单、签名和程序。校验通过后才部署镜像说明页、根目录的 `XML-update.json` 和 `v版本号/XML.exe`。不需要向 Actions 提供签名私钥。部署失败时查看工作流日志，核对同一次发布的两个附件，修复后重新运行。页面缓存可能让镜像稍晚生效。

## 手动导出静态镜像

首次正式发布后，将同一次 GitHub Release 中的 `XML-update.json` 和 `XML.exe` 下载到一个目录。使用发布后的签名副本，原始构建文件不匹配清单。执行以下命令，替换示例目录。

```powershell
npm run mirror:export -- "D:\XML-release-assets"
```

脚本只读取公钥，校验签名、仓库、版本、长度和 SHA-256。它在 `发布包\mirror-v版本号` 下生成完整更新文件及可用的差分附件，不会上传或覆盖已有目录。以 0.5.1 为例，映射关系如下。

| 本地相对路径 | 镜像相对地址 |
| --- | --- |
| `v0.5.1\XML.exe` | `/v0.5.1/XML.exe` |
| `XML-update.json` | `/XML-update.json` |

将导出目录中的文件部署到自有的 HTTPS 静态站点或对象存储。先上传版本目录下的程序，确认可读后再更新根目录清单。清单宜使用短缓存，旧版本目录可以保留。在启动器中填入站点根地址。只同步公开更新附件，无需复制整个代码仓库。
