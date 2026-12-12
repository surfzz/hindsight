param([switch]$SkipApp)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'env.ps1')
$root = Split-Path $PSScriptRoot -Parent
function Need-Success($what) { if ($LASTEXITCODE -ne 0) { throw "$what failed." } }

Push-Location $root
try {
    $version = (Get-Content 'src-tauri\tauri.conf.json' -Raw | ConvertFrom-Json).version
    $ffmpeg = 'src-tauri\binaries\ffmpeg'
    if (-not (Test-Path "$ffmpeg\ffmpeg.exe")) { & (Join-Path $PSScriptRoot 'fetch-ffmpeg.ps1') }
    if (-not $SkipApp) {
        npx tauri build; Need-Success 'Building the app'
    }
    cargo build --release -p hindsight-setup; Need-Success 'Building the installer'
    $out = Join-Path $env:CARGO_TARGET_DIR 'release'
    New-Item -ItemType Directory -Force release | Out-Null
    $setup = Join-Path $root "release\Hindsight-Setup-$version.exe"
    & "$out\hindsight-pack.exe" "$out\hindsight-setup.exe" $setup `
        "hindsight.exe=$out\hindsight.exe" `
        "WebView2Loader.dll=$out\WebView2Loader.dll" `
        "ffmpeg/ffmpeg.exe=$root\$ffmpeg\ffmpeg.exe" `
        "ffmpeg/LICENSE.txt=$root\$ffmpeg\LICENSE.txt" `
        "licenses/distortion-waves.txt=$root\third-party\distortion-waves\LICENSE" `
        "LICENSE.txt=$root\LICENSE"
    Need-Success 'Packing'
    $hash = (Get-FileHash $setup -Algorithm SHA256).Hash
    Write-Host "`n$setup`nSHA-256 $hash" -ForegroundColor Green
}
finally { Pop-Location }
