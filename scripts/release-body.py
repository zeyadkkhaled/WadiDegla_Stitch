"""Release page text: a download table first, the release notes below.

usage: release-body.py <tag> <public-repo> <notes.md>
"""
import pathlib
import sys

tag, repo, notes_file = sys.argv[1:4]
base = f"https://github.com/{repo}/releases/download/{tag}"
notes = pathlib.Path(notes_file).read_text(encoding="utf-8").strip()

print(f"""## Download Panorama Studio {tag}

| Your computer | Download |
|---|---|
| **Windows** 10 / 11 | [PanoramaStudio-Windows-Setup.exe]({base}/PanoramaStudio-Windows-Setup.exe) |
| **Mac with an Apple chip** (M1, M2, M3, M4 ...) | [PanoramaStudio-Mac-AppleSilicon.dmg]({base}/PanoramaStudio-Mac-AppleSilicon.dmg) |
| **Mac with an Intel chip** | [PanoramaStudio-Mac-Intel.dmg]({base}/PanoramaStudio-Mac-Intel.dmg) |

**How to tell which Mac you have:** click the Apple menu (top left) > **About This Mac**.
"Chip: Apple M..." means an Apple chip; "Processor: ... Intel ..." means Intel.

The app is not code-signed yet. Windows: if a blue box appears, click **More info** > **Run anyway**.
Mac: the first time, right-click the app > **Open** > **Open** (or System Settings > Privacy & Security >
**Open Anyway**). Already installed? The app updates itself - no need to download again
(except where the notes below say so).

Install guide: [INSTALL.md](https://github.com/{repo}/blob/main/INSTALL.md)

---

## What's new and technical notes

{notes}

Source code (AGPL-3.0): `PanoramaStudio-Source.zip` below.
""")
