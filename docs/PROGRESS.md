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
