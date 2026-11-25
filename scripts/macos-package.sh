#!/usr/bin/env bash
# Make the macOS .app self-contained (bundle Homebrew FFmpeg dylibs), sign it
# (Developer ID if APPLE_SIGNING_IDENTITY is set, otherwise ad-hoc), optionally
# notarise, then build the .dmg and the signed updater archive.
#   macos-package.sh "<path>/Panorama Studio.app" <arch-name>
set -euo pipefail
app="$1"
arch="$2"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="$root/target/macos-out"
mkdir -p "$out"
version="${VERSION:?}"
fw="$app/Contents/Frameworks"
mkdir -p "$fw"

# Main binary + the bundled ffmpeg/ffprobe CLI tools.
bins=("$app/Contents/MacOS/"*)
for t in ffmpeg ffprobe; do
  [ -f "$app/Contents/Resources/$t" ] && bins+=("$app/Contents/Resources/$t")
done
for b in "${bins[@]}"; do
  dylibbundler -of -b -x "$b" -d "$fw" -p @executable_path/../Frameworks/ >/dev/null
done
# Resources/ffmpeg resolves @executable_path to Resources/, whose ../Frameworks
# is the same Contents/Frameworks folder, so one prefix works for all.

identity="${APPLE_SIGNING_IDENTITY:--}"
codesign --force --deep --options runtime --timestamp=none -s "$identity" "$app"
codesign --verify --deep "$app" || true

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
