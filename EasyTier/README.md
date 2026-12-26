# EasyTier 2.7.2 · Windows x86_64

本目录附带 EasyTier 官方发布的独立命令行程序 easytier-core.exe。作者为 kkrainbow 和 EasyTier 项目贡献者。程序及源码压缩包均原样保留。这里只选用了核心程序，没有打包上游 GUI、Web 服务、CLI 管理工具和虚拟网卡驱动。对应场景为无虚拟网卡模式（--no-tun）。

EasyTier 按 GNU LGPL 3.0 发布，无担保。请查阅 LICENSE、COPYING.GPL-3.0 和 NOTICE.txt。项目包含的其他组件版权归相应作者所有，具体声明见所附源代码。源码 ZIP 可以离线查阅，未打包 Rust 工具链、完整的 Cargo 依赖缓存或系统 SDK。

## 核对来源

- 官方发布页 https://github.com/EasyTier/EasyTier/releases/tag/v2.7.2
- 原始 Windows 压缩包 https://github.com/EasyTier/EasyTier/releases/download/v2.7.2/easytier-windows-x86_64-v2.7.2.zip
- 原始压缩包在 GitHub 发布记录中的资产 ID 为 928039885，大小 42,236,689 字节。SHA-256 为 db80fa6721df18cd2a11df9a9ee5061fc39d6ce2ffca005f213eb2b5d9c8bc95。
- 选取原始包的 easytier-windows-x86_64/easytier-core.exe，SHA-256 为 e0b4c1fdb1041e179235451ad6433d691e4b2978e87e8c762db48cb7baa747a9。
- 对应标签源码 https://github.com/EasyTier/EasyTier/archive/refs/tags/v2.7.2.zip
- 源码 ZIP 归档注释中的提交号为 2d5d1c9ee8538dbed4e3111f4f19e73a279a7d3c。二进制内版本标识为 2.7.2-2d5d1c9e-20261223。
- 永久提交地址 https://github.com/EasyTier/EasyTier/tree/2d5d1c9ee8538dbed4e3111f4f19e73a279a7d3c
- 随附 EasyTier-2.7.2-source.zip 的 SHA-256 为 776951962e23085ebba0b55414a79a308c869d21b0139fdc03213d8e9a56fc4f。此值按本次文件计算，GitHub 重新生成 ZIP 后压缩字节可能变化。

如需从官方包重取相同核心程序，先核对上述原始压缩包的 SHA-256，再提取该文件并与本目录中的 SHA256SUMS.txt 对照。

## 检查本地文件

在本目录打开 PowerShell 并运行以下命令。所有文件一致时显示各文件名。

~~~powershell
Get-Content -LiteralPath .\SHA256SUMS.txt | ForEach-Object {
    $expected, $file = $_ -split '  ', 2
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash -ne $expected) {
        throw "文件校验未通过 $file"
    }
    Write-Output $file
}
~~~

## 从源代码构建

解压 EasyTier-2.7.2-source.zip 后进入 EasyTier-2.7.2。上游归档含符号链接，解压工具应保留链接。若工具将 easytier/LICENSE、easytier/README.md、easytier/README_CN.md、easytier/assets 还原为仅含相对路径的文本，请按原路径恢复链接或复制它们指向的上一级文件和目录。

上游 Windows 构建使用 Rust 1.95、MSVC x64、Windows SDK 和 protoc 35.1。准备好构建依赖后，以下命令可单独构建核心程序。首次构建可能需要下载依赖。

~~~powershell
cargo build --locked --release --target x86_64-pc-windows-msvc --package easytier --bin easytier-core --features mimalloc
~~~

产物位于 target/x86_64-pc-windows-msvc/release。完整上游流水线见归档内的 .github/workflows/core.yml、.github/actions/prepare-build/action.yml、rust-toolchain.toml 和 Cargo.lock。本目录使用官方二进制，未在此复编。自行编译时，构建日期、Git 元数据和工具链差异可能导致文件摘要不同。
