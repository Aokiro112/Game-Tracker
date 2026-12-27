<#
.SYNOPSIS
    One-command Windows installer for Universal Gaming Companion.
.EXAMPLE
    irm https://raw.githubusercontent.com/Aokiro112/Game-Tracker/main/install.ps1 | iex
#>
param(
    [string]$Version = "latest",
    [switch]$Interactive
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Repo = "Aokiro112/Game-Tracker"
$ApiUrl = if ($Version -eq "latest") {
    "https://api.github.com/repos/$Repo/releases/latest"
} else {
    "https://api.github.com/repos/$Repo/releases/tags/$Version"
}

Write-Host "[ugc-install] Checking GitHub Releases ($Version)..." -ForegroundColor Cyan

try {
    $Headers = @{ "User-Agent" = "Universal-Gaming-Companion-Installer" }
    $Release = Invoke-RestMethod -Uri $ApiUrl -Headers $Headers
} catch {
    Write-Host "[ugc-install] ERROR: Could not fetch release from GitHub ($ApiUrl)." -ForegroundColor Red
    Write-Host "Make sure a release tag (e.g. v0.1.0) has been published on GitHub Releases." -ForegroundColor Yellow
    Write-Host "Details: $($_.Exception.Message)" -ForegroundColor DarkGray
    exit 1
}

$Asset = $Release.assets | Where-Object { $_.name -match 'x64-setup\.exe$' } | Select-Object -First 1
if (-not $Asset) {
    $Asset = $Release.assets | Where-Object { $_.name -match '\.exe$' } | Select-Object -First 1
}

if (-not $Asset) {
    Write-Host "[ugc-install] ERROR: No Windows installer (.exe) asset found in release $($Release.tag_name)." -ForegroundColor Red
    exit 1
}

$TempInstaller = Join-Path $env:TEMP $Asset.name
Write-Host "[ugc-install] Downloading $($Asset.name) ($($Release.tag_name))..." -ForegroundColor Cyan
Invoke-WebRequest -Uri $Asset.browser_download_url -OutFile $TempInstaller -UseBasicParsing

try {
    if ($Interactive) {
        Write-Host "[ugc-install] Launching installer UI..." -ForegroundColor Cyan
        $proc = Start-Process -FilePath $TempInstaller -Wait -PassThru
    } else {
        Write-Host "[ugc-install] Installing silently for current user..." -ForegroundColor Cyan
        $proc = Start-Process -FilePath $TempInstaller -ArgumentList "/S" -Wait -PassThru
    }

    if ($proc.ExitCode -ne 0) {
        throw "Installer exited with code $($proc.ExitCode)."
    }

    Write-Host "[ugc-install] Installed successfully! Launch 'Universal Gaming Companion' from your Start Menu." -ForegroundColor Green
} finally {
    if (Test-Path $TempInstaller) {
        Remove-Item $TempInstaller -Force -ErrorAction SilentlyContinue
    }
}
