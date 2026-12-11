#!/usr/bin/env bash
# Build FFmpeg (shared) + x264 + x265 from source into <prefix>, for macOS
# runners where Homebrew has no bottles (Intel Macs are Homebrew Tier 3 since
# Sept 2026: `brew install ffmpeg@8` rebuilds ~25 dependencies from source and
# runs past an hour). Only what the app uses: built-in filters (incl. lut3d),
# AAC, libx264, libx265, VideoToolbox. No SDL / X11 / network libraries.
# CI caches <prefix> keyed on this file, so this runs once per change.
#   build-ffmpeg-macos.sh <prefix>
set -euo pipefail
prefix="$1"
FFMPEG_VERSION=8.1.4
NASM_VERSION=2.16.03
X265_VERSION=4.1
jobs="$(sysctl -n hw.ncpu)"
src="$(mktemp -d)"
mkdir -p "$prefix"
export PATH="$prefix/bin:$PATH" PKG_CONFIG_PATH="$prefix/lib/pkgconfig"

# Download the first URL that works (each tried with retries) to stdout.
fetch() {
  for u in "$@"; do
    curl -sSfL --retry 4 --retry-all-errors --retry-delay 5 --connect-timeout 20 "$u" && return 0
    echo "download failed: $u" >&2
  done
  return 1
}

cd "$src"
echo "== nasm $NASM_VERSION"
# www.nasm.us is often unreachable from CI: fall back to Debian's copy of the same tarball.
fetch "https://www.nasm.us/pub/nasm/releasebuilds/$NASM_VERSION/nasm-$NASM_VERSION.tar.xz" \
      "https://deb.debian.org/debian/pool/main/n/nasm/nasm_$NASM_VERSION.orig.tar.xz" | tar xJ
(cd "nasm-$NASM_VERSION" && ./configure --prefix="$prefix" >/dev/null && make -j"$jobs" >/dev/null && make install >/dev/null)

echo "== x264 (stable)"
fetch "https://code.videolan.org/videolan/x264/-/archive/stable/x264-stable.tar.bz2" | tar xj
(cd x264-stable && ./configure --prefix="$prefix" --enable-shared --disable-cli >/dev/null && make -j"$jobs" >/dev/null && make install >/dev/null)

echo "== x265 $X265_VERSION"
fetch "https://bitbucket.org/multicoreware/x265_git/downloads/x265_$X265_VERSION.tar.gz" | tar xz
# CMake 4 refuses x265's `cmake_policy(SET CMP0025/CMP0054 OLD)`. With NEW, Apple's
# compiler id is "AppleClang", so match on "Clang" for x265's compiler checks.
sed -i '' -e 's/cmake_policy(SET CMP0025 OLD)/cmake_policy(SET CMP0025 NEW)/' -e 's/cmake_policy(SET CMP0054 OLD)/cmake_policy(SET CMP0054 NEW)/' \
  -e 's/STREQUAL "Clang"/MATCHES "Clang"/g' "x265_$X265_VERSION/source/CMakeLists.txt"
(cd "x265_$X265_VERSION/build" && cmake ../source -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_INSTALL_NAME_DIR="$prefix/lib" \
  -DENABLE_SHARED=ON -DENABLE_CLI=OFF -DCMAKE_BUILD_TYPE=Release -DCMAKE_POLICY_VERSION_MINIMUM=3.5 >/dev/null \
  && make -j"$jobs" >/dev/null && make install >/dev/null)

echo "== FFmpeg $FFMPEG_VERSION"
fetch "https://ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz" "https://www.ffmpeg.org/releases/ffmpeg-$FFMPEG_VERSION.tar.xz" | tar xJ
cd "ffmpeg-$FFMPEG_VERSION"
./configure --prefix="$prefix" --install-name-dir="$prefix/lib" \
  --enable-shared --disable-static --enable-gpl --enable-version3 \
  --enable-libx264 --enable-libx265 --enable-videotoolbox --enable-audiotoolbox \
  --disable-sdl2 --disable-xlib --disable-libxcb --disable-securetransport --disable-doc --disable-debug \
  --extra-cflags="-I$prefix/include" --extra-ldflags="-L$prefix/lib" >/dev/null
make -j"$jobs" >/dev/null
make install >/dev/null
cd /
rm -rf "$src"
"$prefix/bin/ffmpeg" -hide_banner -version | head -1
