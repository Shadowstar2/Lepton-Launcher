# Builds Lepton Launcher release binaries and packages LeptonLauncher-Setup.exe via Inno Setup.
$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot
try {
    Write-Host "==> Building release workspace binaries..." -ForegroundColor Cyan
    cargo build --release --workspace
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release --workspace failed with exit code $LASTEXITCODE"
    }

    $LauncherExe = Join-Path $RepoRoot "target\release\lepton-launcher.exe"
    $DaemonExe = Join-Path $RepoRoot "target\release\lepton-daemon.exe"
    foreach ($bin in @($LauncherExe, $DaemonExe)) {
        if (-not (Test-Path $bin)) {
            throw "Expected release binary not found: $bin"
        }
    }

    Write-Host "==> Locating Inno Setup compiler (ISCC.exe)..." -ForegroundColor Cyan
    $IsccPath = $null
    $FromPath = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($FromPath) {
        $IsccPath = $FromPath.Source
    } else {
        $Candidates = @(
            "C:\Program Files (x86)\Inno Setup 7\ISCC.exe",
            "C:\Program Files\Inno Setup 7\ISCC.exe"
        )
        foreach ($candidate in $Candidates) {
            if (Test-Path $candidate) {
                $IsccPath = $candidate
                break
            }
        }
    }

    if (-not $IsccPath) {
        Write-Error "ISCC.exe was not found on PATH or in standard Inno Setup 7 directories. Install it with:`n  winget install --id JRSoftware.InnoSetup.7 -e"
        exit 1
    }

    Write-Host "==> Compiling installer using: $IsccPath" -ForegroundColor Cyan
    $IssFile = Join-Path $PSScriptRoot "lepton-launcher.iss"
    & $IsccPath $IssFile
    if ($LASTEXITCODE -ne 0) {
        throw "ISCC.exe failed with exit code $LASTEXITCODE"
    }

    $OutputExe = Join-Path $RepoRoot "target\installer\LeptonLauncher-Setup.exe"
    if (-not (Test-Path $OutputExe)) {
        throw "Installer compilation finished, but expected output was not found: $OutputExe"
    }

    $Info = Get-Item $OutputExe
    $SizeMB = [Math]::Round($Info.Length / 1MB, 2)
    Write-Host "==> Installer created successfully:" -ForegroundColor Green
    Write-Host "    Path: $($Info.FullName)"
    Write-Host "    Size: $($Info.Length) bytes ($SizeMB MB)"
} finally {
    Pop-Location
}
