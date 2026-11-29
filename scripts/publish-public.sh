#!/usr/bin/env bash
# Publish one release to the public releases repo and update the updater feed.
#   publish-public.sh <tag> <artifacts-dir> <notes.md>
# Needs GH_TOKEN (or a gh login) with write access to $PUBLIC_REPO.
#
# Layout (v0.3.2+):
# - release <tag> (shown as "Latest"): only what people download, with fixed
#   names so these links always give the newest version:
#     .../releases/latest/download/PanoramaStudio-Windows-Setup.exe
#     .../releases/latest/download/PanoramaStudio-Mac-AppleSilicon.dmg
#     .../releases/latest/download/PanoramaStudio-Mac-Intel.dmg
#   plus PanoramaStudio-Source.zip (AGPL).
# - release "updater" (pre-release, never "Latest"): latest.json /
#   latest-beta.json, which the app polls at the same URL as before, and the
#   signed update files with versioned names (.app.tar.gz, Windows installer,
#   .sig). latest.json in <artifacts-dir> must already point at them.
set -euo pipefail
tag="$1"
art="$2"
notes="$3"
repo="${PUBLIC_REPO:-zeyadkkhaled/WadiDegla_Stitch-releases}"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="${tag#v}"

pre=""
if echo "$tag" | grep -qE "(alpha|beta|rc)"; then pre="--prerelease"; fi

# ---- 1. what people download (fixed names)
dl="$(mktemp -d)"
cp "$(ls "$art"/*windows-x64-setup.exe | head -1)" "$dl/PanoramaStudio-Windows-Setup.exe"
cp "$(ls "$art"/*macos-arm64.dmg | head -1)" "$dl/PanoramaStudio-Mac-AppleSilicon.dmg"
cp "$(ls "$art"/*macos-x86_64.dmg | head -1)" "$dl/PanoramaStudio-Mac-Intel.dmg"
cp "$(ls "$art"/*-source.zip | head -1)" "$dl/PanoramaStudio-Source.zip"

# Release page: download table first, technical notes below.
body="$(mktemp)"
python3 "$root/scripts/release-body.py" "$tag" "$repo" "$notes" > "$body"

# ---- 2. updater files into the fixed "updater" release (before the new
#         release appears, so the feed never points at a missing file)
gh release view updater --repo "$repo" >/dev/null 2>&1 || \
  gh release create updater --repo "$repo" --title "Updater feed (do not delete)" \
    --notes "Files Panorama Studio checks for updates. Downloads are on the Latest release." --prerelease --latest=false
gh release edit updater --repo "$repo" --prerelease --latest=false >/dev/null
upd=()
for f in "$art"/*.app.tar.gz "$art"/*.app.tar.gz.sig "$art"/*windows-x64-setup.exe "$art"/*windows-x64-setup.exe.sig; do
  [ -f "$f" ] && upd+=("$f")
done
gh release upload updater --repo "$repo" --clobber "${upd[@]}"
tmp="$(mktemp -d)"
cp "$art/latest.json" "$tmp/latest-beta.json"
gh release upload updater "$tmp/latest-beta.json" --repo "$repo" --clobber
if [ -z "$pre" ]; then
  gh release upload updater "$art/latest.json" --repo "$repo" --clobber
fi

# ---- 3. the version release
gh release delete "$tag" --repo "$repo" --yes 2>/dev/null || true
latest="--latest"
[ -n "$pre" ] && latest="--latest=false"
gh release create "$tag" --repo "$repo" --title "Panorama Studio $tag" --notes-file "$body" $pre $latest \
  "$dl"/PanoramaStudio-Windows-Setup.exe "$dl"/PanoramaStudio-Mac-AppleSilicon.dmg \
  "$dl"/PanoramaStudio-Mac-Intel.dmg "$dl"/PanoramaStudio-Source.zip

# ---- 4. drop update files no feed points at any more
keep="$(gh release download updater --repo "$repo" --pattern 'latest*.json' --output - 2>/dev/null \
  | grep -o '"version": *"[^"]*"' | sed 's/.*"\([^"]*\)"$/\1/' | sort -u || true)"
keep="$keep $version"
gh release view updater --repo "$repo" --json assets --jq '.assets[].name' | while read -r a; do
  case "$a" in
    latest*.json) continue ;;
  esac
  v="$(echo "$a" | sed -n 's/^Panorama-Studio_\([^_]*\)_.*/\1/p')"
  [ -z "$v" ] && continue
  if ! echo " $keep " | tr '\n' ' ' | grep -q " $v "; then
    gh release delete-asset updater "$a" --repo "$repo" --yes
    echo "removed old update file $a"
  fi
done
rm -rf "$dl" "$tmp" "$body"
echo "published $tag to https://github.com/$repo/releases/tag/$tag"
