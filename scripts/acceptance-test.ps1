# 验收冒烟：单元测试 + 便携版启动存活 + 日志检查 + 手工清单打印。
#
# 真实的「到点执行 / 提醒窗取消」请按打印的手工清单在本机走一遍（用 --dry-run）。
# 本脚本绝不真实关机。

[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

Write-Host '==> 1/4 Rust 单元测试' -ForegroundColor Cyan
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_NET_OFFLINE = 'true'
& "$env:USERPROFILE\.cargo\bin\cargo.exe" test --offline --features custom-protocol --lib --manifest-path (Join-Path $root 'src-tauri\Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw '单元测试失败' }

Write-Host '==> 2/4 前端类型检查' -ForegroundColor Cyan
pnpm typecheck
if ($LASTEXITCODE -ne 0) { throw '类型检查失败' }

$exe = Join-Path $root 'dist-portable\定时关机助手\定时关机助手.exe'
if (-not (Test-Path $exe)) { throw "找不到便携 exe，请先跑 scripts\build-portable.ps1" }

$work = Join-Path $root 'target\acceptance'
New-Item -ItemType Directory -Force -Path $work | Out-Null
$scratch = Join-Path $work '定时关机助手.exe'
Copy-Item $exe $scratch -Force
Remove-Item (Join-Path $work 'data') -Recurse -Force -ErrorAction SilentlyContinue

Write-Host '==> 3/4 启动存活（--dry-run --minimized）' -ForegroundColor Cyan
$p = Start-Process -FilePath $scratch -ArgumentList '--dry-run','--minimized' -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 6
if ($p.HasExited) { throw "程序启动后立即退出（code $($p.ExitCode)）" }

$log = Join-Path $work 'data\shutdown-timer.log'
if (-not (Test-Path $log)) { throw '没有生成日志文件' }
$content = Get-Content $log -Raw
if ($content -notmatch '启动') { throw '日志里没有启动记录' }
Write-Host '    进程存活，日志已生成。' -ForegroundColor Green
Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue

Write-Host '==> 4/4 手工验收清单（用 --dry-run 启动后再走一遍）' -ForegroundColor Cyan
@'
  [ ] 创建 20 秒倒计时 → 顶部月蚀盘开始倒计时
  [ ] 到 T-10s 弹出原生提醒窗（默认提前 60s 可调，测试时改小）
  [ ] 点「取消」→ 日志出现 cancelled，未执行
  [ ] 再建一个不取消 → 到点日志出现 fired（dry-run 不真实关机）
  [ ] 暂停/继续：剩余时间连续
  [ ] 每日任务：设明天某时刻，重启程序后仍存在且下次触发正确
  [ ] 重复双击 exe → 只有单实例，旧窗口被唤起
  [ ] 设置页切「开机自启」→ 注册表 HKCU Run 值正确
  [ ] 关闭窗口 → 收进托盘；托盘态内存见 scripts\measure-memory.ps1
  [ ] 真实关机/重启/睡眠/休眠/注销各在本机确认一次（先存盘）
'@ | Write-Host

Write-Host '冒烟通过。' -ForegroundColor Green
