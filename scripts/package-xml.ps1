# Generate an allow-listed portable package even when the target folder contains live game data.
[CmdletBinding()]
param(
    [string] $Executable = (Join-Path $PSScriptRoot '..\XML.exe'),
    [string] $Destination = (Join-Path $PSScriptRoot '..\发布包\XML.zip'),
    [string] $Repository = 'xiaoming137891/XML-Launcher'
)
$ErrorActionPreference = 'Stop'
if ($Repository -cnotmatch '\A(?!.*--)[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?/(?i:XML-Launcher)\z') {
    throw '请用 GitHub 仓库名，格式为 用户名/XML-Launcher。'
}
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$source = Get-Item -LiteralPath $Executable
$version = (Get-Content -LiteralPath (Join-Path $root 'package.json') -Encoding UTF8 -Raw | ConvertFrom-Json).version
$public = (Get-Content -LiteralPath (Join-Path $root 'src-tauri\update-public.key') -Encoding UTF8 -Raw).Trim()
if ($source.VersionInfo.ProductName -cne 'XML' -or $source.VersionInfo.ProductVersion -cne $version) {
    throw '所选程序与当前 XML 项目版本不一致。'
}
$bytes = [IO.File]::ReadAllBytes($source.FullName)
$binary = [Text.Encoding]::ASCII.GetString($bytes)
$marker = [string]::Concat([char]0, "XML:portable:$($version):$public", [char]0)
if (!$binary.Contains($marker)) {
    throw '请选择与当前版本和更新公钥匹配的 XML.exe。'
}
$binary = $null
$bytes = $null
$destinationPath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Destination)
if ([IO.Path]::GetExtension($destinationPath) -ine '.zip') { throw '请指定 ZIP 文件名。' }
if ([IO.File]::Exists($destinationPath)) { throw '目标文件已存在，请将它备份或使用 -Destination 指定新位置。' }
$entries = [ordered]@{
    'XML/liquid-glass-LICENSE.txt' = Join-Path $root 'src\components\liquid-glass\LICENSE'
    'XML/ui-licenses.txt' = Join-Path $root 'src\lib\ui-licenses.txt'
    'XML/使用说明.txt' = Join-Path $root '发布包\使用说明.txt'
    'XML/PCL-LICENCE.txt' = Join-Path $root 'static\pcl\LICENCE.txt'
    'XML/XML.exe' = $source.FullName
    'XML/aria2/aria2c.exe' = Join-Path $root 'aria2\aria2c.exe'
    'XML/aria2/COPYING' = Join-Path $root 'aria2\COPYING'
    'XML/aria2/说明.txt' = Join-Path $root 'aria2\说明.txt'
}
# 绿色版附带的辅助组件采用固定清单，禁止将房间配置、日志或其他本机文件打入包中。
$helper = Join-Path $root 'EasyTier'
if (Test-Path -LiteralPath (Join-Path $helper 'easytier-core.exe') -PathType Leaf) {
    $hashes = @{
        'easytier-core.exe' = 'e0b4c1fdb1041e179235451ad6433d691e4b2978e87e8c762db48cb7baa747a9'
        'EasyTier-2.7.2-source.zip' = '776951962e23085ebba0b55414a79a308c869d21b0139fdc03213d8e9a56fc4f'
    }
    foreach ($file in $hashes.Keys) {
        if ((Get-FileHash -LiteralPath (Join-Path $helper $file) -Algorithm SHA256).Hash -ine $hashes[$file]) {
            throw "EasyTier 文件校验失败 $file"
        }
    }
    foreach ($file in @('easytier-core.exe','EasyTier-2.7.2-source.zip','LICENSE','COPYING.GPL-3.0','NOTICE.txt','README.md','SHA256SUMS.txt')) {
        $entries["XML/EasyTier/$file"] = Join-Path $helper $file
    }
    $entries['XML/联机说明.md'] = Join-Path $root 'docs\P2P.md'
} else {
    Write-Warning '未附带 EasyTier 文件夹，本包仅使用标准 iroh 线路。'
}
# Build the public defaults from the parameter, never from a live launcher data folder.
$configName = 'XML/PCLLauncherData/updater.json'
$config = [ordered]@{ repository = $Repository.ToLowerInvariant(); auto_check = $true } | ConvertTo-Json -Compress
$configBytes = [Text.Encoding]::UTF8.GetBytes($config)
$entries[$configName] = $null
Add-Type -AssemblyName System.IO.Compression.FileSystem
$author = [IO.Compression.ZipFile]::Open($destinationPath, [IO.Compression.ZipArchiveMode]::Create, [Text.Encoding]::UTF8)
try {
    foreach ($name in $entries.Keys) {
        if ($name -ceq $configName) {
            $stream = $author.CreateEntry($name).Open()
            try { $stream.Write($configBytes, 0, $configBytes.Length) }
            finally { $stream.Dispose() }
            continue
        }
        $file = Get-Item -LiteralPath $entries[$name]
        if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "不允许使用链接文件 $name" }
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($author, $file.FullName, $name, [IO.Compression.CompressionLevel]::Optimal)
    }
} finally { $author.Dispose() }
$reader = [IO.Compression.ZipFile]::OpenRead($destinationPath)
try {
    if ($reader.Entries.Count -ne $entries.Count) { throw '压缩包文件数量错误。' }
    foreach ($name in $entries.Keys) {
        $inputStream = $reader.GetEntry($name).Open()
        try { $actual = (Get-FileHash -InputStream $inputStream -Algorithm SHA256).Hash }
        finally { $inputStream.Dispose() }
        if ($name -ceq $configName) {
            $memory = [IO.MemoryStream]::new($configBytes)
            try { $expected = (Get-FileHash -InputStream $memory -Algorithm SHA256).Hash }
            finally { $memory.Dispose() }
        } else {
            $expected = (Get-FileHash -LiteralPath $entries[$name] -Algorithm SHA256).Hash
        }
        if ($actual -ne $expected) {
            throw "压缩包内文件校验失败 $name"
        }
    }
} finally { $reader.Dispose() }
Get-FileHash -LiteralPath $destinationPath -Algorithm SHA256
