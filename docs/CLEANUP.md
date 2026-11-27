# Disk clean-up log

Everything Claude Code created or downloaded for this project, with a verdict.
**Never deleted:** `D:\wadi degla recordings\` (incl. the installed app in `panorama view\`), `test-footage/`,
`C:\Users\zkhal\.panorama-studio-keys\`, source/docs/git, toolchains (`D:\dev\rustup`, `D:\dev\cargo` bins,
`D:\dev\ffmpeg`, `D:\dev\llvm`, Node, Visual Studio), the user's own app data and matches.

## Round 2 - Part 0 (2026-11-27)

Free space before: **C: 14 GB, D: 56 GB**.

| Item | Size | Verdict |
|---|---|---|
| `out/` (run-all outputs: converted copies, exports) | 5.5 GB | delete now |
| `work/` (scratch: shots, demo installers, logs, stills) | 672 MB | delete now (screenshots used in docs are already in `docs/guide`) |
| `Panorama-Studio_0.1.0_windows-x64-setup.exe` in project root | 84 MB | delete now (installer copy; v0.1.1 is installed) |
| `D:\PanoramaStudioTest\` (test library + exports, all dated 25 Nov, my automated runs) | 150 MB | delete now. No file dated 27 Nov or later found there |
| `target/release` stale artifacts (two feature sets, demo builds) | 7.0 GB | `cargo clean`, then rebuild once (proves nothing needed was removed) |
| `target/release/bundle` (old 0.1.0/0.1.1 installers) | 168 MB | removed with the clean |
| Cargo git checkout of `mp4parse-rust`: `av1-avif` + `link-u-avif-sample-images` test images | 1.0 GB | delete now, proven by the rebuild |
| `D:\dev\cargo\registry\cache` (downloaded `.crate` archives, already extracted) | 168 MB | delete now |
| `D:\dev\ort` (extracted NuGet packages, all platforms) | 386 MB | keep only `onnxruntime.dll` + `DirectML.dll` (used to build the installer) in `D:\dev\ort\bin` |
| npm cache `%LOCALAPPDATA%\npm-cache` | 857 MB | `npm cache clean --force` |
| `D:\dev\dl` (FFmpeg zip, LLVM MSI) | - | already deleted in round 1 |
| `D:\dev\models` (yolo26n.onnx, yolo26n_640.onnx) | 20 MB | keep (bundled into the installer) |
| `%LOCALAPPDATA%\tauri` (NSIS tools for the installer) | 7 MB | keep (build needs it) |
| `%LOCALAPPDATA%\Temp\claude` (session scratch) | 30 MB | keep during work, cleared at the end |
| Test install of 0.1.0 / 0.1.1 inside the Claude app's sandbox (`...\Packages\Claude_...\LocalCache`) | ~0 | delete now (already uninstalled) |
| `%LOCALAPPDATA%\studio.panorama.desktop` (logs, WebView cache) and `%APPDATA%\studio.panorama.desktop\settings.json` | 33 MB | **keep**: shared with your installed app |
| `D:\wadi degla recordings\panorama view\` (your v0.1.1 install + its installer) | 280 MB | **never delete** (yours) |

Question for you: your settings still point the library at `D:\PanoramaStudioTest\Library`. I found no "Home ground"
venue or 27-Nov match there or in Documents/Videos. If you created them, they're somewhere I can't see (the Claude
app sandboxes part of AppData), so nothing outside the list above was touched. After the clean-up the app will
recreate the empty folders; change them in Settings to e.g. `D:\Panorama Studio\Library` / `Exports`.

**Result:** all "delete now" items removed; `cargo clean` (7.4 GiB) followed by a full rebuild of `panorama-core`
and the app (`load-dynamic` release, 12.5 min) succeeded, so nothing the build needs was removed (including the
deleted AVIF test-image folders and the cargo `.crate` cache).
Free space after: **C: 14 GB (+~1 GB, npm cache), D: 66 GB (+10 GB; the fresh `target/` is ~2.5 GB vs 7 GB before)**.
