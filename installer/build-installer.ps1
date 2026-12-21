param(
    [string]$Version,
    [string]$TargetDir
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$app = Join-Path $root 'app/tauri'
$config = Get-Content -LiteralPath (Join-Path $app 'tauri.distribution.conf.json') -Raw | ConvertFrom-Json
if (-not $Version) { $Version = $config.version }
if ($Version -notmatch '^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$') { throw 'Versão inválida.' }
if (-not $TargetDir) { $TargetDir = Join-Path $PSScriptRoot 'build/tauri-target' }
$TargetDir = [IO.Path]::GetFullPath($TargetDir)

$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 não encontrado. Instale com: winget install JRSoftware.InnoSetup' }

$cache = Join-Path $PSScriptRoot '.cache'
[void](New-Item -ItemType Directory -Path $cache -Force)
$bootstrapper = Join-Path $cache 'MicrosoftEdgeWebview2Setup.exe'
if (-not (Test-Path -LiteralPath $bootstrapper -PathType Leaf)) {
    Write-Host 'Obtendo o bootstrapper oficial do Microsoft Edge WebView2...'
    Invoke-WebRequest -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $bootstrapper
}
$signature = Get-AuthenticodeSignature -LiteralPath $bootstrapper
if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch 'CN=Microsoft Corporation(?:,|$)') {
    throw "A assinatura do bootstrapper não é válida ($($signature.Status)). Verifique o arquivo em $cache."
}

$previousVersion = $env:SYSMON_PACKAGE_VERSION
try {
    $env:SYSMON_PACKAGE_VERSION = $Version
    Write-Host "Compilando Sysmon $Version para distribuição..."
    cargo build --manifest-path (Join-Path $app 'Cargo.toml') --release --features distribution --locked --target-dir $TargetDir
    if ($LASTEXITCODE -ne 0) { throw 'cargo build falhou' }
} finally {
    $env:SYSMON_PACKAGE_VERSION = $previousVersion
}

$binary = Join-Path $TargetDir 'release/sysmon-tauri-lab.exe'
if (-not (Test-Path -LiteralPath $binary -PathType Leaf)) { throw 'Executável Tauri não encontrado.' }
Write-Host "Gerando instalador $Version..."
& $iscc "/DAppVersion=$Version" "/DAppBinary=$binary" "/DWebViewBootstrapper=$bootstrapper" (Join-Path $PSScriptRoot 'sysmon.iss')
if ($LASTEXITCODE -ne 0) { throw 'ISCC falhou' }
Write-Host "Pronto: installer\output\Sysmon-Setup-$Version.exe"
