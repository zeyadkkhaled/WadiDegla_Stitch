#!/usr/bin/env bash
# Copy a release built by CI (private repo) to the public releases repo, using
# your local `gh` login. Use this when the RELEASES_TOKEN secret is not set.
#   bash scripts/mirror-release.sh v0.1.1
set -euo pipefail
tag="$1"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
private="${PRIVATE_REPO:-zeyadkkhaled/WadiDegla_Stitch}"
export PUBLIC_REPO="${PUBLIC_REPO:-zeyadkkhaled/WadiDegla_Stitch-releases}"
work="$(mktemp -d)"
gh release download "$tag" --repo "$private" --dir "$work/art"
gh release view "$tag" --repo "$private" --json body --jq .body > "$work/notes.md"
# Rebuild latest.json so every download URL points at the public repo.
python "$root/scripts/make-latest-json.py" "$tag" "$work/art" "$work/notes.md" \
  "https://github.com/$PUBLIC_REPO/releases/download/updater" > "$work/art/latest.json"
bash "$root/scripts/publish-public.sh" "$tag" "$work/art" "$work/notes.md"
rm -rf "$work"
