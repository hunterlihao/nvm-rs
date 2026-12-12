# 生成便携版：编译前端和四个程序，按运行所需的结构组装到 dist-portable。
# 用法：pwsh -File scripts\package-portable.ps1
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# 本机的 cargo 代理行为异常，优先使用工具链目录中的真实 cargo 与 rustfmt
$toolchain = Join-Path $env:USERPROFILE '.rustup\toolchains\stable-x86_64-pc-windows-msvc\bin'
if (Test-Path (Join-Path $toolchain 'cargo.exe')) {
    $env:PATH = "$toolchain;$env:USERPROFILE\.cargo\bin;$env:PATH"
    $cargo = Join-Path $toolchain 'cargo.exe'
} else {
    $cargo = 'cargo'
}
$env:CARGO_TERM_COLOR = 'never'

Write-Host '[1/3] 构建前端'
npm run build
if ($LASTEXITCODE -ne 0) { throw '前端构建失败' }

Write-Host '[2/3] 编译 Rust 程序'
& $cargo build --release --offline -p nvm-rs -p nvm-rs-shim-node -p nvm-rs-shim-proxy -p nvm-rs-gui --features nvm-rs-gui/custom-protocol
if ($LASTEXITCODE -ne 0) { throw 'Rust 编译失败' }

Write-Host '[3/3] 组装便携包'
$out = Join-Path $root 'dist-portable'
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Path $out | Out-Null
New-Item -ItemType Directory -Path (Join-Path $out '.bin') | Out-Null

$release = Join-Path $root 'target\release'
Copy-Item (Join-Path $release 'nvm-rs.exe') $out
Copy-Item (Join-Path $release 'nvm-rs-gui.exe') $out
Copy-Item (Join-Path $release 'node.exe') (Join-Path $out '.bin')
Copy-Item (Join-Path $release 'proxy.exe') (Join-Path $out '.bin')

$size = (Get-ChildItem $out -Recurse -File | Measure-Object -Property Length -Sum).Sum
Write-Host ("便携包已生成：{0}（{1:N1} MB）" -f $out, ($size / 1MB))

# 额外压缩成 zip，方便分发
$version = (Get-Content (Join-Path $root 'package.json') -Raw | ConvertFrom-Json).version
$zip = Join-Path $root ("nvm-rs-portable-{0}-x64.zip" -f $version)
if (Test-Path $zip) { Remove-Item $zip -Force }
Add-Type -AssemblyName System.IO.Compression.FileSystem
[System.IO.Compression.ZipFile]::CreateFromDirectory(
    $out, $zip, [System.IO.Compression.CompressionLevel]::Optimal, $false)
$zipSize = (Get-Item $zip).Length
Write-Host ("压缩包已生成：{0}（{1:N1} MB）" -f $zip, ($zipSize / 1MB))
Write-Host '首次运行：解压后双击 nvm-rs-gui.exe，或在命令行执行 nvm-rs.exe install lts'
