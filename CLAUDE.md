# Panorama Studio (WadiDegla_Stitch)

Desktop app (Windows x64, macOS arm64/x64) that stitches a left-half and a
right-half phone recording of a football match into one full-pitch panorama.
Built on reco (https://github.com/reco-project/video-stitcher). **AGPL-3.0-only.**

## Layout

| Path | What |
|---|---|
| `engine/` | reco, vendored with `git subtree` (prefix `engine`, upstream `main`). Treat as read-only. |
| `core-ext/` | Our Rust crate (`panorama-core`): input prep, lens presets, full-pitch crop, start/end suggestion, sync check. Depends on reco crates by path. Also ships the `pano` CLI used by `scripts/run_all`. |
| `app/` | Tauri v2 desktop app. `app/src` = React + TypeScript + Tailwind UI, `app/src-tauri` = Rust backend calling `core-ext`. |
| `scripts/` | `setup-env.*` (env vars for local builds), `run_all.*` (end-to-end test on `test-footage/`). |
| `docs/` | PROGRESS, QUESTIONS, BACKLOG, ENGINE_PATCHES, INSTALL, USER_GUIDE, RELEASE. |
| `test-footage/` | Local test videos. **Never modify or delete. Not committed.** |

## Build (Windows, this machine)

Toolchains live on `D:\dev` (C: is nearly full). Load the env first:

```powershell
. .\scripts\setup-env.ps1        # sets RUSTUP_HOME, CARGO_HOME, FFMPEG_DIR, LIBCLANG_PATH, PATH, CARGO_TARGET_DIR
cargo build --release -p panorama-core          # from repo root (workspace)
cd app; npm install; npm run tauri build         # installer -> target/release/bundle/nsis
```

Bash: `source scripts/setup-env.sh`.

macOS: `brew install ffmpeg pkg-config llvm`, then the same cargo / npm commands.

## Rules

- Don't edit `engine/` casually. If unavoidable, keep the patch minimal and record it in
  `docs/ENGINE_PATCHES.md`. Pull upstream with
  `git subtree pull --prefix engine https://github.com/reco-project/video-stitcher.git main --squash`.
- Keep `engine/LICENSE`, `engine/THIRD_PARTY_NOTICES.md` and our `LICENSE` + `NOTICE.md`.
- Everything is AGPL-3.0-only; the About screen links to the source.
- No hard-coded paths; must work on Windows and macOS.
- Never touch `test-footage/`.
- Small commits, never leave the build broken. Log each phase in `docs/PROGRESS.md`.
- "Later" ideas go to `docs/BACKLOG.md`, open questions to `docs/QUESTIONS.md`.
