#!/usr/bin/env bash
# End-to-end check on test-footage/ -> docs/report.md
#   PANO_FULL_DIR=/path/to/full PANO_MAX_SECS=300 PANO_MODEL=yolo26n.onnx scripts/run_all.sh
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source "$root/scripts/setup-env.sh"
cd "$root"
cargo build --release -p panorama-core
full="${PANO_FULL_DIR:-$root/test-footage/full}"
extra=()
if [ -n "${PANO_MODEL:-}" ]; then extra+=(--model "$PANO_MODEL"); fi
exe="$CARGO_TARGET_DIR/release/pano"
if [ -f "$exe.exe" ]; then exe="$exe.exe"; fi
"$exe" run-all "$root/test-footage/short" "$full" --work "$root/out" --report "$root/docs/report.md" --max-secs "${PANO_MAX_SECS:-0}" ${extra[@]+"${extra[@]}"}
