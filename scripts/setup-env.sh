# Source this file:  source scripts/setup-env.sh
# Windows (Git Bash): uses toolchains under $PANO_DEV (default D:/dev).
# macOS: expects Homebrew ffmpeg + pkg-config + llvm; nothing to set except LIBCLANG_PATH.
export CARGO_TARGET_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/target"
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*)
    : "${PANO_DEV:=D:/dev}"
    export RUSTUP_HOME="$PANO_DEV/rustup" CARGO_HOME="$PANO_DEV/cargo" FFMPEG_DIR="$PANO_DEV/ffmpeg"
    if [ -d "$PANO_DEV/llvm/LLVM/bin" ]; then export LIBCLANG_PATH="$PANO_DEV/llvm/LLVM/bin"; else export LIBCLANG_PATH="$PANO_DEV/llvm/bin"; fi
    export ORT_DLL="$PANO_DEV/ort/bin/onnxruntime.dll" DML_DLL="$PANO_DEV/ort/bin/DirectML.dll"
    export PATH="$(cygpath -u "$CARGO_HOME")/bin:$(cygpath -u "$FFMPEG_DIR")/bin:$(cygpath -u "$LIBCLANG_PATH"):$PATH"
    ;;
  Darwin)
    export LIBCLANG_PATH="${LIBCLANG_PATH:-$(brew --prefix llvm)/lib}"
    ;;
esac
export CARGO_NET_GIT_FETCH_WITH_CLI=true
