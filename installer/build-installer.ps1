param(
    [string]$Version
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not $Version) {
    $m = Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
    $Version = $m.Matches.Groups[1].Value
}

Write-Host "==> Compilando sysmon.exe (release)..."
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw 'cargo build falhou' }

$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 nao encontrado. Instale com: winget install JRSoftware.InnoSetup' }

Write-Host "==> Gerando o instalador $Version..."
& $iscc "/DAppVersion=$Version" (Join-Path $PSScriptRoot 'sysmon.iss')
if ($LASTEXITCODE -ne 0) { throw 'ISCC falhou' }
Write-Host "Pronto: installer\output\Sysmon-Setup-$Version.exe"
