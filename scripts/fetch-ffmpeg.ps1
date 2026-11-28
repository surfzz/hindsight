$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$version = '9.1'
$sha256 = 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd'
$url = "https://github.com/GyanD/codexffmpeg/releases/download/$version/ffmpeg-$version-essentials_build.zip"

$root = Split-Path $PSScriptRoot -Parent
$target = Join-Path $root 'src-tauri\binaries\ffmpeg'
$work = Join-Path $env:TEMP "hindsight-ffmpeg-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Force $work | Out-Null
try {
    $zip = Join-Path $work 'ffmpeg.zip'
    Write-Host "Downloading FFmpeg $version (113 MB)"
    Invoke-WebRequest $url -OutFile $zip -UseBasicParsing
    $actual = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    if ($actual -ne $sha256) { throw "Checksum mismatch: expected $sha256, got $actual" }
    Expand-Archive $zip -DestinationPath $work
    $from = Join-Path $work "ffmpeg-$version-essentials_build"
    New-Item -ItemType Directory -Force $target | Out-Null
    Copy-Item (Join-Path $from 'bin\ffmpeg.exe') $target -Force
    Copy-Item (Join-Path $from 'LICENSE') (Join-Path $target 'LICENSE.txt') -Force
    Write-Host "FFmpeg is in $target"
}
finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
