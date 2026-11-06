# 内存实测：托盘空闲 / 窗口打开 两段采样，给出 PASS/FAIL。
#
# 判定口径：PrivateMemorySize64（私有提交），这是"这程序到底占多少"最诚实的口径；
# WorkingSet 含共享 DLL，只作参考。
#
# 用法：
#   pwsh -File scripts\measure-memory.ps1
#   pwsh -File scripts\measure-memory.ps1 -IdleSeconds 20

[CmdletBinding()]
param(
    [string]$Exe,
    [int]$IdleSeconds = 15,
    [double]$TrayLimitMB = 40.0,
    [double]$WindowLimitMB = 220.0
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# 清掉可能残留的上一轮被测进程（否则 exe 被占用无法覆盖）
Get-Process -Name '定时关机助手' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500

function Resolve-Exe {
    param([string]$Given)
    if ($Given) { return (Resolve-Path $Given).Path }
    foreach ($c in @((Join-Path $root 'dist-portable\定时关机助手\定时关机助手.exe'),
                     (Join-Path $root 'src-tauri\target\release\shutdown-timer.exe'))) {
        if (Test-Path $c) { return (Resolve-Path $c).Path }
    }
    throw '找不到 exe，请先跑 scripts\build-portable.ps1'
}

function Sample-Private {
    param([int]$TargetPid, [datetime]$Since, [int]$Seconds, [string]$Phase)
    $samples = @()
    $deadline = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $deadline) {
        $p = Get-Process -Id $TargetPid -ErrorAction SilentlyContinue
        if (-not $p) { throw "进程在「$Phase」阶段退出" }
        $children = @(Get-Process -Name 'msedgewebview2' -ErrorAction SilentlyContinue |
            Where-Object { $_.StartTime -ge $Since.AddSeconds(-2) })
        $childPrivate = ($children | Measure-Object -Property PrivateMemorySize64 -Sum).Sum
        $samples += [pscustomobject]@{
            Main    = $p.PrivateMemorySize64
            Children = [double]$childPrivate
        }
        Start-Sleep -Seconds 3
    }
    $mainMax = ($samples.Main | Measure-Object -Maximum).Maximum / 1MB
    $childMax = ($samples.Children | Measure-Object -Maximum).Maximum / 1MB
    [pscustomobject]@{
        Phase = $Phase
        MainMB = [math]::Round($mainMax, 1)
        ChildMB = [math]::Round($childMax, 1)
        TotalMB = [math]::Round($mainMax + $childMax, 1)
    }
}

$exePath = Resolve-Exe $Exe
$work = Join-Path $root 'target\memtest'
New-Item -ItemType Directory -Force -Path $work | Out-Null
$scratch = Join-Path $work '定时关机助手.exe'
Copy-Item $exePath $scratch -Force
Remove-Item (Join-Path $work 'data') -Recurse -Force -ErrorAction SilentlyContinue

Write-Host "被测程序：$exePath" -ForegroundColor Cyan
Write-Host "隔离目录：$work`n" -ForegroundColor Cyan

$results = @()

# ① 托盘空闲（--minimized：不建 WebView）
$t0 = Get-Date
$p = Start-Process -FilePath $scratch -ArgumentList '--dry-run','--minimized' -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 4
if ($p.HasExited) { throw "托盘模式启动即退出（code $($p.ExitCode)）" }
$results += Sample-Private -TargetPid $p.Id -Since $t0 -Seconds $IdleSeconds -Phase '托盘空闲（无 WebView）'
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 600

# ② 窗口打开（建 WebView + Element Plus）
$t1 = Get-Date
$p2 = Start-Process -FilePath $scratch -ArgumentList '--dry-run' -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 8
if ($p2.HasExited) { throw "窗口模式启动即退出（code $($p2.ExitCode)）" }
$results += Sample-Private -TargetPid $p2.Id -Since $t1 -Seconds $IdleSeconds -Phase '窗口打开（含 WebView2）'
Stop-Process -Id $p2.Id -Force -ErrorAction SilentlyContinue

Write-Host ''
Write-Host '阶段                          主进程MB  子进程MB  合计MB'
Write-Host '---------------------------------------------------------'
foreach ($r in $results) {
    Write-Host ("{0,-28} {1,8:N1} {2,9:N1} {3,8:N1}" -f $r.Phase, $r.MainMB, $r.ChildMB, $r.TotalMB)
}

$fail = @()
$tray = $results | Where-Object { $_.Phase -like '托盘*' } | Select-Object -First 1
$win = $results | Where-Object { $_.Phase -like '窗口*' } | Select-Object -First 1

Write-Host ''
if ($tray -and $tray.TotalMB -le $TrayLimitMB) {
    Write-Host ("PASS  托盘空闲合计 {0:N1} MB <= {1:N1} MB" -f $tray.TotalMB, $TrayLimitMB) -ForegroundColor Green
} else {
    Write-Host ("FAIL  托盘空闲合计超过 {0:N1} MB" -f $TrayLimitMB) -ForegroundColor Red
    $fail += 'tray'
}
if ($win -and $win.TotalMB -le $WindowLimitMB) {
    Write-Host ("PASS  窗口打开合计 {0:N1} MB <= {1:N1} MB" -f $win.TotalMB, $WindowLimitMB) -ForegroundColor Green
} else {
    Write-Host ("FAIL  窗口打开合计超过 {0:N1} MB" -f $WindowLimitMB) -ForegroundColor Red
    $fail += 'window'
}

if ($fail.Count -gt 0) { exit 1 }
exit 0
