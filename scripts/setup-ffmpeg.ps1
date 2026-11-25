param(
    [switch]$MirrorTargets = $true
)

$ErrorActionPreference = 'Stop'

$Url = 'https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-essentials_build.zip'
$ExpectedSha256 = '60F467265B1E312373DBCD92200C2618A74850F98D3D078E94296BB3FA2047BA'

$RepoRoot = Split-Path -Parent $PSScriptRoot
$BinDir = Join-Path $RepoRoot 'bin'
$LicenseDir = Join-Path $BinDir 'licenses'
$ZipPath = Join-Path $env:TEMP 'ffmpeg-9.0.2-essentials_build.zip'
$ExtractDir = Join-Path $env:TEMP 'ffmpeg-9.0.2-essentials-extract'

New-Item -ItemType Directory -Force -Path $BinDir, $LicenseDir | Out-Null

$NeedDownload = $true
if (Test-Path $ZipPath) {
    $ExistingHash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToUpperInvariant()
    if ($ExistingHash -eq $ExpectedSha256) {
        Write-Host "Reusing cached SHA256-verified archive: $ZipPath"
        $NeedDownload = $false
    } else {
        Write-Warning "Cached archive SHA256 mismatch ($ExistingHash); re-downloading..."
        Remove-Item -Path $ZipPath -Force
    }
}

if ($NeedDownload) {
    Write-Host "Downloading $Url ..."
    if (Get-Command curl.exe -ErrorAction SilentlyContinue) {
        & curl.exe -fSL --retry 3 -o $ZipPath $Url
        if ($LASTEXITCODE -ne 0) {
            Write-Error "curl.exe download failed with exit code $LASTEXITCODE"
            exit 1
        }
    } else {
        Invoke-WebRequest -Uri $Url -OutFile $ZipPath -UseBasicParsing
    }
}

$ActualHash = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToUpperInvariant()
if ($ActualHash -ne $ExpectedSha256) {
    Write-Error "SHA256 verification FAILED! Expected: $ExpectedSha256, Actual: $ActualHash"
    exit 1
}
Write-Host "SHA256 verified: $ActualHash"

if (Test-Path $ExtractDir) {
    Remove-Item -Path $ExtractDir -Recurse -Force
}
Expand-Archive -Path $ZipPath -DestinationPath $ExtractDir -Force

$PackageRoot = Get-ChildItem -Path $ExtractDir -Directory | Select-Object -First 1
if (-not $PackageRoot) {
    Write-Error "Unexpected archive structure inside $ZipPath"
    exit 1
}

$SrcFfmpeg = Join-Path $PackageRoot.FullName 'bin\ffmpeg.exe'
$SrcFfprobe = Join-Path $PackageRoot.FullName 'bin\ffprobe.exe'
$SrcLicense = Join-Path $PackageRoot.FullName 'LICENSE'
$SrcReadme = Join-Path $PackageRoot.FullName 'README.txt'

foreach ($Required in @($SrcFfmpeg, $SrcFfprobe, $SrcLicense, $SrcReadme)) {
    if (-not (Test-Path $Required)) {
        Write-Error "Missing expected file in archive: $Required"
        exit 1
    }
}

Copy-Item -Path $SrcFfmpeg -Destination (Join-Path $BinDir 'ffmpeg.exe') -Force
Copy-Item -Path $SrcFfprobe -Destination (Join-Path $BinDir 'ffprobe.exe') -Force
Copy-Item -Path $SrcLicense -Destination (Join-Path $LicenseDir 'ffmpeg-LICENSE.txt') -Force
Copy-Item -Path $SrcReadme -Destination (Join-Path $LicenseDir 'ffmpeg-README.txt') -Force

Remove-Item -Path $ExtractDir -Recurse -Force

if ($MirrorTargets) {
    foreach ($Profile in @('debug', 'release')) {
        $TargetBin = Join-Path $RepoRoot "target\$Profile\bin"
        $TargetLicense = Join-Path $TargetBin 'licenses'
        New-Item -ItemType Directory -Force -Path $TargetBin, $TargetLicense | Out-Null
        Copy-Item -Path (Join-Path $BinDir 'ffmpeg.exe') -Destination (Join-Path $TargetBin 'ffmpeg.exe') -Force
        Copy-Item -Path (Join-Path $BinDir 'ffprobe.exe') -Destination (Join-Path $TargetBin 'ffprobe.exe') -Force
        Copy-Item -Path (Join-Path $LicenseDir '*') -Destination $TargetLicense -Force
    }
    Write-Host "Mirrored bin/ and bin/licenses/ into target/debug/bin and target/release/bin."
}

Write-Host "FFmpeg 9.0.2-essentials staging complete."
