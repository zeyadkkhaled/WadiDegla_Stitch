# Dot-source this file:  . .\scripts\setup-env.ps1
# Points the build at the toolchains under $env:PANO_DEV (default D:\dev).
# Override PANO_DEV before dot-sourcing if your tools live elsewhere.
if (-not $env:PANO_DEV) { $env:PANO_DEV = 'D:\dev' }
$env:RUSTUP_HOME   = Join-Path $env:PANO_DEV 'rustup'
$env:CARGO_HOME    = Join-Path $env:PANO_DEV 'cargo'
$env:FFMPEG_DIR    = Join-Path $env:PANO_DEV 'ffmpeg'
$env:LIBCLANG_PATH = Join-Path $env:PANO_DEV 'llvm\LLVM\bin'
if (-not (Test-Path $env:LIBCLANG_PATH)) { $env:LIBCLANG_PATH = Join-Path $env:PANO_DEV 'llvm\bin' }
$env:CARGO_TARGET_DIR = Join-Path (Split-Path $PSScriptRoot -Parent) "target"
$env:Path = "$env:CARGO_HOME\bin;$env:FFMPEG_DIR\bin;$env:LIBCLANG_PATH;$env:Path"
Write-Host "Panorama env: cargo=$env:CARGO_HOME ffmpeg=$env:FFMPEG_DIR libclang=$env:LIBCLANG_PATH"
$env:CARGO_NET_GIT_FETCH_WITH_CLI = "true"
$env:ORT_DLL = Join-Path $env:PANO_DEV 'ort\bin\onnxruntime.dll'
$env:DML_DLL = Join-Path $env:PANO_DEV 'ort\bin\DirectML.dll'
