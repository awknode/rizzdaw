# R-PERF-03/05: run on Windows after T-22, empty profile, no input.
# Leave the window open for visual verification. No project/settings changes.
param([string]$Exe = 'target\release\rizzdaw.exe', [switch]$NullAudio)
$ErrorActionPreference = 'Stop'
$path = (Resolve-Path -LiteralPath $Exe).Path
$info = [Diagnostics.ProcessStartInfo]::new($path)
$info.UseShellExecute = $false
if ($NullAudio) { $info.Arguments = '--null-audio' }
$timer = [Diagnostics.Stopwatch]::StartNew()
$app = [Diagnostics.Process]::Start($info)
try {
    do {
        $app.Refresh()
        if ($app.HasExited -or $timer.Elapsed.TotalSeconds -gt 30) {
            throw 'App exited or timed out before a window responded'
        }
        if ($app.MainWindowHandle -ne [IntPtr]::Zero -and $app.Responding) { break }
        [Threading.Thread]::Sleep(10)
    } while ($true)
    $startup = $timer.Elapsed.TotalSeconds
    Start-Sleep -Seconds 5
    $app.Refresh()
    $cpu = $app.TotalProcessorTime
    $timer.Restart()
    Start-Sleep -Seconds 10
    $app.Refresh()
    $used = ($app.TotalProcessorTime - $cpu).TotalSeconds
    $wall = $timer.Elapsed.TotalSeconds
    if ($app.HasExited -or !$app.Responding) { throw 'App no longer responding' }
    $cores = [Environment]::ProcessorCount
    [pscustomobject]@{
        Executable = $path
        NullAudio = $NullAudio.IsPresent
        FirstResponsiveWindowSeconds = $startup
        IdleWindowSeconds = $wall
        ProcessCpuSeconds = $used
        LogicalProcessors = $cores
        IdleTotalCpuPct = 100.0 * $used / ($wall * $cores)
    }
} finally {
    $app.Dispose()
}
