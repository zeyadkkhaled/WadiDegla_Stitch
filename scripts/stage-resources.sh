#!/usr/bin/env bash
# Copy runtime files into app/src-tauri/resources/bin so Tauri bundles them
# next to the executable:
#   - FFmpeg shared libraries + ffmpeg/ffprobe executables
#   - ONNX Runtime (+ DirectML.dll on Windows) when ORT_LIB / ORT_DLL / DML_DLL are set
#   - the YOLO model (MODEL_PATH, default $PANO_DEV/models/yolo26n.onnx)
# Mirrors what reco's release.yml packages.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dest="$root/app/src-tauri/resources/bin"
rm -rf "$dest"
mkdir -p "$dest"

case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*)
    ff="${FFMPEG_DIR:?set FFMPEG_DIR (source scripts/setup-env.sh)}"
    cp "$ff"/bin/*.dll "$dest/"
    cp "$ff"/bin/ffmpeg.exe "$ff"/bin/ffprobe.exe "$dest/"
    [ -n "${ORT_DLL:-}" ] && cp "$ORT_DLL" "$dest/onnxruntime.dll"
    [ -n "${DML_DLL:-}" ] && cp "$DML_DLL" "$dest/DirectML.dll"
    ;;
  Darwin)
    # Homebrew ffmpeg CLI tools; the dylibs are made relocatable by
    # scripts/macos-bundle-dylibs.sh after the .app is built.
    cp "$(command -v ffmpeg)" "$(command -v ffprobe)" "$dest/"
    [ -n "${ORT_LIB:-}" ] && cp "$ORT_LIB" "$dest/libonnxruntime.dylib"
    ;;
  *)
    cp "$(command -v ffmpeg)" "$(command -v ffprobe)" "$dest/" ;;
esac

model="${MODEL_PATH:-${PANO_DEV:-D:/dev}/models/yolo26n.onnx}"
if [ -f "$model" ]; then
  cp "$model" "$dest/yolo26n.onnx"
  # Apple-chip Macs: split model (Core ML backbone + CPU head), made by scripts/split-yolo-head.py.
  for part in backbone head; do
    [ -f "${model%.onnx}.$part.onnx" ] && cp "${model%.onnx}.$part.onnx" "$dest/yolo26n.$part.onnx"
  done
else
  echo "warning: model not found at $model - broadcast view will be unavailable" >&2
fi
cp "$root/LICENSE" "$dest/LICENSE.txt"
cp "$root/NOTICE.md" "$dest/NOTICE.md"
echo "staged $(ls "$dest" | wc -l) files into $dest"
