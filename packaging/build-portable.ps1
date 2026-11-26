param(
    [switch]$SkipBuild,
    [string]$Configuration = "release"
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot

try {
    $CargoCmd = Get-Command cargo -ErrorAction SilentlyContinue
    if ($null -ne $CargoCmd) {
        $CargoExe = $CargoCmd.Source
    } else {
        $CargoExe = Join-Path $env:USERPROFILE ".cargo\bin\cargo.exe"
        if (-not (Test-Path $CargoExe)) {
            throw "cargo executable not found on PATH or at $CargoExe."
        }
    }

    if (-not $SkipBuild) {
        Write-Host "Building Universal Recorder ($Configuration)..."
        if ($Configuration -eq "release") {
            & $CargoExe build --release -j 1
        } else {
            & $CargoExe build -j 1
        }
        if ($LASTEXITCODE -ne 0) {
            throw "Cargo build failed with exit code $LASTEXITCODE."
        }
    }

    $TargetExe = Join-Path $RepoRoot "target\$Configuration\universal-recorder.exe"
    $RequiredFiles = @(
        $TargetExe,
        (Join-Path $RepoRoot "bin\ffmpeg.exe"),
        (Join-Path $RepoRoot "bin\ffprobe.exe"),
        (Join-Path $RepoRoot "bin\licenses\ffmpeg-LICENSE.txt"),
        (Join-Path $RepoRoot "bin\licenses\ffmpeg-README.txt"),
        (Join-Path $RepoRoot "docs\ffmpeg-licensing.md"),
        (Join-Path $RepoRoot "assets\icon.ico")
    )

    foreach ($file in $RequiredFiles) {
        if (-not (Test-Path $file)) {
            throw "Required packaging artifact missing: $file"
        }
    }

    $DistDir = Join-Path $RepoRoot "dist"
    $StageDir = Join-Path $DistDir "UniversalRecorder"
    $ZipPath = Join-Path $DistDir "UniversalRecorder-win64-portable.zip"

    if (Test-Path $StageDir) {
        Remove-Item -Recurse -Force $StageDir
    }
    if (Test-Path $ZipPath) {
        Remove-Item -Force $ZipPath
    }

    New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "bin\licenses") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "docs") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $StageDir "assets") | Out-Null

    Copy-Item -Path $TargetExe -Destination (Join-Path $StageDir "UniversalRecorder.exe") -Force
    Copy-Item -Path (Join-Path $RepoRoot "bin\ffmpeg.exe") -Destination (Join-Path $StageDir "bin\ffmpeg.exe") -Force
    Copy-Item -Path (Join-Path $RepoRoot "bin\ffprobe.exe") -Destination (Join-Path $StageDir "bin\ffprobe.exe") -Force
    Copy-Item -Path (Join-Path $RepoRoot "bin\licenses\*") -Destination (Join-Path $StageDir "bin\licenses\") -Recurse -Force
    Copy-Item -Path (Join-Path $RepoRoot "docs\ffmpeg-licensing.md") -Destination (Join-Path $StageDir "docs\ffmpeg-licensing.md") -Force
    Copy-Item -Path (Join-Path $RepoRoot "assets\icon.ico") -Destination (Join-Path $StageDir "assets\icon.ico") -Force

    Write-Host "Creating portable ZIP archive at $ZipPath..."
    Compress-Archive -Path $StageDir -DestinationPath $ZipPath -Force

    if (-not (Test-Path $ZipPath)) {
        throw "Failed to create portable archive: $ZipPath"
    }
    $ZipInfo = Get-Item $ZipPath
    if ($ZipInfo.Length -le 0) {
        throw "Portable archive is empty: $ZipPath"
    }
    Write-Host ("Portable ZIP ready: {0} ({1:N2} MB)" -f $ZipPath, ($ZipInfo.Length / 1MB))

    # Optional Inno Setup 6 installer compilation
    $IsccPath = $null
    $IsccCmd = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($null -ne $IsccCmd) {
        $IsccPath = $IsccCmd.Source
    } else {
        $CandidatePaths = @(
            "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
            "${env:ProgramFiles}\Inno Setup 6\ISCC.exe",
            "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
        )
        foreach ($candidate in $CandidatePaths) {
            if (Test-Path $candidate) {
                $IsccPath = $candidate
                break
            }
        }
    }

    if ($null -ne $IsccPath) {
        Write-Host "Inno Setup compiler found at $IsccPath. Building installer..."
        & $IsccPath (Join-Path $RepoRoot "packaging\UniversalRecorder.iss")
        if ($LASTEXITCODE -ne 0) {
            throw "ISCC.exe failed with exit code $LASTEXITCODE."
        }
    } else {
        Write-Host "INFO: ISCC.exe (Inno Setup 6) not installed; skipping .exe installer build. Portable ZIP succeeded."
    }
}
finally {
    Pop-Location
}
