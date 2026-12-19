# Progress log

Newest entries at the bottom. Timings are from the dev machine: Windows 11, NVIDIA RTX 3050 Ti Laptop (4 GB), unless noted.

## Phase 1 - Setup & baseline (2026-11-25)

**Layout**: `engine/` = reco via `git subtree` (upstream `main`, squashed), `core-ext/` = our crate
`panorama-core` (+ `pano` CLI), root Cargo workspace (excludes `engine/`, reuses its `Cargo.lock` so
versions match), `app/` to come. `CLAUDE.md` documents layout, build and rules.

**Toolchain on this machine** (C: had 6.6 GB free, so everything lives on `D:\dev`, see `scripts/setup-env.*`):
- Rust 1.92.0 (from `rust-toolchain.toml`) with `RUSTUP_HOME`/`CARGO_HOME` on D:.
- FFmpeg **8.1** BtbN `win64-gpl-shared` (n7.1 is no longer published; `ffmpeg-next 8.1` builds against 8.1).
- LLVM 23.1.6 extracted from the MSI without admin (`msiexec /a`), pruned to libclang + clang (600 MB).
- MSVC from the existing Visual Studio 2026 Community install. Node 24 was already present.
- `CARGO_NET_GIT_FETCH_WITH_CLI=true`: cargo's built-in git hung on reco's `mp4parse-rust` git
  dependency (it drags ~1 GB of AVIF test-image submodules); the git CLI got through.
- `yolo26n.onnx` / `yolo26n_640.onnx` from reco release v0.5.2, SHA-256 verified against reco's release.yml.

**Baseline on `test-footage/short`** (left 2548x1436, right 2556x1438, 30 fps, 48 s / 45 s):

| Step | Result |
|---|---|
| `reco calibrate --frames 4` with iPhone 13 "1x" 3840x2160 profile scaled per side | OK in 5.8 s, 430 matches, confidence 100 %. Audio sync **-0.4408 s = -13 frames** (same as before). |
| `reco stitch` plain, 60 s window (whole 44.5 s overlap) | OK: 1334 frames, **201 fps** stitch / 168 fps wall, D3D11VA zero-copy decode + `h264_nvenc`, RTX 3050 Ti Laptop. |
| same with `--no-zero-copy` (CPU decode) | **Crash: `frame data size mismatch: expected 3658928 bytes, got 3675528`** - the bug from the brief. The GPU path tolerates the 8x2 px difference, the CPU path does not. |
| `reco stitch --model yolo26n.onnx --tracking field --detection-interval 15` | OK: 1335 frames, **26.8 fps** (ONNX Runtime on CPU: the `ort` default build has no DirectML EP compiled in). |

Frames: `docs/baseline/plain_t10.jpg`, `plain_t30.jpg` (black bow-tie wedges above/below the seam,
railing along the bottom) and `tracking_t10.jpg`, `tracking_t30.jpg` (virtual camera follows play but
frames lots of sky and railing).

## Phase 2 - Engine fixes and features (`core-ext/`, 2026-11-25)

All in `panorama-core` (library) + `pano` CLI. **No changes to `engine/`** (see `docs/ENGINE_PATCHES.md`).

| Feature | How | Result |
|---|---|---|
| Join split recordings | `prepare::order_files` (creation time, else natural filename order) + FFmpeg concat demuxer, `-c copy` when no conversion is needed. | Unit-tested ordering; same-format check per side with a plain-language error. |
| Size / fps / rotation normalisation (fixes `frame data size mismatch`) | Common target = larger display size, lower fps; only the side that differs is re-encoded (NVENC/QSV/AMF/VideoToolbox/x264 picked by a test encode), audio kept, 2 s GOP for fast seeking. | Short pair: left 2548x1436 -> 2556x1438 in 8 s. Full pair: left 59.94 -> 29.97 fps, right 720p HEVC rotated 180° -> 1080p, 37 + 51 min in ~9 min. |
| Lens profiles | Search embedded DB (9,794 profiles), rank main/1x lenses for a model, scale intrinsics to the video (crop-aware for 4:3 profiles), save/load Gyroflow JSON. Default preset: **"Apple iPhone 13 - 1x (3840x2160)"**, fallback iPhone 13 Pro wide family. | Calibration confidence 1.00 on both pairs (616 / 787 matches). |
| Sync with confidence | 8 kHz audio of the **whole** recording, coarse (1 kHz) + fine FFT correlation of 3-5 templates spread over the left clip using reco's correlator; agreement -> confidence; drift estimate. Manual override stored per match. | Short: -0.441 s (-13 fr), conf 1.00. **Full: +814.402 s (24,408 fr) - right phone started 13.6 min earlier**; 5 estimates within 4 ms, drift 0.18 ms/min, conf 0.95, 12 s. (reco's own sync only reads 60 s and cannot find this.) |
| Full-pitch view, no black areas | **Engine-level, no crop pass**: `view::solve_full_pitch` renders flat grey frames through reco's real stitch shader and searches the virtual camera (yaw fixed to the centre of the picture / field outline, pitch balanced, FOV maximised by bisection) so the output aspect (default 3840x1080) contains **zero** uncovered pixels; 2.5 % safety margin. Export holds that pose with a fixed `Panner` via `StitchJob::on_session`. Free yaw was tried first and rejected: it slid the view sideways to dodge the narrow "waist" at the seam and lost half the pitch. Cylindrical projection exists in reco but is not wired into the stitcher (noted in BACKLOG). | Short: FOV 42.6°, full: 41.8°, solve 1-2 s. Empty-canvas border pixels: **0** in every sampled frame of both outputs (old 16:9 stitch: ~5,250 per frame). Railing almost entirely gone, both goals in frame. |
| Output sizes | 3840x1080 (default), 2560x720, 1920x540, 1920x1080 letterbox (32:9 render padded, `pad_to`). | |
| Broadcast view (bonus) | reco `--tracking field` via `setup_autocam` + 1.5 s lookahead. **Correction (end of day):** reco's own coverage clamp is not enough - the stricter border check in `run-all` found the AI camera dipping into the empty wedge below the seam (up to 1,692 empty-canvas border pixels per frame on the full match). Fixed with `SafePanner`: reco's `FieldPanner` wrapped so every pose is clamped to a `CoverageTable` (safe pitch range per FOV x yaw, measured once per export with the flat-frame renderer, ~35 s). | Full match, 5 min: max 76 flagged pixels, all dark railing shadow on inspection; 19-22 fps (ORT on CPU in dev builds; release builds ship DirectML). |
| Start/end suggestion | 1 fps key-frame proxy (192x108). Camera-motion events classified as **re-aim** (framing changed) vs **bump** (framing returns); longest steady stretch between re-aims; quiet lead-in/tail (<40 % of median activity for >=2 min) trimmed; quiet >=8 min inside = half-time. Never trims automatically. | Full match: **4:33 - 36:42**. Checked by eye: left phone re-aimed at ~4:15-4:30, right phone covered by a finger at 36:42, play runs throughout -> both within 30 s. First version (relative activity threshold) wrongly reported an 11-min "half-time" during play; rewritten. 66 s for 37 min. |
| Tests / end-to-end | 23 unit tests (`cargo test -p panorama-core`). `scripts/run_all.{ps1,sh}` -> `pano run-all` -> `docs/report.md`. | |

Timings (RTX 3050 Ti Laptop, D3D11VA zero-copy decode + h264_nvenc): full-pitch 3840x1080 export **140 fps** (short) / **157 fps** (full match: 57,812 frames / 32 min in 6 m 09 s, 3.9 GB).

Before/after: `docs/phase2/short_before.jpg` -> `short_full_pitch_after.jpg`, `full_match_before.jpg` -> `full_match_after.jpg`.

## Phase 3 - Desktop app (`app/`, 2026-11-25)

Tauri v2 + React 19 + TypeScript + Tailwind 4. Backend calls `panorama-core` / reco **as libraries**
(no CLI sidecar). Heavy work runs on a job-queue thread (prepare+sync+suggest, calibrate, export) and pushes
`job-update` events; previews run on a dedicated thread that owns the decoders + GPU renderer.

- Wizard: **Videos** (drop zones per side via the webview drag-drop event, or file picker; probes, orders
  and lists split files) → **Sync** (offset, confidence, side-by-side frames with slider, ±1/±10 frame nudge) →
  **Venue** (saved venues; lens picker searching 9,794 profiles, default iPhone 13 1x; field-outline polygon
  editor on each camera image inside the app; Auto-calibrate job; stitched preview "Full pitch" / "Raw stitch"
  with ~8-10 fps playback) → **Trim** (stitched thumbnail strip, draggable start/end, optional half-time cut,
  double-click preview) → **Export** (Full pitch 3840x1080 / 2560x720 / 1920x540 / 16:9 letterbox,
  Broadcast 1080p/720p/4K, Draft/Standard/High, 60-second test, job list with fps + ETA + cancel, notification,
  "Open folder").
