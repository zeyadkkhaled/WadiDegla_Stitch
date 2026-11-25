"""Build the Tauri updater manifest (latest.json) from release artifacts.

usage: make-latest-json.py <tag> <artifacts-dir> <notes.md> <download-base-url>
"""
import datetime
import json
import pathlib
import sys

tag, art, notes_file, base = sys.argv[1:5]
art = pathlib.Path(art)
version = tag[1:] if tag.startswith("v") else tag

platforms = {}
for sig in sorted(art.glob("*.sig")):
    target = sig.name[: -len(".sig")]
    if target.endswith("-setup.exe"):
        key = "windows-x86_64"
    elif target.endswith(".app.tar.gz") and "macos-arm64" in target:
        key = "darwin-aarch64"
    elif target.endswith(".app.tar.gz") and "macos-x86_64" in target:
        key = "darwin-x86_64"
    else:
        continue
    platforms[key] = {"signature": sig.read_text().strip(), "url": f"{base}/{target}"}

if not platforms:
    sys.exit("no signed artifacts found")

print(
    json.dumps(
        {
            "version": version,
            "notes": pathlib.Path(notes_file).read_text(encoding="utf-8").strip(),
            "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "platforms": platforms,
        },
        indent=2,
    )
)
