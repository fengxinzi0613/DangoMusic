# 构建 Dango Music Rust（细节见 README 的「构建」一节）
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot      # D:\大肥鱼的工作区
$dotSourced = $MyInvocation.InvocationName -eq '.'
$createdSubst = $false
if (-not (Test-Path 'X:\DangoMusicRust\Cargo.toml')) {
    subst.exe X: "$root"
    $createdSubst = $true
}
if (-not (Test-Path 'X:\DangoMusicRust\Cargo.toml')) { throw 'subst X: 失败' }

$env:CARGO_HOME = Join-Path $root 'tools\rust\cargo'
$env:RUSTUP_HOME = 'D:\dango-rustup'
$env:PATH = "D:\dango-rustup\toolchains\stable-x86_64-pc-windows-gnu\bin;C:\mingw64\bin;$env:PATH"
$env:TMP = 'X:\tmp'
$env:TEMP = 'X:\tmp'

Set-Location 'X:\DangoMusicRust'
try {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build 失败: $LASTEXITCODE" }
    Write-Host 'ok: D:\大肥鱼的工作区\DangoMusicRust\target\release\dango-music-rust.exe'
} finally {
    # 直接运行（不是 . .\build.ps1 点源）时，把临时挂的 X 盘收掉
    if ($createdSubst -and -not $dotSourced) {
        Set-Location $root
        subst.exe X: /D | Out-Null
    }
}