- Library (thumbnails, re-export, delete with optional exports), Jobs, Settings (folders, quality, encoder,
  update channel, check on launch, language, system check, export diagnostics zip), About (versions, AGPL,
  reco / Gyroflow CC0 / FFmpeg / ORT / YOLO credits, source link).
- Errors: plain-language sentence + "Copy details". Last folders, last venue remembered.
- Branding: `app/src/theme.ts` (name, accent, palette, logo text); all strings in `app/src/strings.ts`.

**Acceptance, verified in the real app** (driven over the WebView2 DevTools protocol by `app/e2e/cdp.mjs`,
with screenshots in `docs/guide/`; only the native file picker was bypassed by calling the same backend
command the page calls):

| Pair | Prepare+sync+suggest | Calibrate | Export (3840x1080, Standard) |
|---|---|---|---|
| short | ~15 s | ~10 s, conf 1.00, 843 matches | 1,290 frames, **151 fps**, 78 MB |
| full (1st half) | ~13 min (both sides converted) | ~20 s incl. 2 views, conf 1.00, 738 matches, with field outline | 57,812 frames (32:09), **160 fps** (~6 min), 3.5 GB, 0 empty-canvas border pixels, A/V durations equal within 9 ms |

Fixed during testing: outline clicks in quick succession lost points; progress bar jumped back between
left/right conversion; fps/ETA counted the seek to the start point (now "finding the start point" stage);
stale error after switching venue mode.

## Phase 4 - Packaging, updates, CI (2026-11-25)

