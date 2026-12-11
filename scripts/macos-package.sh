#!/usr/bin/env bash
# Make the macOS .app self-contained (bundle Homebrew FFmpeg dylibs + their
# dependencies), sign it inside-out, verify it, optionally notarise, then build
# the .dmg and the signed updater archive.
#   macos-package.sh "<path>/Panorama Studio.app" <arch-name>
#
# Signing (the v0.1-v0.3.1 start-up crash): an ad-hoc signed app must NOT use
# the hardened runtime. With it, library validation only loads libraries signed
# by Apple or by the same Team ID - ad-hoc signatures have no Team ID, so dyld
# refused the first bundled library (libavutil) and the app died at launch.
# The hardened runtime is only used with a real Developer ID, together with an
# entitlement that allows ONNX Runtime (signed by Microsoft) to load.
set -euo pipefail
app="$1"
arch="$2"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="$root/target/macos-out"
mkdir -p "$out"
version="${VERSION:?}"
fw="$app/Contents/Frameworks"
mkdir -p "$fw"
brew_prefix="$(brew --prefix)"

# 1. Bundle the dylibs of the main binary + the ffmpeg/ffprobe tools.
#    -s: extra search paths so @rpath / @loader_path deps of Homebrew
#    libraries are found and bundled too.
bins=("$app/Contents/MacOS/"*)
for t in ffmpeg ffprobe; do
  [ -f "$app/Contents/Resources/$t" ] && bins+=("$app/Contents/Resources/$t")
done
for b in "${bins[@]}"; do
  dylibbundler -of -b -x "$b" -d "$fw" -p @executable_path/../Frameworks/ \
    -s "$brew_prefix/lib" ${FFMPEG_PREFIX:+-s "$FFMPEG_PREFIX/lib"} >/dev/null
done
# sdl2-compat (pulled in by libavdevice) loads libSDL3 by name at start-up and
# shows a blocking error dialog when it can't: bundle SDL3 next to it (the app
# points the tools at Contents/Frameworks, see media::command).
if ls "$fw"/libSDL2*.dylib >/dev/null 2>&1; then
  sdl3="$(brew --prefix sdl3 2>/dev/null)/lib/libSDL3.0.dylib"
  if [ -f "$sdl3" ]; then
    cp "$sdl3" "$fw/libSDL3.0.dylib"
    chmod u+w "$fw/libSDL3.0.dylib"
    install_name_tool -id "@executable_path/../Frameworks/libSDL3.0.dylib" "$fw/libSDL3.0.dylib"
    dylibbundler -of -b -x "$fw/libSDL3.0.dylib" -d "$fw" -p @executable_path/../Frameworks/ -s "$brew_prefix/lib" >/dev/null
    # sdl2-compat asks for "libSDL3.dylib" (no version) on macOS.
    ln -sf libSDL3.0.dylib "$fw/libSDL3.dylib"
  else
    echo "::error::libSDL2 is bundled but libSDL3 was not found ($sdl3)"; exit 1
  fi
fi
# Resources/ffmpeg resolves @executable_path to Resources/, whose ../Frameworks
# is the same Contents/Frameworks folder, so one prefix works for all.

# 2. Sign inside-out: every Mach-O inside the bundle, then the app itself.
identity="${APPLE_SIGNING_IDENTITY:--}"
if [ "$identity" = "-" ]; then
  opts=(--force --timestamp=none --sign -)
  app_opts=("${opts[@]}")
else
  opts=(--force --timestamp --options runtime --sign "$identity")
  app_opts=("${opts[@]}" --entitlements "$root/app/src-tauri/macos-entitlements.plist")
fi
while IFS= read -r -d '' f; do
  if file -b "$f" | grep -q "Mach-O"; then
    codesign "${opts[@]}" "$f"
  fi
done < <(find "$app/Contents/Frameworks" "$app/Contents/Resources" -type f -print0)
codesign "${app_opts[@]}" "$app"
codesign --verify --strict --verbose=2 "$app"

# 3. Prove the bundle is self-contained and correctly signed (fails the build).
python3 "$root/scripts/macho-deps.py" "$app"
python3 "$root/scripts/macho-sigcheck.py" "$app" --strict | tail -3

if [ -n "${APPLE_ID:-}" ] && [ "$identity" != "-" ]; then
  ditto -c -k --keepParent "$app" /tmp/notarize.zip
  xcrun notarytool submit /tmp/notarize.zip --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" --wait
  xcrun stapler staple "$app"
fi

name="Panorama-Studio_${version}_${arch}"
hdiutil create -volname "Panorama Studio" -srcfolder "$app" -ov -format UDZO "$out/$name.dmg"

# Updater archive + signature.
tar -C "$(dirname "$app")" -czf "$out/$name.app.tar.gz" "$(basename "$app")"
(cd "$root/app" && npx tauri signer sign "$out/$name.app.tar.gz") >/dev/null
ls -la "$out"
