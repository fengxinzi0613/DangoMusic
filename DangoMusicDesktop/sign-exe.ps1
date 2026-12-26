# 给 Dango Music 的 jpackage exe 签名，去掉 SmartScreen 的"已保护你的电脑"弹窗。
#
# 为什么这么绕：jpackage 生成的 launcher 里 Authenticode 目录（PE DataDirectory[4]）
# 指向的位置是无效的（441344+10072 落在 .rsrc 节中间），Set-AuthenticodeSignature
# 直接签会报 "%1 不是有效的 Win32 应用程序"(ERROR_BAD_EXE_FORMAT)。先把那个目录清零再签就正常。
#
# 证书：自签名代码签名证书，已导入 LocalMachine\Root 和 LocalMachine\TrustedPublisher。
# 换机器时要重新生成证书、重新导入两个证书库，否则 SmartScreen 还会拦。

param(
    [string]$Exe = "$PSScriptRoot\..\鱼片的文件\Dango Music\Dango Music.exe",
    [string]$Thumbprint = "7C8C41212A5657703B01E66E622A9F3F82162ECD"
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path $Exe)) { throw "找不到 exe: $Exe" }

# 1. 清零 Authenticode 目录 + PE 校验和
$bytes = [IO.File]::ReadAllBytes($Exe)
$pe = [BitConverter]::ToInt32($bytes, 0x3c)
$magic = [BitConverter]::ToUInt16($bytes, $pe + 24)
$dataDir = $pe + 24 + $(if ($magic -eq 0x20b) { 112 } else { 96 })
$secDir = $dataDir + 32
[BitConverter]::GetBytes([int]0).CopyTo($bytes, $secDir)
[BitConverter]::GetBytes([int]0).CopyTo($bytes, $secDir + 4)
$checksum = $pe + 24 + 64
[BitConverter]::GetBytes([int]0).CopyTo($bytes, $checksum)
[IO.File]::WriteAllBytes($Exe, $bytes)
Write-Host "已清零 Authenticode 目录: $Exe"

# 2. 签名
$cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Thumbprint -eq $Thumbprint }
if (-not $cert) { throw "找不到签名证书 $Thumbprint（先跑 New-SelfSignedCertificate 并导入信任）" }
$sig = Set-AuthenticodeSignature -FilePath $Exe -Certificate $cert
Write-Host ("签名状态: " + $sig.Status + " / " + $sig.StatusMessage)

# 3. 确认信任链
$thumb = $cert.Thumbprint
$inRoot = Get-ChildItem Cert:\LocalMachine\Root | Where-Object { $_.Thumbprint -eq $thumb }
$inTp = Get-ChildItem Cert:\LocalMachine\TrustedPublisher | Where-Object { $_.Thumbprint -eq $thumb }
Write-Host ("证书在 Root: " + [bool]$inRoot + " / TrustedPublisher: " + [bool]$inTp)
