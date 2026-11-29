# Patches to engine/ (reco)

`engine/` is a `git subtree` of reco `main`. Every local change is listed here so it can be re-applied
or upstreamed after `git subtree pull`. All are marked `PANORAMA PATCH` in the source.
Defaults are unchanged: with none of the new setters called, reco behaves exactly as upstream.

| # | File(s) | What | Why |
|---|---|---|---|
| 1 | `crates/reco-io/src/ffmpeg/encoder.rs` | Set BT.709 primaries / transfer / matrix and limited range on the video encoder context. | Outputs were untagged; players guessed and some showed them washed out (round 2, Part 1). |
| 2 | `crates/reco-core/src/render/renderer.rs`, `render/pipeline.rs` | `set_color_transfer([[f32;6];2])`: per-camera YUV gain/offset fed into the shader's existing (previously always-identity) colour-transfer uniform. | Exposure / white-balance matching between the two phones (Part 1). |
| 3 | `crates/reco-core/src/shaders/fisheye.wgsl`, `renderer.rs`, `pipeline.rs` | `set_edge_fill(bool)`: outside a camera's picture, return a blurred, darkened extension of the nearest edge instead of transparent black (`lens_preview.z` flag; explicit-LOD sampling). Right plane only fills away from the seam. | Soft vignette instead of black holes when the pitch outline needs more than the cameras saw (Part 2). |
| 4 | `fisheye.wgsl`, `renderer.rs`, `pipeline.rs` | `set_cylindrical(bool)`: planes tessellated into a 96x48 grid (was one quad) and a cylindrical vertex projection (x linear in yaw, y = tan(elevation)); two uniforms appended (`mv`, `cyl`). | "Curved" full-pitch view: shows ~154 deg of pitch instead of ~107 deg without stretching (Part 2). |
| 5 | `crates/reco-core/src/session/mod.rs`, `session/frame_processing.rs` | `StitchSession::set_nv12_overlay(Option<Box<dyn FnMut(u64, &mut [u8], u32, u32)>>)`: a CPU callback that may draw on each NV12 frame (on a copy) just before it is handed to the encoder, including the frames flushed in `finish()`. | Burn the match clock / score bug into the export in the same render pass (Part 5). |
| 6 | `fisheye.wgsl`, `renderer.rs`, `pipeline.rs` | `set_projection(kind, d)` (0 flat, 1 cylindrical, 2 Panini with strength d) and `set_window([x_l, x_r, y_b, y_t])`: an off-centre (lens-shift) window in projection coordinates; flat / Panini are computed in homogeneous form so the GPU clips exactly. `set_seam_offset(f)`: moves the seam blend into the right camera's picture (uses the spare `lens_preview.w`). Uniform `cyl` re-purposed to `[mode, d, 0, 0]`, new uniform `win`. `set_cylindrical` still works. | Asymmetric framing (each end of the pitch framed on its own), Panini projection, seam position control (v0.3, Part 3). |
| 7 | `fisheye.wgsl`, `renderer.rs`, `pipeline.rs` (extends 3) | With edge fill on, each plane is drawn twice: a fill pass on a 3x larger grid (`lens_preview.z = 1`: only areas the camera didn't see) and then the picture pass (`z = 2`: picture only, border feathered). New uniform `fillp` + `set_fill_style(style, colour)`: 0 smart (sky gradient / blurred stretch), 1 blur, 2 solid colour. | Areas no camera saw are filled in every framing mode, never black, and a fill never covers the other camera's picture (v0.3, Part 4). |
| 8 | `fisheye.wgsl`, `renderer.rs` (extends 6) | Cylindrical mode gets a straightening factor k in `cyl.y` (`set_projection(1, k)`, k clamped to 0..0.6): x = tan(k lon) / k, y = tan(lat) / cos(k lon); k = 0 is exactly the old cylinder. `set_cylindrical(true)` resets k to 0. | "Curved (stretched)" curvature slider (v0.3.2, Part 2). Panini and Flat are unchanged. |

To re-apply after a subtree pull: `git diff <old-subtree-commit> -- engine/` from this repo's history, or search
for `PANORAMA PATCH`.
