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
    -s "$brew_prefix/lib" >/dev/null
done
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
