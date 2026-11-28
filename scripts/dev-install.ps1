<#
.SYNOPSIS
  Builds ELIV (web UI + eliv.exe + eliv-desktop.exe), copies binaries to
  %LOCALAPPDATA%\eliv\bin, and creates a Start Menu shortcut for single-click launch.

.EXAMPLE
  .\scripts\dev-install.ps1
  .\scripts\dev-install.ps1 -Launch
  .\scripts\dev-install.ps1 -SkipWebBuild
#>
[CmdletBinding()]
param(
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA 'eliv\bin'),
    [switch]$SkipWebBuild,
    [switch]$NoShortcut,
    [switch]$Launch
)

$ErrorActionPreference = 'Stop'
$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

if (-not $SkipWebBuild) {
    Write-Host '==> Building web UI (embedded into eliv.exe)...' -ForegroundColor Cyan
    Push-Location (Join-Path $RepoRoot 'web')
    try {
        pnpm run build
        if ($LASTEXITCODE -ne 0) { throw "pnpm run build failed ($LASTEXITCODE)" }
    } finally {
        Pop-Location
    }
}

Write-Host '==> Building eliv.exe (release)...' -ForegroundColor Cyan
Push-Location $RepoRoot
try {
    cargo build --release --bin eliv
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release --bin eliv failed ($LASTEXITCODE)" }

    Write-Host '==> Building eliv-desktop.exe (release)...' -ForegroundColor Cyan
    cargo build --release --manifest-path desktop/Cargo.toml
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release --manifest-path desktop/Cargo.toml failed ($LASTEXITCODE)" }
} finally {
    Pop-Location
}

$ElivSrc = Join-Path $RepoRoot 'target\release\eliv.exe'
$DesktopSrc = Join-Path $RepoRoot 'desktop\target\release\eliv-desktop.exe'
if (-not (Test-Path $ElivSrc)) { throw "Missing built binary: $ElivSrc" }
if (-not (Test-Path $DesktopSrc)) { throw "Missing built binary: $DesktopSrc" }

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

$ElivDst = Join-Path $InstallDir 'eliv.exe'
$DesktopDst = Join-Path $InstallDir 'eliv-desktop.exe'
$IconSrc = Join-Path $RepoRoot 'desktop\icons\128x128.png'
$IconDst = Join-Path $InstallDir 'eliv-icon.png'

try {
    Copy-Item -Force -Path $ElivSrc -Destination $ElivDst
    Copy-Item -Force -Path $DesktopSrc -Destination $DesktopDst
    if (Test-Path $IconSrc) {
        Copy-Item -Force -Path $IconSrc -Destination $IconDst
    }
} catch {
    throw "Could not overwrite binaries in $InstallDir. Quit ELIV from the system tray first, then re-run this script. Details: $($_.Exception.Message)"
}

# Register per-user Windows AppUserModelId so native toast notifications display under "ELIV".
$AumidKey = 'HKCU:\Software\Classes\AppUserModelId\io.github.augustas-alminas.eliv'
New-Item -Path $AumidKey -Force | Out-Null
Set-ItemProperty -Path $AumidKey -Name 'DisplayName' -Value 'ELIV'
Set-ItemProperty -Path $AumidKey -Name 'IconBackgroundColor' -Value '0'
if (Test-Path $IconDst) {
    Set-ItemProperty -Path $AumidKey -Name 'IconUri' -Value $IconDst
}

Write-Host "==> Installed binaries to $InstallDir" -ForegroundColor Green

if (-not $NoShortcut) {
    $StartMenuDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
    $ShortcutPath = Join-Path $StartMenuDir 'ELIV.lnk'
    $Shell = New-Object -ComObject WScript.Shell
    $Shortcut = $Shell.CreateShortcut($ShortcutPath)
    $Shortcut.TargetPath = $DesktopDst
    $Shortcut.WorkingDirectory = $InstallDir
    $Shortcut.IconLocation = "$DesktopDst,0"
    $Shortcut.Description = 'ELIV — Execution Layer & Interactive View'
    $Shortcut.Save()
    Write-Host "==> Created Start Menu shortcut: $ShortcutPath" -ForegroundColor Green
    Write-Host '    Open Start -> search "ELIV" -> Pin to taskbar for single-click launch.'
}

if ($Launch) {
    Write-Host '==> Launching ELIV...' -ForegroundColor Cyan
    Start-Process -FilePath $DesktopDst -WorkingDirectory $InstallDir
}
