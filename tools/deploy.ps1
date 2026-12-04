# Builds DeepL Rust, closes the running copy, installs the new one and starts it in the tray.
#
#   tools/deploy.ps1            build release, install, start
#   tools/deploy.ps1 -NoBuild   install target/release as it is
#
# The installed copy lives in %LOCALAPPDATA%\Programs\DeepL Rust, so `cargo build` never fights a
# running exe, and the auto-update replaces that file in place.
param([switch]$NoBuild)
$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\DeepL Rust'
$installed = Join-Path $installDir 'deepl-rust.exe'
$built = Join-Path $root 'target\release\deepl-rust.exe'

if (-not $NoBuild) {
    Push-Location $root
    try {
        cargo build --release -p deepl-rust
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
    } finally { Pop-Location }
}

# Ask any running copy to quit the way its tray menu would (tray icon removed, history saved).
#   WMI is sometimes unavailable (a broken repository, a restricted shell): Get-Process then.
try {
    $running = Get-CimInstance Win32_Process -Filter "Name = 'deepl-rust.exe'" -ErrorAction Stop |
        ForEach-Object { [pscustomobject]@{ ExecutablePath = $_.ExecutablePath } }
} catch {
    $running = Get-Process -Name 'deepl-rust' -ErrorAction SilentlyContinue |
        ForEach-Object { [pscustomobject]@{ ExecutablePath = $_.Path } }
}
if ($running) {
    $quitter = ($running | Select-Object -First 1).ExecutablePath
    if (-not $quitter) { $quitter = $built }
    Start-Process -FilePath $quitter -ArgumentList '--quit' -WindowStyle Hidden -Wait
    $deadline = (Get-Date).AddSeconds(10)
    while ((Get-Process -Name 'deepl-rust' -ErrorAction SilentlyContinue) -and (Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 200
    }
    Get-Process -Name 'deepl-rust' -ErrorAction SilentlyContinue | Stop-Process -Force
}

New-Item -ItemType Directory -Force $installDir | Out-Null
Copy-Item $built $installed -Force
Start-Process -FilePath $installed -ArgumentList '--background' -WorkingDirectory $installDir
$version = (Get-Item $installed).VersionInfo.ProductVersion
Write-Output "installed $version -> $installed"
