# Embedded by install.rs. All paths are data, never PowerShell source.
$ErrorActionPreference = 'Stop'
$target = $env:PCL_UPDATE_TARGET
$staged = $env:PCL_UPDATE_STAGED
$expected = $env:PCL_UPDATE_SHA256
$parentId = [int]$env:PCL_UPDATE_PARENT
$env:PCL_UPDATE_TARGET = $env:PCL_UPDATE_STAGED = $null
$env:PCL_UPDATE_SHA256 = $env:PCL_UPDATE_PARENT = $null
$ready = $false
$log = $null

function Write-UpdateLog([string] $message) {
    # A logging failure must never interrupt rollback.
    try { $log.WriteLine([DateTime]::Now.ToString('s') + ' ' + $message) } catch {}
}

function Read-UpdateHash([IO.Stream] $stream) {
    $hash = [Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($hash.ComputeHash($stream)).Replace('-', '').ToLowerInvariant() }
    finally { $hash.Dispose() }
}

function Get-UpdateHash([string] $path) {
    if ([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) {
        throw "无法使用链接文件 $path"
    }
    $stream = [IO.File]::OpenRead($path)
    try { return Read-UpdateHash $stream }
    finally { $stream.Dispose() }
}

function Start-VerifiedLauncher([string] $digest) {
    # Keep the target read-only through process creation, including after rollback.
    $stream = [IO.File]::OpenRead($target)
    try {
        if ((Read-UpdateHash $stream) -cne $digest) { throw '重启前启动器校验失败' }
        $info = [Diagnostics.ProcessStartInfo]::new()
        $info.UseShellExecute = $false
        $info.FileName = $target
        $info.WorkingDirectory = [IO.Path]::GetDirectoryName($target)
        $process = [Diagnostics.Process]::Start($info)
        if ($null -eq $process) { throw '未能创建启动器进程' }
        return $process
    } finally { $stream.Dispose() }
}

try {
    # Opening the handle before READY prevents a later PID reuse from changing the wait.
    $parent = [Diagnostics.Process]::GetProcessById($parentId)
    $null = $parent.Handle
    if ($parent.MainModule.FileName -ine $target -or $target -ieq $staged -or
        [IO.Path]::GetDirectoryName($target) -ine [IO.Path]::GetDirectoryName($staged)) {
        throw '更新路径与运行中的启动器不匹配'
    }
    $prefix = $target + '.update-' + [Guid]::NewGuid().ToString('N')
    $backup = $prefix + '.bak'
    $log = [IO.StreamWriter]::new([IO.File]::Open($prefix + '.log', 'CreateNew', 'Write', 'Read'), [Text.Encoding]::UTF8)
    $log.AutoFlush = $true
    $original = Get-UpdateHash $target
    if ((Get-UpdateHash $staged) -cne $expected) { throw '更新文件校验失败，请重新下载' }
    Write-UpdateLog "等待启动器退出 $target"
    [Console]::Out.WriteLine('READY')
    [Console]::Out.Flush()
    $ready = $true
    if ([Console]::In.ReadLine() -cne 'GO') { throw '更新已取消' }
    if (!$parent.WaitForExit(60000)) { throw '启动器未退出，已取消更新' }
    if ((Get-UpdateHash $target) -cne $original) { throw '原启动器已变化，已取消更新' }

    try {
        # Use Windows ReplaceFile on the same volume. Never delete the original first.
        if ((Get-UpdateHash $staged) -cne $expected) { throw '更新文件已变化，拒绝安装' }
        [IO.File]::Replace($staged, $target, $backup)
        Write-UpdateLog "已替换启动器，旧版备份 $backup"
        $child = Start-VerifiedLauncher $expected
        if ($child.WaitForExit(3000) -and $child.ExitCode -ne 0) {
            throw "新版启动失败，退出码 $($child.ExitCode)"
        }
        Write-UpdateLog "更新完成 $target"
    } catch {
        Write-UpdateLog "安装失败 $($_.Exception.Message)"
        if ([IO.File]::Exists($backup)) {
            if ((Get-UpdateHash $backup) -cne $original) { throw '旧版备份校验失败，请手动恢复' }
            if ([IO.File]::Exists($target)) {
                [IO.File]::Replace($backup, $target, $prefix + '.failed')
            } else {
                [IO.File]::Move($backup, $target)
            }
            Write-UpdateLog "已还原旧版 $target"
        }
        $null = Start-VerifiedLauncher $original
        Write-UpdateLog '已重启旧版'
        exit 1
    }
} catch {
    $message = $_.Exception.Message
    Write-UpdateLog "更新中止 $message"
    if (!$ready) {
        [Console]::Out.WriteLine('ERROR ' + [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($message)))
        [Console]::Out.Flush()
    }
    exit 1
} finally {
    if ($null -ne $log) { $log.Dispose() }
}
