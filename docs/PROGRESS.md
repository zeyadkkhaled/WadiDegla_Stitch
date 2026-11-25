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
| Broadcast view (bonus) | reco `--tracking field` via `setup_autocam` + 1.5 s lookahead; reco clamps the pose to its coverage boundary. | Short: 22 fps (ORT on CPU in dev build). No empty canvas (dark pixels found were shadows under the railing, verified by eye). |
| Start/end suggestion | 1 fps key-frame proxy (192x108). Camera-motion events classified as **re-aim** (framing changed) vs **bump** (framing returns); longest steady stretch between re-aims; quiet lead-in/tail (<40 % of median activity for >=2 min) trimmed; quiet >=8 min inside = half-time. Never trims automatically. | Full match: **4:33 - 36:42**. Checked by eye: left phone re-aimed at ~4:15-4:30, right phone covered by a finger at 36:42, play runs throughout -> both within 30 s. First version (relative activity threshold) wrongly reported an 11-min "half-time" during play; rewritten. 66 s for 37 min. |
| Tests / end-to-end | 23 unit tests (`cargo test -p panorama-core`). `scripts/run_all.{ps1,sh}` -> `pano run-all` -> `docs/report.md`. | |

Timings (RTX 3050 Ti Laptop, D3D11VA zero-copy decode + h264_nvenc): full-pitch 3840x1080 export **140 fps** (short) / **157 fps** (full match: 57,812 frames / 32 min in 6 m 09 s, 3.9 GB).

Before/after: `docs/phase2/short_before.jpg` -> `short_full_pitch_after.jpg`, `full_match_before.jpg` -> `full_match_after.jpg`.
