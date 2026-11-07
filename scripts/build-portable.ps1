# 一键产出便携版：dist-portable\定时关机助手\
#
# 处理本机三个硬约束：
#   1. cargo 无法联网 -> 全程 CARGO_NET_OFFLINE=true，只用本地缓存
#   2. rustc 不在 PATH -> 显式把 %USERPROFILE%\.cargo\bin 加入 PATH（否则 libc 等
#      build script 里调用 `rustc --version` 会失败）
#   3. npm/pnpm 缓存默认在项目外 -> 全部重定向到项目内

$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

Write-Host "==> 准备环境变量" -ForegroundColor Cyan
$env:CARGO_HOME = Join-Path $env:USERPROFILE ".cargo"
$env:RUSTUP_HOME = Join-Path $env:USERPROFILE ".rustup"
$env:PATH = "$env:CARGO_HOME\bin;$env:PATH"
$cargo = Join-Path $env:CARGO_HOME "bin\cargo.exe"
if (-not (Test-Path $cargo)) { throw "找不到 cargo：$cargo" }

$env:CARGO_NET_OFFLINE = "true"
$env:CARGO_INCREMENTAL = "0"
$env:npm_config_cache = Join-Path $root ".npm-cache"
$env:PNPM_HOME = Join-Path $root ".pnpm-home"
$storeDir = Join-Path $root ".pnpm-store"
# ★ esbuild / vite 的临时文件默认写到 %TEMP%，本机该目录偶发「Access is denied」
#   导致 vite build 在删除临时文件时失败。统一重定向到项目内 .tmp\ 即可稳定。
$tmpDir = Join-Path $root ".tmp"
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
$env:TEMP = $tmpDir
$env:TMP = $tmpDir

Write-Host "==> 安装前端依赖" -ForegroundColor Cyan
pnpm install --store-dir $storeDir
if ($LASTEXITCODE -ne 0) { throw "pnpm install 失败" }

Write-Host "==> 前端类型检查（vue-tsc 严格模式）" -ForegroundColor Cyan
pnpm typecheck
if ($LASTEXITCODE -ne 0) { throw "类型检查失败" }

Write-Host "==> 构建前端（Vite）" -ForegroundColor Cyan
pnpm build
if ($LASTEXITCODE -ne 0) { throw "前端构建失败" }

Write-Host "==> 单元测试" -ForegroundColor Cyan
& $cargo test --offline --features custom-protocol --lib --manifest-path (Join-Path $root "src-tauri\Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "单元测试失败" }

# ★ 必须带 --features custom-protocol：否则 Tauri 判定开发模式，窗口去连
#   devUrl（localhost:1420）而不是内嵌资源，界面白屏。
Write-Host "==> 构建 Rust（release, 离线, custom-protocol）" -ForegroundColor Cyan
& $cargo build --release --offline --features custom-protocol --manifest-path (Join-Path $root "src-tauri\Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "Rust 构建失败" }

Write-Host "==> 组装便携目录" -ForegroundColor Cyan
$outDir = Join-Path $root "dist-portable\定时关机助手"

$running = @(Get-Process -Name '定时关机助手' -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    throw ("「定时关机助手」正在运行（pid={0}），无法替换 exe。请先从托盘退出，再重新构建。" -f (($running | ForEach-Object { $_.Id }) -join ','))
}

New-Item -ItemType Directory -Force -Path $outDir | Out-Null
Remove-Item (Join-Path $outDir "定时关机助手.exe") -Force -ErrorAction SilentlyContinue

# cargo 产物名取自 package name，不是 productName
$srcExe = Join-Path $root "src-tauri\target\release\shutdown-timer.exe"
if (-not (Test-Path $srcExe)) { throw "找不到构建产物：$srcExe" }
Copy-Item $srcExe (Join-Path $outDir "定时关机助手.exe") -Force

# 当前工作区带 Low Mandatory Level，继承该标记的 exe 会以低完整性运行，
# 导致托盘被 UIPI 拒绝（err=5）、电源权限无法启用（err=1314）。
# 只修正交付 exe 的标记，不改工作区目录；日常运行也建议放到桌面等普通目录。
$shippedExe = Join-Path $outDir "定时关机助手.exe"
& icacls $shippedExe /setintegritylevel Medium | Out-Null
if ($LASTEXITCODE -ne 0) {
    Write-Warning "无法把交付 exe 设为 Medium 完整性；请移到普通目录后再运行。"
}

$manualSrc = Join-Path $root "packaging\使用说明.txt"
if (-not (Test-Path $manualSrc)) { throw "找不到使用说明：$manualSrc" }
Copy-Item $manualSrc (Join-Path $outDir "使用说明.txt") -Force

Write-Host "==> 完成" -ForegroundColor Green
$exeInfo = Get-Item (Join-Path $outDir "定时关机助手.exe")
$total = (Get-ChildItem $outDir -Recurse -File | Measure-Object -Property Length -Sum).Sum
Write-Host ("  目录 : {0}" -f $outDir)
Write-Host ("  exe  : {0}  ({1:N2} MB)" -f $exeInfo.Name, ($exeInfo.Length / 1MB))
Write-Host ("  合计 : {0:N2} MB" -f ($total / 1MB))
