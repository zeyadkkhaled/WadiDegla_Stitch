#!/usr/bin/env bash
# Publish one release to the public releases repo and update the updater feed.
#   publish-public.sh <tag> <artifacts-dir> <notes.md>
# Needs GH_TOKEN (or a gh login) with write access to $PUBLIC_REPO.
# latest.json in <artifacts-dir> must already point at $PUBLIC_REPO URLs.
set -euo pipefail
tag="$1"
art="$2"
notes="$3"
repo="${PUBLIC_REPO:-zeyadkkhaled/WadiDegla_Stitch-releases}"

pre=""
if echo "$tag" | grep -qE "(alpha|beta|rc)"; then pre="--prerelease"; fi
gh release delete "$tag" --repo "$repo" --yes 2>/dev/null || true
gh release create "$tag" --repo "$repo" --title "Panorama Studio $tag" --notes-file "$notes" $pre \
  "$art"/*.exe "$art"/*.dmg "$art"/*.tar.gz "$art"/*.sig "$art"/*-source.zip "$art"/latest.json

# Fixed "updater" release polled by the app: latest-beta.json gets every
# release, latest.json only stable ones.
gh release view updater --repo "$repo" >/dev/null 2>&1 || \
  gh release create updater --repo "$repo" --title "Updater feed (do not delete)" \
    --notes "Update manifests polled by Panorama Studio." --latest=false
tmp="$(mktemp -d)"
cp "$art/latest.json" "$tmp/latest-beta.json"
gh release upload updater "$tmp/latest-beta.json" --repo "$repo" --clobber
if [ -z "$pre" ]; then
  gh release upload updater "$art/latest.json" --repo "$repo" --clobber
fi
echo "published $tag to https://github.com/$repo/releases/tag/$tag"