- **Windows NSIS installer**, per-user (no admin): `target/release/bundle/nsis/Panorama Studio_<v>_x64-setup.exe`
  (84 MB). Bundles FFmpeg 8.1 shared DLLs + `ffmpeg.exe`/`ffprobe.exe`, ONNX Runtime 1.24.4 DirectML +
  `DirectML.dll` (`load-dynamic`, exactly like reco's release.yml) and `yolo26n.onnx`, staged by
  `scripts/stage-resources.sh`. Verified: the installed app runs with a PATH that contains no FFmpeg.
- **Updater**: Tauri updater plugin, minisign keypair generated; **private key at
  `C:\Users\zkhal\.panorama-studio-keys\updater.key`** (+ `.password`, + `.pub`), public key in
  `tauri.conf.json`; GitHub secrets `TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)` set. Check on launch,
  "What's new" dialog, Stable/Beta channel (`updater` release holds `latest.json` / `latest-beta.json`).
- **Self-update demonstrated locally**: installed v0.1.0, served v0.1.1 + `latest.json` (made by
  `scripts/make-latest-json.py`, same as CI) from localhost via the `PANO_UPDATE_URL` test hook; the app showed
  the dialog, downloaded, verified the signature, installed passively, restarted, reported **0.1.1**.
  (Plain http only works in demo builds made with `--config` `dangerousInsecureTransportProtocol`;
  release builds require https.)
- **GitHub Actions** `.github/workflows/release.yml`: on `v*` builds Windows x64, macOS arm64 and macOS x64,
  signs updater artifacts, makes the macOS app self-contained (`scripts/macos-package.sh`: dylibbundler +
  ad-hoc or Developer ID signing, optional notarisation, DMG, `.app.tar.gz` + sig), publishes installers +
  `latest.json` + source zip, updates the channel files. Code signing switches on when the secrets in
  `docs/RELEASE.md` are added. `docs/INSTALL.md` explains SmartScreen / Gatekeeper for unsigned builds.
- **Startup self-check**: GPU, working encoders (hardware vs software), free space on output + library
  drives (warn < 30 GB), AI model. **Export diagnostics** zips logs, settings, match/venue JSON, job list.

## Phase 5 - Full-match test & hand-off (2026-11-25)

Full match = 1st half of Wadi Degla SC W vs Pyramids FC W (20 Nov 2026): left 36:48 1080p59.94 H.264,
right 51:20 720p29.97 HEVC rotated 180° (iPhone 14 Pro), right phone started 13 min 34 s earlier.

| Check | Result |
|---|---|
| Total processing (app, this laptop) | prepare+sync+suggest ~13 min, calibrate ~20 s, export 32:09 of 3840x1080 in ~6 min (160 fps). **≈ 20 min** from files to finished MP4. |
| Output | 3840x1080 H.264 (NVENC) + AAC, 3.5 GB (~14.5 Mbit/s, Standard quality). |
| Audio in sync to the end | Audio and video stream durations 1929.003 s vs 1928.994 s (9 ms apart over 32 min); sync estimates across the half agree within 4 ms (drift 0.18 ms/min, i.e. < 7 ms over the half). |
| Seam (5 moments: 2:00, 10:00, 16:40, 25:00, 30:50) | `docs/phase5/seam_*.jpg`, `seams_all.jpg`: halfway line continuous through the 15 % blend zone; no doubled or vanishing players seen. Players crossing the seam inside the blend zone can look slightly soft for a few frames (two cameras' parallax). |
| Black borders | 0 empty-canvas border pixels in 10 + 6 sampled frames. |
| Start/end suggestion | 4:33 - 36:42 vs. reality (left phone re-aimed ~4:15-4:30, right phone covered at 36:42): within 30 s. |

### CI release (added 2026-11-26)

`v0.1.0` was published by GitHub Actions after five runs that fixed, in order: no `shasum` on the Windows runner;
ONNX Runtime macOS downloads gone from GitHub (now taken from NuGet); Homebrew `ffmpeg` is 9.x (pinned `ffmpeg@8`,
`ffmpeg@7` fallback on Intel runners); macOS `sha256sum` cannot check from stdin; Tauri tried to code-sign because
empty Apple secrets were exported; missing updater key in the macOS bundle step.
Release https://github.com/zeyadkkhaled/WadiDegla_Stitch/releases/tag/v0.1.0 contains the Windows installer (83 MB),
macOS arm64 / x86_64 DMGs (47 / 60 MB), signed updater archives, `latest.json` (windows-x86_64, darwin-aarch64,
darwin-x86_64), the source zip, and the `updater` feed (`latest.json`, `latest-beta.json`).
Note: the `v0.1.0` tag predates the broadcast coverage fix and a few small UI fixes; tag `v0.1.1` to ship them
(`docs/RELEASE.md`). The macOS builds are untested on a real Mac.

### What's done
All five phases: engine extensions with no engine patches, end-to-end CLI + report, the desktop wizard,
installer, signed auto-update (demonstrated locally), CI release workflow, user/install/release docs.

### Known issues / limits
- **Disk space**: a full match needs ~5 GB of converted intermediates per half plus the export (this dev
  machine had only 13 GB free; intermediates are kept in the project folder until the match is deleted).
- **Auto-update needs public release files**: the repo is private, so the update check silently finds nothing
  until the repo (or a separate releases repo) is public. See `docs/QUESTIONS.md` #5.
- **macOS** builds come only from CI and are untested on a real Mac (ad-hoc signed, Gatekeeper warning;
  FFmpeg dylibs bundled with dylibbundler). If NuGet's ONNX Runtime has no Intel-Mac library, the Intel build
  has no Broadcast view (the workflow warns).
- Full-pitch view is a perspective projection limited by the narrow overlap "waist" at the seam
  (~42° vertical FOV): the sky at the top and the near-side railing in the bottom corners remain partly visible.
  A cylindrical projection would do better (BACKLOG).
- Broadcast view: reco's own clamp let the AI camera show the empty wedge below the seam; fixed with a measured
  coverage table (`SafePanner`). Dev builds run ONNX Runtime on CPU (~20 fps); release builds ship DirectML.
- Start/end suggestion is motion based (not detector based); half-time detection is validated only on
  synthetic data because the test footage has a single half.
- The native file dialogs and drag-drop were not automated in testing (same backend commands were called).

### Next steps
1. Make releases public, push `v0.1.1`, and test the update on a second PC.
2. Test the `.dmg` on the friend's Mac (`docs/INSTALL.md`).
3. Record a full match with both halves (and identical phone settings) to validate half-time detection.
4. BACKLOG: cylindrical full-pitch projection, decoder-side scaling instead of re-encoding, detector-based kick-off.

## Follow-up - public releases repo (2026-11-27)

Auto-update could not work while release files lived in the private repo (anonymous requests got 404).
Created the public repo **zeyadkkhaled/WadiDegla_Stitch-releases** (downloads README only - no code). The app's
updater endpoints and "Source code" link now point there; CI publishes there when the `RELEASES_TOKEN` secret is
set, otherwise `scripts/mirror-release.sh <tag>` copies a CI release over with the local `gh` login. v0.1.0 was
mirrored; `updater/latest.json` and `latest-beta.json` return 200 anonymously. Installed v0.1.0 still points at the
old private URL, so v0.1.1 must be installed once by hand; updates work automatically from there.

# Round 2 (v0.2)

## Part 0 - Disk clean-up (2026-11-27)

Inventory and verdicts in `docs/CLEANUP.md`. Deleted: `out/` 5.5 GB, `work/` 0.7 GB, stray installer, test library
items in `D:\PanoramaStudioTest`, 1 GB of AVIF test images in a cargo git checkout, cargo `.crate` cache, unused
ONNX Runtime package contents (kept the two DLLs in `D:\dev\ort\bin`, now set by `setup-env`), npm cache, and
`cargo clean` + full rebuild to prove nothing needed was removed. C: 14 → 14 GB, D: 56 → 66 GB free.
Found: your v0.1.1 is installed in `D:\wadi degla recordings\panorama view\` (left untouched).

## Part 1 - Image quality (2026-11-27)

**Cause found:** the real match recordings are **HDR** (HLG / BT.2020; the right phone 10-bit Dolby Vision). v0.1
re-encoded them as if they were SDR, which is exactly the flat, grey look. Secondary: outputs carried no colour tags
(players guess) and the two phones' exposures differed by 12-20 % (colour step at the seam).
The SDR short clips were *not* degraded by the prepare step (v0.1 CQ 22 intermediate: SSIM 0.985 too).

**Fixes:** HDR detected from ffprobe (transfer / primaries / Dolby Vision) and tone-mapped to BT.709 on the GPU
(`libplacebo` BT.2390, Vulkan) with a CPU `zscale`+`mobius` fallback; HDR sides are always re-encoded. Intermediates
at NVENC CQ 18 (`p5`, `hq`, spatial AQ), tagged BT.709 limited (`h264_metadata` bitstream filter). Outputs tagged
BT.709 (engine patch 1). Per-camera colour/exposure matching from the overlap region (`color.rs`, engine patch 2).

| Measure | v0.1 | v0.2 |
|---|---|---|
| Full match, output saturation (signalstats SATAVG) | 12.3 | **20.5** (+66 %) at the same mean luma (155) |
| HDR frame, naive vs tone-mapped saturation (L / R) | 13.0 / 9.4 | 22.8 / 17.6 (`docs/quality/hdr_naive_vs_tonemapped_frames.jpg`) |
| Short pair, prepare loss vs original (SSIM / PSNR) | 0.985 / 38.6 dB (CQ 22) | 0.985 / 38.5 dB (CQ 18) |
| Short pair, stitch + encode loss vs lossless render of the same view | - | **SSIM 0.985 / PSNR 41.3 dB** |
| Short pair, original left camera vs stitched left half (mean luma / sat) | - | 107.8 / 18.6 vs 105.6 / 18.7 |
| Exposure difference between phones in the overlap | not corrected | short 0.40 vs 0.33, full 0.64 vs 0.57 -> matched |
| Output colour tags | none | BT.709 / BT.709 / BT.709 / tv |

Images: `docs/quality/` (crops, before/after, HDR comparison).

## Part 2 - Framing: whole pitch visible (2026-11-27)

The phones stand beside the halfway line, so the pitch spans ~155 deg. A flat (perspective) frame can show ~107 deg
without stretching - that is why v0.1 cut the ends. Fit-pitch in *flat* mode needs ~75 deg vertical FOV (heavy
stretching, 8.6 % filled corners); the real fix is the **curved (cylindrical) projection** (engine patch 4).

- **Framing modes** (Venue): *Fit pitch* (default) - start from the widest view without empty areas, widen until
  the outline's real boundary (far touchline, corners, goal mouths; parts on the camera picture border excluded)
  fits, soft fill for anything no camera saw; *No empty areas* (v0.1 rule); *Manual* (pan / tilt / zoom sliders,
  live preview, saved with the venue).
- **Projection**: Flat / Curved, default **Curved**. Same vertical FOV: horizontal coverage **107 -> 157 deg (short),
  107 -> 154 deg (full)**; both goals and the far corners inside the frame with **0 % fill** needed on both pairs.
  The near corners sit beside the phones behind the railing - not visible to either camera.
- **Fill** (engine patch 3): blurred, darkened edge extension instead of black, used only when the frame shows
  something no camera saw.
- **Automatic pitch outline** (`pitch.rs`): green-turf segmentation over 3 frames, largest region, convex hull,
  <= 12 points; used when no outline is drawn, and offered as "Find the pitch automatically".
- **Confirmation step** after Auto-calibrate: framed preview with the outline drawn on it and "Is the whole pitch
  visible?" (Yes / adjust by hand).
- Empty-canvas border pixels in exports: 0 except a few dozen flagged pixels in the dark gap under the railing.

Before/after: `docs/framing/short_v01flat_vs_v02curved.jpg`, `docs/framing/full_v01flat_vs_v02curved.jpg`.
Full match run (once): prepare 16 min (both halves, GPU tone-mapping), 5-min curved export 2.5 min.

## Part 3 - Broadcast (2026-11-27)

**Root cause: Broadcast never ran AI detection in v0.1.0 / v0.1.1.** The release builds use ONNX Runtime with
`load-dynamic`, and that feature did not switch on reco-autocam's `ort` feature, so no detector was compiled in. The
panner got no players, kept its start pose, and the "AI camera" never moved. Model file, path and SHA were fine.
Fixed in `core-ext/Cargo.toml` (`load-dynamic` now enables `ort` in reco-autocam and reco-detect).

- **Diagnostics**: every Broadcast export logs the model path / size / SHA-256, the ONNX Runtime library and the
  execution providers that started (`["DirectML", "CPU"]` here). An export stops with a clear message when no
  provider starts; *Export diagnostics* includes `ai.json`.
- **Tuning** (`broadcast.rs`): Follow *Ball / Balanced (default) / Players*; Camera speed *Calm / Normal (default) /
  Fast* (max pan speed, smoothing, dead zone); narrowest zoom = 1/3 of the pitch width; the camera is clamped so it
  never shows empty canvas; detections outside the pitch outline are ignored (reco's field ROI).
- **Debug overlay** (`pano overlay`): full panorama with raw detections (grey), tracked players (white), ball
  (yellow), panner target (red) and the virtual camera (green), the broadcast output below.
  `docs/broadcast/short_overlay_t*.jpg`, `docs/broadcast/full_overlay_t*.jpg`.
- **App**: Follow and Camera speed in Export, "30-second broadcast preview", warning with ETA when the AI can only
  use the processor, "AI isn't working" message instead of a silent fixed camera.

| Measured (RTX 3050 Ti laptop, DirectML + NVENC) | Short pair, 45 s | Full half, 10:00-15:00 |
|---|---|---|
| Frames with ball or player-group centre in frame | **100 %** | **98.9 %** |
| Ball detected / ball in frame when detected | 0 frames (too small) | 708 frames / 85.6 % |
| Players tracked per frame | ~23 | ~25 |
| Camera pan range / mean speed / max speed | 23 deg / 2.1 / 25 deg/s | 49 deg / 1.6 / 17 deg/s |
| Empty canvas pixels at the border (6 samples) | 0-89 (railing shadow) | 0-231 of 2 M |
| Speed | 27.7 fps | **30.1 fps** (realtime) |

reco's own panner defaults (what v0.1 would have used with detection working) gave 98.3 % and 78 % for the ball, but
moved too little. The ball is small at panorama resolution; ball-first tracking with tiled detection is in BACKLOG.

## Part 4 - Export options and file size (2026-11-27)

- **Sizes**: Full pitch 5120x1440, 3840x1080 (default), 2560x720, 1920x540, 16:9 1920x1080 and 3840x2160 (with
  bars), custom width (32:9). Broadcast 3840x2160, 1920x1080 (default), 1280x720.
- **Video format**: HEVC by default, H.264, AV1 when the computer has a hardware AV1 encoder (this RTX 3050 Ti has
  none, so it is hidden). A configured encoder family (NVENC / QSV / AMF / VideoToolbox) follows the codec.
- **Quality**: Draft / Standard / High / Archive + an advanced slider (shows the CQ). **Frame rate**: as recorded / 30
  / 25. **Sound**: keep / mute. Letterbox and frame-rate changes use one extra GPU pass with the same codec and CQ.
- **Clips**: typed start / end / half-time times in Trim (mm:ss or h:mm:ss), extra clips; export as one joined video
  or one file per clip.
- **Prediction**: "Predict size and time" encodes 10 s of the chosen settings and scales it up; shows the disk space
  needed vs free and blocks Start when it doesn't fit. Finished videos list their real size.
- **Disk**: working videos are deleted after the last export of a match (Settings > *Keep working files*, off by
  default) and re-created automatically; Library shows working files / videos per match with a *Clean up* button;
  previews explain and offer *Re-create working files*. New installs put videos and working files on the drive with
  the most free space (Windows).

Calibration (60 s of the full half, 3840x1080, NVENC; SSIM vs a near-lossless q92 copy, measured at 1920x540):

| Setting | Mbit/s | Per 45-min half | SSIM |
|---|---|---|---|
| v0.1 (H.264, q70) | 20.4 | 6.9 GB | 0.996 |
| Draft (HEVC q26) | ~3 | ~1 GB | - |
| **Standard (HEVC q36)** | 5.1 | **1.7 GB** | 0.994 |
| High (HEVC q50) | 10.1 | 3.4 GB | 0.995 |
| Archive (HEVC q75) | 26.3 | 8.9 GB | 0.997 |

Full half, Standard: 34:45 of overlap -> **1.20 GB (4.4 Mbit/s, = 1.55 GB per 45 min), 349 s at 179 fps**, BT.709
tagged. v0.1 would have written ~5.3 GB for the same part. Frame: `docs/quality/full_v02_standard_hevc.jpg`.

## Part 5 - Match clock (2026-11-27)

- Optional (off by default) TV-style score bug: team short names, score, clock, Wadi Degla black / yellow with a
  yellow underline. Position (4 corners), size and opacity; preview on a real stitched frame in Export.
- Clock modes: 00:00 at the detected kick-off, or "at video time X the clock reads Y". Second half restarts at the
  half length (default 45:00, custom half length for youth games). Stops at the half length and shows added time:
  "45:00 +1", "90:00 +2". Works across a half-time cut because every frame is mapped back to the match timeline.
- Burned in **during the render pass** (engine patch 5: an NV12 overlay callback before encoding, CPU blend of a
  cached bug image, ~1 ms per frame); letterbox / frame-rate passes keep it. Font: DejaVu Sans (bundled, licence in
  `core-ext/assets/fonts/`).
- Tested on the full half across 45:00 with a 25 fps output: `docs/clock/bug_44-52.png`, `docs/clock/bug_45-00_plus1.png`.

## Part 7 - Recording tips and footage checks (2026-11-27)

- **Recording tips** screen (8 tips): opens on first launch, from Home, the sidebar and New match.
  One-page version: `docs/RECORDING_GUIDE.md`.
- **Footage notes** (`checks.rs`, never blocking, each with "why it matters"): phones started > 30 s apart,
  different size / frame rate / codec, HDR / Dolby Vision, <= 720p, rotated, 0.5x ultra-wide lens (35 mm-equivalent
  focal tag), recording shorter than a half, low disk space. Shown on New match as soon as both sides are added and
  on the Videos step (with the sync result). Short test pair: "recorded differently" (2548x1436 vs 2556x1438) -
  correct.

## Part 8 - Wadi Degla look and usability (2026-11-27)

- Club yellow **#E6E23C** sampled from the boards in the footage (noted in `app/src/theme.ts`, same in the clock),
  black / near-black panels; placeholder shield `app/assets/club-logo.svg` (official logo requested in QUESTIONS).
- Name stays "Panorama Studio", with "for Wadi Degla SC" in the sidebar, splash, Home and About.
- **Home** screen: big New match, recent matches, disk space for videos and working files, Recording tips.
- Step indicator, wider previews, empty states, tooltips on export options; **light theme** (Settings > Appearance;
  yellow text switches to a dark olive for contrast); shortcuts **space** = play / pause, **left / right** = one
  frame in the stitched preview; strings in `strings.ts`; `dir="rtl"` switch ready for Arabic.
- Tested end to end in a separate test copy (`PANO_TEST_PROFILE`, CDP) on the short pair: tips -> home -> new match
  -> sync -> auto-calibrate -> framing (fit / curved, outline) -> trim (typed times) -> export with clock, size
  prediction 17 MB vs real 18.9 MB, working files removed after export (also while a preview had them open) and
  re-created automatically by the next export (identical output). Screens checked in a ~1360x860 window, dark and
  light: `docs/screenshots/v0.2/`. Fixed on the way: a stale "Something went wrong" from an earlier failed job.

## Part 6 - Release v0.2.0 (2026-11-27)

- Tagged `v0.2.0`; GitHub Actions built Windows x64, macOS arm64 and macOS x86_64 (all green) and **published to the
  public repo by itself with `RELEASES_TOKEN`** - the mirror script was not needed.
  https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/tag/v0.2.0
- Update feed `updater/latest.json` says 0.2.0 with the "What's new" from `CHANGELOG.md`.
- Checked the way the installed v0.1.1 will see it: v0.1.1 polls exactly that feed; the feed's Windows signature
  equals the published `.sig`; the v0.2.0 installer's minisign signature **verifies with the public key built into
  v0.1.1** (same key, trusted comment `version:0.2.0`).
- Not done by me: pressing *Install and restart* inside the installed v0.1.1. It was open (idle) and closing it was
  not allowed from here. Restart Panorama Studio and the update dialog appears.
- `docs/RELEASE.md` starts with a 6-step procedure.

## Round 2 - final summary (2026-11-27)

| | v0.1.1 | v0.2.0 |
|---|---|---|
| Pitch shown (full-pitch view) | ~107 deg, corners cut | 154-157 deg, both goals + far corners, no fill needed |
| Colour | untagged, washed out (sat. 12.3) | BT.709 tagged, HDR tone-mapped, sat. 20.5, phones matched |
| 45-min half, default quality | ~6.9 GB (H.264) | **~1.6 GB** (HEVC Standard), visually the same (SSIM 0.994) |
| Full-pitch export speed (full half) | ~61 fps | 179 fps (5.8 min for the half) |
| Broadcast | camera never moved (no detector in the build) | follows play: 98.9 % in frame, 30 fps on the GPU |
| Working files after export | kept (~9 GB per half) | deleted automatically, re-created when needed |
| Disk on this PC (D:) | 53 GB free at the start of today's runs | 63 GB free after clean-up |

# Round 3 (v0.3)

## Part 1 - Phone and lens detected per camera (2026-11-27)

- `lensdetect.rs`: every format + stream tag of each original file (Apple `make/model/software`, Android
  manufacturer/model, lens model, focal length, 35 mm-equivalent, encoder). Each camera is handled on its own.
- Known model -> that model's main (1x) profile, or its ultra-wide when the 35 mm focal / lens name says 0.5x.
- No metadata -> 14 candidate profiles (recent iPhone mains, three iPhone ultra-wides, Galaxy / Pixel / OnePlus
  mains, near-duplicates dropped). First pass: straightness of the far touchline after undistorting it with each
  profile (rejects wrong lens types, e.g. ultra-wide 0.77 deg vs main 0.40 deg RMS). Then a real calibration for the
  best 3 per camera + the old default, the other camera fixed: score = reprojection error (most weight), matches,
  reco confidence (it is 1.00 for every plausible profile here, so it can't separate them), straightness.
  Confidence = softmax margin over the calibrated candidates.
- Venue setup: "Left: iPhone 14 Pro, 1x (from file metadata)" / "best match ..., auto-detected, NN % confidence",
  per camera, with **Change** (lens picker) and **Detect automatically**. Low confidence is shown in amber. The
  hard-coded iPhone 13 default is only the last resort; the empty lens search lists common phones instead.
- Detection runs inside Auto-calibrate (adds ~1-1.5 min when a camera has no metadata, 0 s when both have).

| Pair / camera | Metadata | Detected (source, score, confidence) | Previously used: iPhone 13 1x |
|---|---|---|---|
| Short, left | none | iPhone 11, 1x (auto, 0.79, 77 %): err 0.20 px, 852 matches | 0.73: err 0.26 px, 640 matches |
| Short, right | none | iPhone 11, 1x (auto, 0.81, 99 %): err 0.20 px, 852 matches | 0.59: err 1.16 px, 624 matches |
| Full half, left (HandBrake re-encode) | stripped | Galaxy S23 Ultra 1x (auto, 0.86, 49 %) ~ tie with iPhone 11 1x (0.85: err 0.10 px, 793 matches) | 0.52: err 2.48 px |
| Full half, right (.MOV) | iPhone 14 Pro, iOS 26.6.1 | **iPhone 14 Pro, 1x (metadata)** | - |

The full-half left camera can't be told apart reliably (49 %): both best candidates are ~26 mm main lenses with very
similar distortion. Any of them stitches far better than the old fixed iPhone 13 profile (2.48 px error).

## Part 2 - Field-outline editor (2026-11-27)

New `RoiEditor` (per camera, Venue setup):
- drag any point (hover highlight, 12 px hit area), "+" handle on every edge inserts a point, clicking an empty spot
  inserts into the nearest edge (appends while the shape has < 3 points);
- Delete / Backspace or right-click > Delete (never below 3 points); Alt + drag inside or the **Move** tool moves the
  whole shape; **Clear**;
- undo / redo for every edit (Ctrl+Z, Ctrl+Y / Ctrl+Shift+Z, buttons);
- mouse-wheel zoom around the cursor (up to 8x), Shift-drag / middle-drag pans, click the % to fit; a 4x loupe while
  dragging a point; arrow keys nudge 1 px (Shift 10 px);
- **Snap**: points snap (14 px) to the boundary of the green pitch area (`pitch::edges`, loaded in the background);
- "Find the pitch automatically" fills the editor with editable points;
- after calibration the editor stays available: edits are saved after 0.7 s, the cached framing is dropped and
  re-fitted, the framing preview reloads - no re-calibration.

Tested in the isolated test copy over CDP (new `drag` / `key` driver commands): drag, undo, redo, Shift+Arrow
(+10 px), Delete (12 -> 11 points), undo, Alt-move, "+" insert (12 -> 13), wheel zoom (195 %); on the calibrated
venue an edit re-fitted the 3840x1080 view (41.9 -> 45.8 deg) without a calibration job. Auto-calibrate in the app
(with lens detection) took 98 s: left / right "best match iPhone 11, 1x (auto-detected, 95 % / 99 %)".

## Part 3 - Asymmetric framing, Panini, per-camera control (2026-11-27)

**Why one symmetric zoom failed:** the left half is closer to its camera, so its near corner sits ~84 deg left of the
halfway line while the right one is ~73 deg right. A symmetric frame must be as wide as the wider side on *both*
sides; in Flat that means ~85 deg vertical FOV, objects at the edge ~50x wider than in the centre and big empty
triangles above / below the seam.

- **Off-centre (lens-shift) frame** (engine patch 6): one projection centred on the seam (halfway line) plus a
  visible window in projection coordinates. Left and right edges are independent; the window keeps the output aspect,
  so top / bottom move the frame up or down (four free edges would stretch the picture). Geometry is identical
  across the seam - no kink, no size jump. Flat / Panini are computed in homogeneous form so the GPU clips exactly.
- **Panini** projection with a strength slider (0 = Flat, 1 = classic Panini), next to Flat and Curved.
- **Fit pitch** projects the outline (points on the camera picture border excluded) and takes its bounding box plus
  2.5 % margin; extra height goes 65 % to the sky. **Auto projection** fits all three and picks the lowest score =
  ln(edge growth) + 3 x unfilled share + 0.6 if Curved (bent lines). A comparison strip shows all three.
- **Manual**: overview of the whole panorama (curved, -100..+100 deg) with the outline (green) and the frame
  (yellow); drag the left / right handles to move each end, top / bottom handles to move the frame; Pan / Tilt / Width
  sliders move all edges together. Saved with the venue; **Reset to automatic**.
- **Per camera (advanced)**: roll fine-tune (rotation of each camera plane), exposure, brightness, contrast,
  saturation, white balance (temperature / tint) on top of the automatic colour match; **seam position** (moves the
  blend into the right camera, engine patch 6) and **blend width**. No per-camera zoom - see BACKLOG.
- **Near corners**: checked on both pairs (`docs/framing/v03/raw_cameras_near_corners.jpg`): in both cameras the near
  touchline runs behind the railing; the near corners are **not in either picture** (what Manual + Flat showed when
  zoomed out was railing and fill). The framing step now warns when an outline runs into a picture edge ("this
  corner wasn't filmed - mount the phones higher or further back"), and Recording tips has a new tip.

Short pair, 3840x1080, Fit pitch:

| Projection | Left / right edge | Object size at the edge | Unfilled |
|---|---|---|---|
| Flat (v0.2 style, symmetric needed 85 deg vertical) | -82 / +72 deg | x50 | 19 % |
| Curved | -85 / +74 deg | x1.0 (lines bend) | 15 % |
| **Panini (auto choice)** | **-84 / +73 deg** | **x1.8** | **9 %** |

Images: `docs/framing/v03/fit_{panini,curved,flat}.jpg`.

## Part 4 - Fill the empty areas in every mode (2026-11-27)

- Engine patch 7 (extends patch 3): every camera plane is drawn twice - first a **fill pass** on a 3x larger plane (so
  the gaps above / below the seam belong to a plane too), then the **picture pass** on top. A fill can never cover
  real picture from either camera, so it never covers the pitch. The picture's own border is feathered (3 %) into the
  fill. Fill is on in **every** mode (Fit, No empty, Manual, preview and export).
- Styles (Venue > Framing > Empty areas, live preview): **Smart** (default) - above the picture the sky continues as
  a gradient extrapolated from the sky band next to the gap (wide horizontal blur, dithered, used only where that band
  is bright and blue); elsewhere a strongly blurred stretch of the nearest picture, slightly desaturated with
  distance; **Blur**; **Solid colour** (default brand near-black #100F08, colour picker); **Crop to content** (tight
  frame around the outline, rest filled smartly).
- Temporally stable: the fill is built from wide-area averages of mostly static content (sky, railing). Measured on a
  45 s export: mean frame-to-frame change inside the filled area **0.06** grey levels, vs 0.44 on the static railing
  (camera noise).
- Same render pass, no re-encode: **94.7 fps without fill vs 94.6 fps with** (short pair, 3840x1080, NVENC).
- Warning in the framing step when part of the outline is outside the frame.

Before / after (`docs/fill/before_after.jpg`): the v0.2 Manual + Flat + 85 deg situation (black triangles), the same
framing in v0.3 (filled), and the Panini asymmetric fit. Also `panini_asymmetric_fit_{smart,blur,solid}.jpg`.

UI test of Parts 3-4 (isolated test copy, CDP): comparison strip (Panini best: edges x1.8, 9 % filled; Curved x1.0,
15 %; Flat x50, 19 %), fill-style buttons, corner warnings, overview with outline + frame + handles; dragging the left
handle moved only the left edge (-84.1 -> -76.8 deg, right stays 73.0) and saved it to the venue. Fixed on the way:
the outline overlay on the preview went through the new fill pass (now rendered without fill), Manual needed a frame
to start from when none was cached (now the best fitted option), the overview was taller than needed.

## Part 5 - A more elegant Wadi Degla UI (2026-11-27)

- **Brand**: the official crest (`app/assets/club-crest.png`) in the sidebar, splash, Home, About and as the app /
  installer icon (`npx tauri icon`, square 1024 px copy); colours from the crest: yellow **#FAD900**, near-black
  **#100F08** (replace v0.2's #E6E23C). `theme.ts` now holds a yellow scale 50-900, warm neutrals 0-950 and
  success / warning / error colours that sit well next to yellow. The golden gazelle (`GoldenGazelle.png`, already
  transparent, kept untouched; trimmed copy for use): 6 % watermark on Home and the splash (4.5 % on light), on
  empty states, pulsing as the busy indicator while preparing / calibrating, and next to the version in About.
- **Look**: Inter (text) + Outfit (headings) bundled offline (@fontsource), Lucide icons, 16 px cards with 1 px
  borders and soft shadows, 8 px spacing grid, 180 ms transitions, yellow only for primary actions / highlights
  (near-black text on yellow; dark olive #6B5A00 for yellow-ish text on light = 6.9:1, WCAG AA).
- **Three directions** (`docs/design/options/`, Home + Framing at 1366x768): **Floodlight** (charcoal with a faint
  floodlight glow, glassy cards), **Matchday** (flat near-black, yellow sidebar, yellow top rule on cards),
  **Pitchside** (light, white cards, black sidebar). **Chosen: Floodlight** - the pitch images and the yellow
  actions stand out and nothing competes with them (elegant), yellow + crest + gazelle carry the club colour
  (colourful), and the dark base keeps long editing sessions calm and readable (clear). Matchday's full yellow
  sidebar is the most colourful but loud on every screen; Pitchside is clear but washes out the club identity.
  All three stay selectable (Settings > Design), each in dark or light.
- **Screens**: Home (crest hero with the one big New match, recent matches as cards with thumbnail, teams, date and
  status, disk space, update status, tips), wizard step indicator with icons and done ticks, Framing (projection
  comparison strip, overview with handles, sliders panel, fill styles), Export grouped into Basic and Advanced (video
  format / frame rate / sound / clips / custom quality folded away) with predicted size and time, Library cards with
  status, Settings (design, appearance), About. "What's new" renders the release notes as a list (was raw Markdown).
- Checked every screen at 1366x768 and 1920x1080 in dark and light (CDP emulation; the driver now sets the size in
  the same DevTools session as the capture). All text in `strings.ts`.

## Part 6 - Release v0.3.0 and clean-up (2026-11-27)

- `v0.3.0` built by GitHub Actions (Windows, macOS arm64 / x86_64, all green) and published to the public repo by
  CI itself (RELEASES_TOKEN): https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/tag/v0.3.0
- Update feed `latest.json` = 0.3.0 with analyst-friendly "What's new" (shown as a list now); the Windows installer's
  signature verifies with the public key built into v0.2.0, which polls the same feed. Your installed copy is
  v0.2.0 (so the v0.1.1 -> v0.2.0 auto-update worked); the v0.2.0 -> v0.3.0 click is yours (not done by me).
- User guide (`docs/USER_GUIDE.md`) with v0.3 screenshots, `docs/RECORDING_GUIDE.md` (per-phone lens detection, both
  phones on 1x, keep the near touchline in view).
- Clean-up: see `docs/CLEANUP.md` (round 3): 1.9 GB freed; C: 11 GB free, D: 63 GB free.

Confirmed by the user (2026-11-27): the installed v0.2.0 offered v0.3.0 and updated itself - auto-update works end to end.

# v0.3.1 - First-run guided tour (2026-11-27)

- **Spotlight tour** (`app/src/components/Tour.tsx`, custom - no library): a 70 % dark layer with a rounded hole
  around the highlighted element (box-shadow trick), a #FAD900 ring and soft glow; the hole and card glide between
  elements in 250 ms (no animation with "reduce motion"). Clicks are blocked everywhere, including the highlighted
  element, except on "try it" steps (four blockers around the hole). The card (title, 1-2 sentences, "3 of 10" +
  dots, Back / Next / Skip tour, Finish on the last step) is placed below, above, beside, or over the element's lower
  edge - whichever fits - and clamped to the window; it mirrors in right-to-left. Keys: Right / Enter next, Left
  back (swapped in RTL), Esc asks "Skip the tour? You can restart it any time from Help".
- Steps target `data-tour="..."` attributes; the tour waits up to 2.5 s for an element (after navigation /
  loading), scrolls it into view, follows it on resize, scroll, theme / design / direction changes, and **skips a
  step whose element isn't on screen** (e.g. "Footage notes" before files are added).
- **Main tour** (10 steps): welcome (crest + gazelle), New match, recent matches, Library, Jobs, disk space, updates,
  Recording tips, Settings, Help. **Step tours**, once each: Videos (left / right drop zones, match details, footage
  notes), Sync (offset, side-by-side, nudge), Venue (detected lenses + Change, outline tools, find the pitch,
  Auto-calibrate), Framing (projection strip - recommends Panini, empty areas, warnings, confirmation), Trim
  (suggestion, typed times, clips), Export (Full pitch vs Broadcast, quality, Advanced, match clock, size and time).
  A step tour waits for the main tour, and Framing follows Venue when both are on screen.
- **When**: after the splash on first launch, then the Recording tips page opens once. The tips stay a page of their
  own rather than nine more spotlight cards: they are advice for the day of the match, not parts of the screen, and
  read better together; the tour's "Recording tips" step points to them. Finished / skipped tours are stored in
  settings (`tours_seen`); existing users see the main tour once after updating. **Help** in the sidebar: Take the
  tour, Show the step tips again, Recording tips; the same two buttons in Settings.
- All text in `strings.ts`.

Tested in the isolated test copy on a fresh profile (CDP): the main tour started by itself and every step found its
element; Next / Back / Skip / Finish by mouse and by keyboard; Esc asks, Esc again returns, Enter skips; the
highlighted "New match" button didn't react to a real click; no tour after restarting; "Take the tour" restarts it;
each step tour showed once and not on the next visit; "Show the step tips again" re-armed them. Checked in dark and
light, Floodlight and Matchday, 1366x768 and 1920x1080, and right-to-left. Screenshots of all 32 steps in both
themes: `docs/tour/` (`<tour>_<nn>_<theme>.jpg`).

Release: `v0.3.1` built by CI (Windows, macOS arm64 / x86_64, all green) and published to the public repo:
https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/tag/v0.3.1 - the update feed offers 0.3.1 with
the "New: a guided tour ... Restart it from Help" notes, and the Windows installer's signature verifies with the key
in v0.3.0. Clean-up: test profile (158 MB), local installers (86 MB), build log and downloads deleted; C: 9.7 GB
free, D: 63 GB free.

# v0.3.2 - Fix round (2026-11-29)

## Part 1 - Mac app crashed at start-up
- **Cause** (found with two new scripts that read the Mach-O files of the v0.1-v0.3.1 bundles directly,
  `scripts/macho-deps.py` and `scripts/macho-sigcheck.py`): every library path, rpath and version name was fine and
  self-contained, but the app was **ad-hoc signed with the hardened runtime** (`--options runtime`). Library
  validation then only loads libraries signed by Apple or the same Team ID - ad-hoc signatures have none - so dyld
  refused the first bundled library, libavutil, and the app died before its window.
- **Fix** (`scripts/macos-package.sh`): Homebrew dependencies bundled with extra search paths; signed inside-out
  (every Mach-O in Frameworks/Resources, then the app); ad-hoc builds without the hardened runtime; a real Developer
  ID (later) gets the runtime plus `macos-entitlements.plist` (ONNX Runtime is signed by Microsoft). The build fails
  if any Mach-O points outside the bundle (other than /usr/lib, /System) or any signature is stale.
- **`--self-check [report]`**: headless start that loads FFmpeg (libraries + bundled tools), ONNX Runtime + the AI
  model, and the GPU, prints versions and exits 0/1 (GPU limited to 30 s).
- **Smoke tests gate the release** (`scripts/macos-smoke.sh`, Windows step in `release.yml`): mount the DMG, copy
  the app, static checks, launch with `DYLD_PRINT_LIBRARIES=1` (fails on libraries from outside the bundle), then
  add the quarantine attribute a browser download gets and launch again; Windows installs the NSIS installer
  silently and runs `--self-check`. Each step has a 10-minute limit; the publish job only runs when all builds pass.
- CI test run (0.3.2-rc.1, not published): **macOS arm64 passed** (FFmpeg 8.1.3, ONNX Runtime CPU, "Apple
  Paravirtual device", 17 libraries from the bundle, 0 from outside, quarantined launch OK); **Windows passed**
  (DirectML + CPU). The Intel Mac step hung (no time limit then) - limits added, re-run below.
- `docs/INSTALL.md`: "If the Mac app doesn't open" (download 0.3.2 once by hand, Gatekeeper, crash report via
  Report... or Console > Crash Reports, `--self-check`).

## Part 2 - Projections
- One projection setting for every mode (old Curved/Flat switch of "No empty areas" folded in; old venues map
  over). Buttons: Auto, Panini, Curved (stretched), Flat (cropped); greyed with a reason where a look can't apply
  (Fit pitch: Flat; No empty areas: Auto, Panini; Manual: Auto).
- **Flat (cropped)** = the classic v0.1/v0.2 symmetric no-empty flat view (same solver), with pan / tilt / zoom and
  picture shape (32:9, 21:9, 16:9 - the export then has that shape). The extreme "Flat fitted to the whole pitch"
  is no longer offered; Manual Flat zoomed out past edges x3 shows a red warning.
- **Curved (stretched)** = the v0.2 cylinder, plus a curvature slider (engine patch 8: straightening k, 0 = old
  cylinder), tilt, zoom, edges by hand.
- **Panini unchanged**: regression render of the same frame before/after - identical window
  [-1.5748, 1.5062, -0.6869, 0.1796], Auto still picks the same frame, **SSIM 1.000000**.
- Comparison strip renders the three looks with the venue's current settings and numbers (edges, filled, cut off).
- **Alert thresholds (final)**, from the same numbers Auto uses: Flat - pitch outline cut off > 10 %, edges
  stretched > x3, or > 15 % of the frame filled; Curved - far-touchline bend > 4 % of the picture height, or score
  > 0.5 worse than Panini. Panini never warns; "Recommended" goes to the lowest overall score. Closing (x) is stored
  per venue and the alert returns only if the numbers get worse.
  Short test pair: Panini edges x1.62, 8.7 % filled, bend 2.6 % - Recommended, no alert; Curved bend 4.3 % - alert
  "Touchlines bend noticeably"; Flat (cropped) 25.9 % cut off - alert "About 26 % of the pitch is cut off".
  The no-alert case is Panini (an alert is tied to the look, so a tighter Manual Flat still warns about Flat).
- **Preview refresh**: newest request wins, "Updating preview..." badge; solver results cached.
  `app/e2e/projection-preview.mjs` clicks through 11 mode/projection changes and checks the picture changed:
  all pass; most switches 0.9-1.4 s, Auto and Manual-Curved ~2.3 s (first No-empty solve ~1.2 s with cache).
- Screenshots: `docs/framing/v032/alert_{curved,flat,panini}_{dark,light}.png`.

## Part 3 - Tour waits for slow parts
- Async parts set `data-tour-ready` (preview, outline editor, comparison strip, framing panel); a step shows only
  when its element is present, visible, non-zero and ready; meanwhile no dimming, a centred "Loading the
  preview..." card with the gazelle; continues by itself; after 30 s "Continue anyway" / "Skip this tip";
  ResizeObserver + MutationObserver re-attach a replaced element; the Venue tour waits for running jobs, the
  Framing tour for the comparison numbers. Test copy with `PANO_TEST_DELAY_MS=15000` (test-only env var): the
  outline step showed the loading card, then highlighted the right element; all 8 steps' highlight boxes matched
  their elements. Screenshots: `docs/tour/v032/`.

## Intel Mac hang (found by the new smoke test) and release
- The Intel build's bundled ffmpeg never answered: CI stack sample showed sdl2-compat's start-up (pulled in by
  libavdevice) failing to find libSDL3 and blocking on an error dialog - every export on an Intel Mac would have hung.
  Fix: bundle libSDL3 as `Frameworks/libSDL3.dylib` (the name sdl2-compat tries first, `@loader_path`), tools get
  `DYLD_FALLBACK_LIBRARY_PATH` to the bundle, the smoke test runs the bundled ffmpeg on its own and fails on a hang;
  self-check tools/GPU have time limits. ONNX Runtime is absent on Intel Macs by design (no Microsoft build).
- Build repo made public by the user (Actions minutes ran out after the first hang).
- CI 0.3.2-rc.7 and the v0.3.2 release run: Windows, macOS arm64 and macOS Intel all passed the smoke tests
  (Intel: FFmpeg 7.1.5, GPU found, 0 libraries from outside the bundle, quarantined launch OK).
- **v0.3.2 published**: https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/tag/v0.3.2 - only the
  three installers + source. Permanent `/releases/latest/download/...` links redirect to the v0.3.2 files (200).
  Update files moved to the `updater` pre-release with versioned names; `latest.json` (same URL as before) offers
  0.3.2 and the Windows update's signature verifies with the key in v0.3.1. Public README replaced by a simple
  download page (crest, three links, install guide, requirements).
- Exports of all looks checked on the short pair only; the full-match pair was not re-checked this round.
- Clean-up: test profile, inspection downloads, regression files, local installers and logs deleted (~680 MB);
  C: 20 GB free, D: 63 GB free.

# v0.3.3 - Panini gaps, fill, seam, clock (local build, not pushed)
## Diagnosis
- Diffed v0.3.1..HEAD (projection maths, fit solver, merged projection setting, fill shader, venue loading, lens
  detection): Panini fit path unchanged. Built `pano` at v0.3.1 and rendered the same calibration: identical frame
  (edges -83.0/+76.2/-34.4/+14.3 deg = your "width 159 deg") and pixel-identical stills (4508 black px at the bottom
  centre in both). So no code regression: the gaps follow the calibration.
- The venue `home-ground` was recalibrated for the full match on 29 Nov (sync 24408 frames), replacing the 27 Nov
  calibration of the clean video, and the left camera got iPhone 13 - the worst of the top 4 at 05:00 and 30:00.
- Root cause of the wedges (all versions): fill bug. Past the image edge the lens model folds points back inside the
  image, so the fill pass skipped them while the picture plane never reached them (pure 0,0,0 pixels).
## Fixes
- Engine patch 9 (fill pass also covers off-plane points and the feathered border). Fit-pitch/Panini framing
  unchanged; Flat (cropped) / Curved and alerts untouched.
- `core-ext/tests/panini_fill.rs`: Panini edges (+-0.3 deg) and 0 unfilled pixels for the short-pair and full-match
  calibrations; fails without patch 9 (0.29 % / 0.33 % black).
- Black px at top/bottom seam centre: full match 05:30 still 0 / 5811 -> 0 / 0 (38 pure-black px left in the whole
  frame, all real dark content); short-pair export 0 / 0 (v0.3.2 export of it: 416 / 1297), border check 0.
- Lens: reprojection error of the left camera (05:00 / 30:00): iPhone 13 (venue) 0.91 / 0.94 px; Pixel 7 0.21 /
  0.43; S23 Ultra 0.53 / 0.00; iPhone 11 1.00 / 0.81 - all under 3 px, so no new default. Close calls (< 60 %)
  now re-test the top 3 on 12 frame pairs; Venue says "Lens uncertain, check it". Recalibrate the venue to drop
  the iPhone 13 choice. `pano calibrate --right-model` added for these tests.
- Match clock: new default mode "Time since the first phone started recording" (first frame = |sync offset| +
  trimmed start, no half cap, h:mm:ss past an hour); "Kick-off = 00:00" and "At this frame the clock reads..."
  kept. Older matches with a custom reading stay custom. Unit test for the offset maths.

# v0.3.6 - macOS HDR tone-mapping, real-job CI
- Cause: the Mac bundles Homebrew FFmpeg (no zscale) and libplacebo has no Vulkan there, so HDR prepare had no route.
- Route chosen: the Windows libplacebo BT.2390 look baked into 3D LUTs (`lut3d` = built-in FFmpeg filter, no
  extra library or licence). libplacebo's peak detection follows the 99.995th pct of max(R'G'B'), so LUTs are baked
  per content peak (HLG 0.5-1.0, PQ 0.4-1.0; `scripts/make-hdr-lut.py`) and the app measures each clip's peak
  (9 frames) and blends the two nearest. Option (a) rejected: no maintained zimg/libplacebo FFmpeg for both Mac
  arches; (b) VideoToolbox has its own look; (c) a wgpu pass would mean a second prepare pipeline.
- `media::tonemap_route()`: test-runs each route once, logs it (prepare notes, self-check line). Windows/Linux order
  unchanged (libplacebo, zscale); macOS: libplacebo, LUT, zscale. None -> clear message, no FFmpeg error.
  `PANO_TONEMAP` forces a route (tests).
- Windows unchanged: v0.3.3 vs this build, short pair + synthetic HDR pair: identical view.json, stills SSIM 1.000,
  dE 0.000. Filter strings for libplacebo/zscale are byte-identical.
- LUT route vs Windows libplacebo (prepared HDR frame, synthetic pitch-like HLG clip, run on Windows):
  dE 1.06, luma -0.74 %, saturation -0.46 % (old zscale fallback: dE 15, luma -10 %).
- CI `scripts/ci_pipeline_test.py` on all 3 platforms with the bundled FFmpeg: synthetic HDR/SDR/mixed pairs ->
  prepare, sync, calibrate, solve-view, 2 s export (SDR BT.709 check), Broadcast 2 s (Intel: clear refusal),
  x264/x265 + VideoToolbox, filter/encoder inventory; macOS fails if outside dE 2 / luma 2 % / sat 3 %
  vs `ci/hdr-reference.png` (Windows libplacebo). Local Windows run: PASS.
- v0.3.5 CI: Mac pipeline test failed before running (no numpy on Homebrew Python); fixed, released as v0.3.6.
- v0.3.6 CI: Mac exports gave 0 frames (VideoToolbox decode on the virtual Mac) -> Mac-only retry with software decode; Windows Broadcast on the GPU-less runner hung >30 min -> 10 min limit, warning there. Released as v0.3.7.

# v0.3.8-beta.1 - dev/beta workflow, Intel Arc HDR colours, Mac translocation
- Workflow: `dev` branch; push to `dev` = build + real-job tests on 3 platforms, installers as Actions artifacts,
  nothing published. `vX.Y.Z-beta.N` tags -> pre-release + `latest-beta.json` only; stable tags from `main` as
  before. Steps at the top of `docs/RELEASE.md`. Actions bumped to Node-24 versions (v5).
- Version: build.rs makes `PANO_APP_VERSION` (CI: tag version or `0.3.8-dev+<sha>`; local `<conf>-dev+<sha>`),
  used by About/Settings, diagnostics `info.txt` (was the crate's 0.1.0), log header and self-check.
- Intel Arc green/magenta: libplacebo ran fine but produced wrong chroma. `tonemap_check`: each route tone-maps a
  synthetic HEVC HLG clip (through `-hwaccel`), compared with the Windows libplacebo reference (dE + mean a*/b*
  cast); cached per GPU/driver/FFmpeg; routes that fail are skipped. Windows order: libplacebo -> libplacebo with
  `-hwaccel none` -> LUT -> zscale. Scores here (RTX 3050 Ti): libplacebo 0.00/0.00, sw 0.00/0.00, LUT 1.48/0.20,
  zscale 13.71/1.24 (dE/cast); green/magenta-corrupted copies score dE ~39, cast 12-18 -> rejected.
- After prepare: 3 frames of each HDR prepared file vs the LUT tone-map of the original; dE > 8 or cast > 6 ->
  route rejected, side prepared again with the next route, one-line note. Match: "Re-prepare videos" button.
- Logs: GPU + driver, route + validation score, `-hwaccel` used, prepared pix_fmt.
- NVIDIA unchanged: synthetic HDR pair prepared with the v0.3.7 code and this build -> identical decoded-frame
  md5 (feea2498...); same filter string and args. CI pipeline test: route check + forced corruption
  (`PANO_TEST_CORRUPT_PREPARE`) must be caught and re-prepared; unit tests for the colour-sanity function.
- Mac: translocated / outside-Applications app -> "Move and restart" (ditto to /Applications, clear quarantine,
  relaunch), steps if it fails; read-only update errors show the same explanation. INSTALL.md updated.
- Update check: once per launch (cached), one retry after 3 s, "Couldn't check for updates (no internet?)".
- Sync: confidence < 0.2 with estimates > 1 min apart -> "may not be from the same match" + Back to Videos;
  confidence < 0.4 -> manual check banner + confirm checkbox. Footage note for compressed copies (name, sRGB
  tag, < 0.05 bit/pixel). Local: 46 unit tests + pipeline test PASS, Windows installer built.
- v0.3.8-beta.1 CI: Intel Mac job failed after 2 h (Homebrew dropped Intel bottles; brew upgraded deps from source). Fix: runner's brew snapshot, no upgrades, 40 min limit; released as v0.3.8-beta.3 (beta.2 was tagged without the fix and cancelled).
- dev CI after beta.3: arm64 link error (Rust cache pointed at Homebrew's old ffmpeg@8 8.1.3 dir after 8.1.4) -> versioned Cellar path in PKG_CONFIG_PATH; Intel: brew still rebuilt ~25 deps -> FFmpeg 8.1.4 + x264 + x265 built from source by scripts/build-ffmpeg-macos.sh, cached.
- **v0.3.8 stable**: beta.3 confirmed working by the user; dev fast-forwarded into main, tagged v0.3.8 from main.

# v0.3.9-beta.1 - Core ML for Broadcast on Apple-chip Macs
- Cause of "graphics card can't run the AI" on M-chip Macs: release built with `load-dynamic` only, so reco's
  CoreML EP (`#[cfg(feature = "coreml")]`) was compiled out; probe = ["CPU"].
- `coreml` feature (app -> panorama-core -> reco-detect -> ort/coreml), passed by CI for macos-arm64 only (app,
  pano). Windows/Intel feature sets unchanged. Engine patch 10: `RECO_DISABLE_COREML` + CPU retry when a CoreML
  session fails to load. Model cache: reco's `~/Library/Caches/reco/coreml-cache` (ORT `ModelCacheDirectory`).
- `broadcast::compare_inputs`: Core ML vs plain CPU session on the same inputs (detections conf > 0.25 matched
  by class + IoU >= 0.8, conf diff <= 0.1). macOS `ai_diagnostics` runs it once (synthetic input); failure or
  error -> RECO_DISABLE_COREML, CoreML dropped from providers (UI shows the Mac CPU message). Export logs the
  provider and retries AI setup once on the CPU if it fails with Core ML.
- UI: Mac wording without "graphics card", suggests exporting clips; no warning when Core ML runs.
- CI arm64: smoke self-check must say providers ["CoreML", "CPU"]; pipeline test runs `pano ai-check` on clip
  frames (must MATCH) and a 2 s Broadcast clip with Core ML vs RECO_DISABLE_COREML (mean diff < 3/255), prints fps.
- v0.3.9-beta.1 on a real M-chip Mac: Core ML registered (361/384 nodes) but the first inference failed in the
  post-processing head (GatherElements "Out of range value in index tensor": TopK indices -> Div/Mod -> Gather in
  16-bit on the Neural Engine); our check fell back to the CPU as designed. CI's virtual Mac has no Neural Engine,
  so it passed there.
- v0.3.9-beta.3 (beta.2 CI failed: no onnxruntime wheel for the runner Python; now optional): model split at `/model.23/Transpose_output_0` (backbone + 18-node head) by
  `scripts/split-yolo-head.py` (CI, macos-arm64; verified identical to the full model), engine patch 11 runs the
  backbone on Core ML and the head on the CPU. Local split test (CPU): 6 vs 6 detections, identical. CI ai-check
  now uses test photos with people (bus.jpg, zidane.jpg; >= 3 detections required). Notes: macOS 14.4+ recommended.

# v0.4.0-beta.1 - manual sync, notifications, prepare progress, lens picker, steady previews
- Sync: "Fix sync by hand" (`ManualSync.tsx`): per-side frame (`side_frame`, ffmpeg seek on the prepared file),
  scrubber, frame/second buttons, arrow keys (Shift = 1 s), 10 s sound waveform (`audio_peaks`, 8 kHz peaks).
  Offset = round((t_right - t_left) * fps) -> existing sync override. Opens by itself < 40 %, hint at 40-70 %.
- Notifications (`notify.rs`): the job worker calls `job_ended` for prepare/export (done/failed) and
  calibration > 30 s; sound optional; `request_user_attention` when unfocused; a click (focus / single-instance)
  opens that match (`take_pending_open`). Mac: explanation before `requestPermission`. Settings: notify + sound.
- Prepare steps: read -> convert (or "not needed") -> sound -> stability, each with time left (ffmpeg progress
  or an estimate ticker) + total; "why" key from the probe (fps / HDR / size / joined files) -> strings.ts.
- Venue: phone rows always visible ("not sure" highlighted when calibration was unsure); `lens_catalog` = whole
  database (8188 phone+lens entries, 214 brands, kind by name / focal length); recently used in settings;
  changing it on a calibrated venue starts calibration again.
- `suggest::steady_point`: steady part, 1 s clear of bumps/re-aims; used for test/broadcast previews (export
  `preview_at` override), venue/framing/sync previews, the match thumbnail and timeline thumbnails. 48 unit tests.

# v0.4.1-beta.1 - automatic lenses again, steady time left
- Cause: since v0.3 a file without a phone model got a lens from calibration scores (lowest reprojection error
  wins). On the 2008 match the guess was S23 Ultra / iPhone 11 (0.68 px vs 1.67 px for iPhone 13), and the venue
  saved it. Lower error does not mean a straighter pitch.
- `lensdetect::automatic`: file metadata, else iPhone 13 1x; `detect` (scoring) stays for `pano detect-lens` only.
  Calibration never applies a guessed lens. Only a picked lens is stored as "manual" for the venue.
- Migration (`Venue::migrate_auto_lenses`, on load/list): sides with source "auto" -> automatic, calibration
  dropped, `lens_reset` -> the Venue step calibrates again once. Picked lenses kept. `pano migrate-venue`.
  On a copy of the live "Home ground": Auto / Auto -> automatic / automatic.
- A new calibration cancels a running/queued one for the match (lens picked mid-calibration restarts with it).
- Prepare: one time left (step name + total), speed so far weighted by step size, eases 20 % per update,
  rises <= 10 % at once and at most every 10 s, unless a new slower step starts (one line says why). Sync opens
  while preparing; the running job shows in the sidebar on every page.
- Checks (Fit pitch, Panini, 3840x1080): short pair automatic (iPhone 13, no metadata) edges -79.8/+73.0/-32.6/
  +13.9 deg, x1.70, 5.7 % filled vs v0.3.3 calibration -78.7/+71.8/-32.2/+13.4, x1.67, 5.7 % (same lens params).
  2008 match automatic (iPhone 13 both, HandBrake files, no metadata): -82.4/+78.7/-37.2/+11.0 (161 deg wide,
  centre -13 deg), x1.77, 8.6 % filled; its saved venue (iPhone 11 guess): -76.3/+72.8, x1.62, 8.7 %.
