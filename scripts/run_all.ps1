# End-to-end check on test-footage/ -> docs/report.md
#   .\scripts\run_all.ps1                         (short + full pairs)
#   $env:PANO_FULL_DIR = 'D:\path\to\full'        (full-match folder elsewhere)
#   $env:PANO_MAX_SECS = 300                      (export only 5 min per pair)
#   $env:PANO_MODEL = 'D:\dev\models\yolo26n.onnx' (also export the broadcast view)
$root = Split-Path $PSScriptRoot -Parent
. (Join-Path $PSScriptRoot 'setup-env.ps1')
Push-Location $root
cargo build --release -p panorama-core
if ($LASTEXITCODE -ne 0) { Pop-Location; exit 1 }
$full = if ($env:PANO_FULL_DIR) { $env:PANO_FULL_DIR } else { Join-Path $root 'test-footage\full' }
$max = if ($env:PANO_MAX_SECS) { $env:PANO_MAX_SECS } else { '0' }
$runArgs = @((Join-Path $root 'test-footage\short'), $full, '--work', (Join-Path $root 'out'), '--report', (Join-Path $root 'docs\report.md'), '--max-secs', $max)
if ($env:PANO_MODEL) { $runArgs += @('--model', $env:PANO_MODEL) }
& (Join-Path $env:CARGO_TARGET_DIR 'release\pano.exe') run-all @runArgs
Pop-Location
