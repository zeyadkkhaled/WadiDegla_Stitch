//! Rendering helpers on top of reco's `StitchRenderer`:
//!
//! * [`Renderer`]: render a stitched RGBA frame from two YUV frames at a
//!   given pose (used for previews and analysis).
//! * [`solve_full_pitch`]: find the widest fixed virtual-camera pose for a
//!   given output aspect that shows **no empty (black) canvas at all**. This is
//!   the engine-level answer to the "bow-tie" wedges: instead of rendering a
//!   16:9 view that includes areas neither camera saw and cropping afterwards,
//!   we ask reco's renderer for exactly the largest fully-covered view.
//!
//! Coverage is measured by rendering flat grey frames through the real
//! stitch shader and counting pixels that stay black, so it automatically
//! accounts for lens model, plane layout and blending.

use anyhow::{Result, anyhow};
use reco_core::calibration::{FieldRoi, MatchCalibration};
use reco_core::gpu::GpuContext;
use reco_core::render::planes::YuvPlanes;
use reco_core::render::renderer::InputFormat;
use reco_core::render::stitch_renderer::StitchRenderer;
use reco_core::render::viewport::ViewportConfig;
use reco_core::source::YuvFrame;
use serde::{Deserialize, Serialize};

/// Seam blend width used everywhere (matches reco CLI default).
pub const BLEND_WIDTH: f32 = 0.15;

/// Stitch renderer with synchronous RGBA readback.
pub struct Renderer {
    inner: StitchRenderer,
    width: u32,
    height: u32,
    in_w: u32,
    in_h: u32,
}

impl Renderer {
    /// Create a renderer for `out_w`x`out_h` output from `in_w`x`in_h` inputs.
    pub fn new(cal: &MatchCalibration, out_w: u32, out_h: u32, in_w: u32, in_h: u32) -> Result<Self> {
        let gpu = GpuContext::new_blocking().map_err(|e| anyhow!("graphics card init failed: {e}"))?;
        Self::with_gpu(gpu, cal, out_w, out_h, in_w, in_h)
    }

    /// Like [`Renderer::new`] with an existing GPU context.
    pub fn with_gpu(
        gpu: GpuContext,
        cal: &MatchCalibration,
        out_w: u32,
        out_h: u32,
        in_w: u32,
        in_h: u32,
    ) -> Result<Self> {
        let viewport = ViewportConfig {
            width: out_w,
            height: out_h,
            blend_width: BLEND_WIDTH,
            rig_tilt: cal.rig_tilt as f32,
            rig_roll: cal.rig_roll as f32,
            lens_correction_amount: cal.lens_correction_amount,
            ..Default::default()
        };
        let inner = StitchRenderer::new(
            cal.clone(),
            gpu,
            viewport,
            in_w,
            in_h,
            reco_core::wgpu::TextureFormat::Rgba8Unorm,
            InputFormat::Yuv420p,
        )
        .map_err(|e| anyhow!("stitch renderer: {e}"))?;
        Ok(Self {
            inner,
            width: out_w,
            height: out_h,
            in_w,
            in_h,
        })
    }

    /// Output size.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Input size expected.
    pub fn input_size(&self) -> (u32, u32) {
        (self.in_w, self.in_h)
    }

    /// Set the vertical field of view (degrees).
    pub fn set_fov(&mut self, fov: f32) {
        self.inner.pipeline_mut().set_fov(fov);
    }

    /// Curved (cylindrical) projection.
    pub fn set_cylindrical(&mut self, on: bool) {
        self.inner.pipeline_mut().set_cylindrical(on);
    }

    /// Projection kind (0 flat, 1 curved, 2 Panini) and Panini strength.
    pub fn set_projection(&mut self, kind: u8, d: f32) {
        self.inner.pipeline_mut().set_projection(kind, d);
    }

    /// Off-centre window in projection coordinates (None = symmetric).
    pub fn set_window(&mut self, w: Option<[f32; 4]>) {
        self.inner.pipeline_mut().set_window(w);
    }

    /// Seam position (fraction into the right camera's picture).
    pub fn set_seam_offset(&mut self, o: f32) {
        self.inner.pipeline_mut().set_seam_offset(o);
    }

    /// Fill style (0 smart, 1 blur, 2 solid colour).
    pub fn set_fill_style(&mut self, style: u8, color: [f32; 3]) {
        self.inner.pipeline_mut().set_fill_style(style, color);
    }

    /// Render a full-pitch view (applies its projection / window / fill).
    pub fn render_view(&mut self, left: &YuvFrame, right: &YuvFrame, v: &FullPitchView) -> Result<Vec<u8>> {
        apply_view(self.inner.pipeline_mut(), v);
        let (yaw, pitch) = v.pose();
        self.render(left, right, yaw, pitch)
    }

    /// Soft edge fill for areas no camera saw.
    pub fn set_edge_fill(&mut self, on: bool) {
        self.inner.pipeline_mut().set_edge_fill(on);
    }

    /// Per-camera colour matching (see [`crate::color`]).
    pub fn set_color_transfer(&mut self, t: [[f32; 6]; 2]) {
        self.inner.pipeline_mut().set_color_transfer(t);
    }

    /// Current vertical field of view (degrees).
    pub fn fov(&self) -> f32 {
        self.inner.pipeline().fov()
    }

    /// reco's own maximum "no black" vertical FOV estimate.
    pub fn reco_max_fov(&self) -> f32 {
        self.inner.max_fov_degrees()
    }

    /// Render and read back RGBA synchronously.
    pub fn render(&mut self, left: &YuvFrame, right: &YuvFrame, yaw: f32, pitch: f32) -> Result<Vec<u8>> {
        let l = YuvPlanes {
            y: &left.y,
            u: &left.u,
            v: &left.v,
        };
        let r = YuvPlanes {
            y: &right.y,
            u: &right.u,
            v: &right.v,
        };
        // The readback is triple-buffered; render once then drain the
        // pipeline, keeping the newest frame.
        let mut last: Option<Vec<u8>> = None;
        if let Some(d) = self
            .inner
            .render_and_readback_rgba(&l, &r, yaw, pitch)
            .map_err(|e| anyhow!("render: {e}"))?
        {
            last = Some(d.to_vec());
        }
        while let Some(d) = self.inner.flush_rgba().map_err(|e| anyhow!("readback: {e}"))? {
            last = Some(d.to_vec());
        }
        last.ok_or_else(|| anyhow!("renderer returned no frame"))
    }
}

/// A flat test frame (uniform luma) of the given size.
pub fn flat_frame(w: u32, h: u32, luma: u8) -> YuvFrame {
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    YuvFrame {
        y: vec![luma; (w * h) as usize],
        u: vec![128; (cw * ch) as usize],
        v: vec![128; (cw * ch) as usize],
        width: w,
        height: h,
        timestamp_us: 0,
    }
}

/// Frame with the field polygon painted bright and everything else dark.
pub fn roi_mask_frame(w: u32, h: u32, poly: &[[f64; 2]]) -> YuvFrame {
    let mut f = flat_frame(w, h, 40);
    if poly.len() >= 3 {
        for y in 0..h {
            let ny = (y as f64 + 0.5) / h as f64;
            for x in 0..w {
                let nx = (x as f64 + 0.5) / w as f64;
                if reco_core::projection::point_in_polygon([nx, ny], poly) {
                    f.y[(y * w + x) as usize] = 235;
                }
            }
        }
    }
    f
}

/// Pixel-coverage statistics for one rendered view.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Coverage {
    /// Black pixels in the top half.
    pub top: u32,
    /// Black pixels in the bottom half.
    pub bottom: u32,
    /// Black pixels in the left half.
    pub left: u32,
    /// Black pixels in the right half.
    pub right: u32,
    /// Total black pixels.
    pub total: u32,
}

/// Count near-black pixels in an RGBA buffer.
pub fn coverage_of(rgba: &[u8], w: u32, h: u32) -> Coverage {
    let mut c = Coverage::default();
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let s = rgba[i] as u32 + rgba[i + 1] as u32 + rgba[i + 2] as u32;
            if s < 24 {
                c.total += 1;
                if y < h / 2 {
                    c.top += 1;
                } else {
                    c.bottom += 1;
                }
                if x < w / 2 {
                    c.left += 1;
                } else {
                    c.right += 1;
                }
            }
        }
    }
    c
}

/// Result of [`solve_full_pitch`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct FullPitchView {
    /// Yaw (radians).
    pub yaw: f32,
    /// Pitch (radians).
    pub pitch: f32,
    /// Vertical FOV (degrees), already including the safety margin.
    pub fov: f32,
    /// Largest FOV with zero black pixels found by the search (degrees).
    pub max_fov: f32,
    /// Output aspect ratio (width / height).
    pub aspect: f32,
    /// Fraction of the field outline's pixels touching the left/right edge
    /// of the view (0 = whole field width visible), when an outline is known.
    pub field_cut_left: Option<f32>,
    /// See `field_cut_left`.
    pub field_cut_right: Option<f32>,
    /// How this view was chosen.
    #[serde(default)]
    pub framing: Framing,
    /// Fill areas no camera saw with a soft blurred edge (instead of black).
    #[serde(default)]
    pub fill: bool,
    /// Curved (cylindrical) projection instead of flat (perspective).
    #[serde(default)]
    pub cylindrical: bool,
    /// Off-centre framing (projection + window). When set it replaces
    /// yaw / pitch / fov / cylindrical for rendering.
    #[serde(default)]
    pub frame: Option<crate::frame::Frame>,
    /// Hash of the venue settings this view was computed for (cache check).
    #[serde(default)]
    pub sig: u64,
    /// Fill style for areas no camera saw (0 smart, 1 blur, 2 solid).
    #[serde(default)]
    pub fill_style: u8,
    /// Solid fill colour (sRGB 0..1).
    #[serde(default = "brand_black")]
    pub fill_color: [f32; 3],
}

fn brand_black() -> [f32; 3] {
    crate::frame::BRAND_BLACK
}

impl FullPitchView {
    /// Render pose (yaw, pitch): the projection centre for framed views.
    pub fn pose(&self) -> (f32, f32) {
        match &self.frame {
            Some(f) => (f.yaw, 0.0),
            None => (self.yaw, self.pitch),
        }
    }
}

/// Small FOV used for reco's coverage clamp when a window is set: the clamp
/// then only keeps the projection centre inside the panorama (the window,
/// not the FOV, decides what is visible).
pub const WINDOW_CLAMP_FOV: f32 = 20.0;

/// Configure a reco pipeline for a full-pitch view.
pub fn apply_view(p: &mut reco_core::render::pipeline::StitchPipeline, v: &FullPitchView) {
    p.set_edge_fill(v.fill);
    p.set_fill_style(v.fill_style, v.fill_color);
    match &v.frame {
        Some(f) => {
            p.set_projection(f.projection.engine_kind(), f.param());
            p.set_window(Some(f.window));
            p.set_fov(WINDOW_CLAMP_FOV);
        }
        None => {
            p.set_projection(if v.cylindrical { 1 } else { 0 }, 0.0);
            p.set_window(None);
            p.set_fov(v.fov);
        }
    }
}

/// View from a frame (fill decided by the caller).
pub fn view_from_frame(f: crate::frame::Frame, aspect: f32, framing: Framing) -> FullPitchView {
    FullPitchView {
        yaw: f.yaw,
        pitch: 0.0,
        fov: f.vfov_deg(),
        max_fov: f.vfov_deg(),
        aspect,
        field_cut_left: Some(0.0),
        field_cut_right: Some(0.0),
        framing,
        fill: true,
        cylindrical: f.projection == crate::frame::Projection::Curved,
        frame: Some(f),
        sig: 0,
        fill_style: 0,
        fill_color: crate::frame::BRAND_BLACK,
    }
}

/// Whole-pitch fits Auto chooses from (Panini, Curved), best first, scored
/// exactly as in v0.3.0/v0.3.1.
pub fn fit_options(cal: &MatchCalibration, in_w: u32, in_h: u32, aspect: f32, roi: &FieldRoi, panini: f32, curve: f32, margin: f32) -> Result<Vec<crate::frame::ProjectionOption>> {
    use crate::frame::{Projection, ProjectionOption, fit_frame, score};
    let mut out = Vec::new();
    for (p, param) in [(Projection::Panini, panini), (Projection::Curved, curve)] {
        let Ok(fr) = fit_frame(cal, roi, p, param, aspect, margin) else { continue };
        let v = view_from_frame(fr, aspect, Framing::FitPitch);
        let empty = empty_fraction(cal, in_w, in_h, &v)?;
        let g = fr.edge_growth();
        out.push(ProjectionOption {
            view: Some(v),
            outside: 0.0,
            bend: crate::frame::line_bend(cal, roi, &fr),
            recommended: false,
            warning: None,
            frame: fr,
            edge_growth: g,
            empty,
            score: score(g, empty, p),
        });
    }
    out.sort_by(|a, b| a.score.total_cmp(&b.score));
    if out.is_empty() {
        return Err(anyhow!("the outline could not be fitted"));
    }
    Ok(out)
}

/// The classic v0.1/v0.2 flat view: symmetric, cropped so nothing is empty.
pub fn flat_cropped(cal: &MatchCalibration, in_w: u32, in_h: u32, aspect: f32) -> Result<FullPitchView> {
    let mut v = solve_full_pitch(cal, in_w, in_h, &SolveOptions { aspect, cylindrical: false, ..Default::default() })?;
    v.framing = Framing::NoEmpty;
    Ok(v)
}

/// The three looks for the comparison strip: Panini and Curved fitted to the
/// whole pitch, Flat cropped (no empty areas). With numbers, the
/// "Recommended" flag (lowest overall score) and an alert for a poor
/// Flat / Curved choice. Order: Panini, Curved, Flat.
pub fn projection_options(cal: &MatchCalibration, in_w: u32, in_h: u32, aspect: f32, roi: &FieldRoi, panini: f32, curve: f32, margin: f32, flat_aspect: Option<f32>) -> Result<Vec<crate::frame::ProjectionOption>> {
    use crate::frame::{Frame, Projection, ProjectionOption, score_all, warning_for};
    let fits = fit_options(cal, in_w, in_h, aspect, roi, panini, curve, margin)?;
    let get = |p: Projection| fits.iter().find(|o| o.frame.projection == p).cloned();
    let mut out: Vec<ProjectionOption> = Vec::new();
    if let Some(o) = get(Projection::Panini) {
        out.push(o);
    }
    if let Some(o) = get(Projection::Curved) {
        out.push(o);
    }
    if let Ok(v) = flat_cropped(cal, in_w, in_h, flat_aspect.unwrap_or(aspect)) {
        let half_h = (v.aspect * (v.fov.to_radians() / 2.0).tan()).atan();
        let g = 1.0 / half_h.cos().powi(2);
        let empty = empty_fraction(cal, in_w, in_h, &v)?;
        let outside = crate::frame::outline_outside_flat(cal, roi, v.yaw, v.pitch, v.fov, v.aspect);
        out.push(ProjectionOption {
            frame: Frame::new(Projection::Flat, 0.0, v.yaw, [0.0; 4]),
            view: Some(v),
            edge_growth: g,
            empty,
            outside,
            bend: 0.0,
            score: crate::frame::score(g, empty, Projection::Flat),
            recommended: false,
            warning: None,
        });
    }
    let all: Vec<f32> = out.iter().map(|o| score_all(o.edge_growth, o.empty, o.outside, o.frame.projection)).collect();
    if let Some((best, _)) = all.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)) {
        out[best].recommended = true;
    }
    let panini_score = out.iter().find(|o| o.frame.projection == Projection::Panini).map(|o| o.score);
    for o in &mut out {
        let gap = panini_score.map(|p| o.score - p).unwrap_or(0.0);
        o.warning = warning_for(o.frame.projection, o.edge_growth, o.empty, o.outside, o.bend, gap);
    }
    Ok(out)
}

/// Framing rule for the full-pitch view.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Framing {
    /// The whole field outline inside the frame; uncovered corners filled.
    FitPitch,
    /// Largest view with no empty areas at all (may cut pitch corners).
    #[default]
    NoEmpty,
    /// Set by hand.
    Manual,
}

/// Options for [`solve_full_pitch`].
#[derive(Debug, Clone)]
pub struct SolveOptions {
    /// Output aspect (width / height), e.g. 3840/1080.
    pub aspect: f32,
    /// Analysis render width (pixels). 640 is plenty.
    pub analysis_width: u32,
    /// Shrink the found FOV by this fraction to stay clear of the coverage
    /// boundary (reco clamps the pose against its own, slightly
    /// conservative, boundary at encode time).
    pub safety: f32,
    /// Field outline to centre on (optional).
    pub field_roi: Option<FieldRoi>,
    /// Curved (cylindrical) projection.
    pub cylindrical: bool,
}

impl Default for SolveOptions {
    fn default() -> Self {
        Self {
            aspect: 3840.0 / 1080.0,
            analysis_width: 640,
            safety: 0.025,
            field_roi: None,
            cylindrical: false,
        }
    }
}

/// Find the widest fully-covered fixed view for an output aspect ratio.
///
/// `in_w`/`in_h` is the input video size. The calibration's rig tilt/roll
/// are honoured (they are applied identically at encode time).
/// Solved views by (calibration, input size, options): the search renders
/// many test frames, and switching projections back and forth asks for the
/// same views again (the preview must follow within about a second).
static SOLVE_CACHE: std::sync::Mutex<Vec<(u64, FullPitchView)>> = std::sync::Mutex::new(Vec::new());

pub fn solve_full_pitch(cal: &MatchCalibration, in_w: u32, in_h: u32, opts: &SolveOptions) -> Result<FullPitchView> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(cal).unwrap_or_default().hash(&mut h);
    (in_w, in_h, format!("{opts:?}")).hash(&mut h);
    let key = h.finish();
    if let Some(v) = SOLVE_CACHE.lock().ok().and_then(|c| c.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone())) {
        return Ok(v);
    }
    let v = solve_full_pitch_uncached(cal, in_w, in_h, opts)?;
    if let Ok(mut c) = SOLVE_CACHE.lock() {
        if c.len() >= 32 {
            c.remove(0);
        }
        c.push((key, v.clone()));
    }
    Ok(v)
}

fn solve_full_pitch_uncached(cal: &MatchCalibration, in_w: u32, in_h: u32, opts: &SolveOptions) -> Result<FullPitchView> {
    let aw = opts.analysis_width.max(64);
    let ah = ((aw as f32 / opts.aspect).round() as u32).max(16) & !1;
    let mut r = Renderer::new(cal, aw, ah, in_w, in_h)?;
    r.set_cylindrical(opts.cylindrical);
    let white = flat_frame(in_w, in_h, 180);

    let mut eval = |r: &mut Renderer, yaw: f32, pitch: f32, fov: f32| -> Result<Coverage> {
        r.set_fov(fov);
        let px = r.render(&white, &white, yaw, pitch)?;
        Ok(coverage_of(&px, aw, ah))
    };

    // 1. Horizontal centre. Render a very wide view and balance the empty
    //    margins left and right of the picture (or of the field outline,
    //    when one is drawn). Maximising the FOV with a free yaw would slide
    //    the view sideways to dodge the narrow "waist" at the seam and drop
    //    half the pitch, so yaw is fixed here.
    // Centre on the picture itself. (Centring on the field outline was
    // tried: automatic outlines include turf behind the goals and pulled
    // the view sideways.)
    let roi_masks = opts.field_roi.as_ref().and_then(|roi| {
        (roi.left.len() >= 3 && roi.right.len() >= 3)
            .then(|| (roi_mask_frame(in_w, in_h, &roi.left), roi_mask_frame(in_w, in_h, &roi.right)))
    });
    let wide_fov = 100.0f32;
    let margins = |r: &mut Renderer, yaw: f32| -> Result<f32> {
        r.set_fov(wide_fov);
        let px = r.render(&white, &white, yaw, 0.0)?;
        let thr = 24;
        let col_has = |x: u32| {
            (0..ah).any(|y| {
                let i = ((y * aw + x) * 4) as usize;
                px[i] as u32 + px[i + 1] as u32 + px[i + 2] as u32 > thr
            })
        };
        let left = (0..aw).find(|&x| col_has(x)).unwrap_or(aw) as f32;
        let right = (0..aw).rev().find(|&x| col_has(x)).map(|x| aw - 1 - x).unwrap_or(aw) as f32;
        Ok(left - right)
    };
    let yaw = bisect(-1.0, 1.0, |y| margins(&mut r, y))?.unwrap_or(0.0);

    // 2. For a fixed yaw, the pitch that balances empty area above / below.
    let balance = |r: &mut Renderer,
                   eval: &mut dyn FnMut(&mut Renderer, f32, f32, f32) -> Result<Coverage>,
                   fov: f32,
                   pitch: f32|
     -> Result<(f32, Coverage)> {
        let p = bisect(-1.2, 1.2, |p| {
            let c = eval(r, yaw, p, fov)?;
            Ok(c.top as f32 - c.bottom as f32)
        })?
        .unwrap_or(pitch);
        let c = eval(r, yaw, p, fov)?;
        Ok((p, c))
    };

    // 3. Binary search on FOV: largest with zero black pixels.
    let (mut lo, mut hi) = (5.0f32, 120.0f32);
    let (p0, c0) = balance(&mut r, &mut eval, lo, 0.0)?;
    if c0.total != 0 {
        return Err(anyhow!(
            "could not find any view without empty areas - check the calibration (the two cameras may not overlap)"
        ));
    }
    let mut best_pitch = p0;
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        let (p, c) = balance(&mut r, &mut eval, mid, best_pitch)?;
        if c.total == 0 {
            lo = mid;
            best_pitch = p;
        } else {
            hi = mid;
        }
        if hi - lo < 0.05 {
            break;
        }
    }
    let max_fov = lo;
    let fov = max_fov * (1.0 - opts.safety);
    // Re-centre at the final FOV (there is now a little slack).
    let (mut pitch, _) = balance(&mut r, &mut eval, fov, best_pitch)?;

    // Field outline: use the vertical slack to centre on the field, and
    // report whether the field is cut at the sides.
    let mut cut = (None, None);
    if let Some(roi) = &opts.field_roi
        && roi.left.len() >= 3
        && roi.right.len() >= 3
    {
        let (lm, rm) = roi_masks.as_ref().expect("checked");
        // Pitch range that keeps zero black at this FOV.
        let feasible = |r: &mut Renderer, p: f32| -> Result<bool> {
            r.set_fov(fov);
            let px = r.render(&white, &white, yaw, p)?;
            Ok(coverage_of(&px, aw, ah).total == 0)
        };
        let mut pmin = pitch;
        while pmin > pitch - 0.3 && feasible(&mut r, pmin - 0.005)? {
            pmin -= 0.005;
        }
        let mut pmax = pitch;
        while pmax < pitch + 0.3 && feasible(&mut r, pmax + 0.005)? {
            pmax += 0.005;
        }
        // Choose the pitch that shows the most field pixels.
        let mut best = (pitch, 0u64);
        let steps = (((pmax - pmin) / 0.005).round() as i32).max(0);
        for i in 0..=steps {
            let p = pmin + i as f32 * 0.005;
            r.set_fov(fov);
            let px = r.render(lm, rm, yaw, p)?;
            let n = px.chunks_exact(4).filter(|c| c[0] as u32 + c[1] as u32 + c[2] as u32 > 450).count() as u64;
            if n > best.1 {
                best = (p, n);
            }
        }
        pitch = best.0;
        r.set_fov(fov);
        let px = r.render(lm, rm, yaw, pitch)?;
        let col_frac = |x: u32| -> f32 {
            let mut n = 0;
            for y in 0..ah {
                let i = ((y * aw + x) * 4) as usize;
                if px[i] as u32 + px[i + 1] as u32 + px[i + 2] as u32 > 450 {
                    n += 1;
                }
            }
            n as f32 / ah as f32
        };
        cut = (Some(col_frac(0)), Some(col_frac(aw - 1)));
    }

    Ok(FullPitchView {
        frame: None,
        sig: 0,
        fill_style: 0,
        fill_color: crate::frame::BRAND_BLACK,
        yaw,
        pitch,
        fov,
        max_fov,
        aspect: opts.aspect,
        field_cut_left: cut.0,
        field_cut_right: cut.1,
        framing: Framing::NoEmpty,
        fill: false,
        cylindrical: opts.cylindrical,
    })
}

/// Frame where only the *real* pitch boundary of an outline is bright: the
/// polygon edges that do not run along the camera picture's own border
/// (those are where the camera's view ends, not where the pitch ends - e.g.
/// turf right in front of the phones, which spans ~180 degrees and could
/// never fit a frame).
pub fn boundary_mask_frame(w: u32, h: u32, poly: &[[f64; 2]]) -> YuvFrame {
    let mut f = flat_frame(w, h, 40);
    let on_border = |p: &[f64; 2]| p[0] < 0.015 || p[0] > 0.985 || p[1] < 0.015 || p[1] > 0.985;
    let n = poly.len();
    let thick = (w.max(h) as f64 * 0.004).max(2.0) as i64;
    // Keep the upper part of the outline: far touchline, far corners and the
    // goal mouths. The lower ends of the goal lines run towards the near
    // corners beside the phones (~80 degrees off-centre), which no flat
    // frame can show; they are left to the curved projection.
    let ys: Vec<f64> = poly.iter().filter(|p| !on_border(p)).map(|p| p[1]).collect();
    let ytop = ys.iter().cloned().fold(1.0, f64::min);
    let ybot = ys.iter().cloned().fold(0.0, f64::max);
    let ycut = ytop + 0.6 * (ybot - ytop).max(0.0);
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        if on_border(&a) || on_border(&b) {
            continue;
        }
        let steps = 400;
        for k in 0..=steps {
            let t = k as f64 / steps as f64;
            let ny = a[1] + (b[1] - a[1]) * t;
            if ny > ycut {
                continue;
            }
            let x = ((a[0] + (b[0] - a[0]) * t) * w as f64) as i64;
            let y = (ny * h as f64) as i64;
            for dy in -thick..=thick {
                for dx in -thick..=thick {
                    let (xx, yy) = (x + dx, y + dy);
                    if xx >= 0 && yy >= 0 && xx < w as i64 && yy < h as i64 {
                        f.y[(yy as u32 * w + xx as u32) as usize] = 235;
                    }
                }
            }
        }
    }
    f
}

/// Pixel margins (left, right, top, bottom) between the field outline and
/// the frame edges for a rendered mask view; `None` when no field is visible.
fn roi_margins(px: &[u8], w: u32, h: u32) -> Option<(f32, f32, f32, f32)> {
    let bright = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        px[i] as u32 + px[i + 1] as u32 + px[i + 2] as u32 > 450
    };
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0u32, h, 0u32);
    for y in 0..h {
        for x in 0..w {
            if bright(x, y) {
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
    }
    (x1 >= x0 && y1 >= y0).then(|| (x0 as f32, (w - 1 - x1) as f32, y0 as f32, (h - 1 - y1) as f32))
}

/// "Fit pitch": start from the widest view with no empty areas (same
/// projection) and widen it only if the field outline's real boundary (far
/// touchline, corners, goal mouths - see [`boundary_mask_frame`]) still
/// touches the left / right edge. Areas no camera saw that come into the
/// frame are shown with the soft edge fill. With the curved projection the
/// no-empty view usually already contains the whole pitch.
pub fn solve_fit_pitch(
    cal: &MatchCalibration,
    in_w: u32,
    in_h: u32,
    aspect: f32,
    roi: &FieldRoi,
    margin: f32,
    cylindrical: bool,
) -> Result<FullPitchView> {
    if roi.left.len() < 3 || roi.right.len() < 3 {
        return Err(anyhow!("draw the field outline on both cameras first"));
    }
    let base = solve_full_pitch(
        cal,
        in_w,
        in_h,
        &SolveOptions {
            aspect,
            cylindrical,
            ..Default::default()
        },
    )?;
    let aw = 640u32;
    let ah = ((aw as f32 / aspect).round() as u32).max(16) & !1;
    let mut r = Renderer::new(cal, aw, ah, in_w, in_h)?;
    r.set_cylindrical(cylindrical);
    let lm = boundary_mask_frame(in_w, in_h, &roi.left);
    let rm = boundary_mask_frame(in_w, in_h, &roi.right);
    let need = margin * aw as f32;
    let mut sides_ok = |r: &mut Renderer, fov: f32| -> Result<bool> {
        r.set_fov(fov);
        let px = r.render(&lm, &rm, base.yaw, base.pitch)?;
        Ok(roi_margins(&px, aw, ah).is_none_or(|m| m.0 >= need && m.1 >= need))
    };
    let mut fov = base.fov;
    if !sides_ok(&mut r, fov)? {
        let (mut lo, mut hi) = (fov, (fov * 1.8).min(120.0));
        if sides_ok(&mut r, hi)? {
            for _ in 0..12 {
                let mid = 0.5 * (lo + hi);
                if sides_ok(&mut r, mid)? {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
        }
        fov = hi;
        log::info!("fit-pitch: widened {:.1} -> {:.1} deg so the outline fits", base.fov, fov);
    }
    let mut out = FullPitchView {
        fov,
        framing: Framing::FitPitch,
        fill: false,
        cylindrical,
        field_cut_left: Some(0.0),
        field_cut_right: Some(0.0),
        ..base
    };
    out.fill = empty_fraction(cal, in_w, in_h, &out)? > 0.0;
    Ok(out)
}

/// Fraction of the frame that is empty canvas (no camera saw it) for a view.
pub fn empty_fraction(cal: &MatchCalibration, in_w: u32, in_h: u32, v: &FullPitchView) -> Result<f32> {
    let aw = 640u32;
    let ah = ((aw as f32 / v.aspect).round() as u32).max(16) & !1;
    let mut r = Renderer::new(cal, aw, ah, in_w, in_h)?;
    let white = flat_frame(in_w, in_h, 180);
    let mut v2 = *v;
    v2.fill = false;
    let px = r.render_view(&white, &white, &v2)?;
    Ok(coverage_of(&px, aw, ah).total as f32 / (aw * ah) as f32)
}

/// Pixels left empty (black) after the fill, as a share of the frame: grey
/// test frames, so any near-black pixel is a gap neither the picture nor the
/// fill reached (the dark wedges at the top / bottom of the seam).
pub fn unfilled_fraction(cal: &MatchCalibration, in_w: u32, in_h: u32, v: &FullPitchView, out_w: u32) -> Result<f32> {
    let ah = ((out_w as f32 / v.aspect).round() as u32).max(16) & !1;
    let mut r = Renderer::new(cal, out_w, ah, in_w, in_h)?;
    let grey = flat_frame(in_w, in_h, 180);
    let mut v2 = *v;
    v2.fill = true;
    let px = r.render_view(&grey, &grey, &v2)?;
    Ok(coverage_of(&px, out_w, ah).total as f32 / (out_w * ah) as f32)
}

/// Bisection for the zero crossing of an increasing-or-decreasing function.
/// Returns `None` when there is no sign change in `[a, b]`.
fn bisect(a: f32, b: f32, mut f: impl FnMut(f32) -> Result<f32>) -> Result<Option<f32>> {
    let (mut lo, mut hi) = (a, b);
    let mut flo = f(lo)?;
    let fhi = f(hi)?;
    if flo == 0.0 && fhi == 0.0 {
        return Ok(Some(0.5 * (a + b)));
    }
    if flo.signum() == fhi.signum() && flo != 0.0 && fhi != 0.0 {
        return Ok(None);
    }
    for _ in 0..22 {
        let mid = 0.5 * (lo + hi);
        let fm = f(mid)?;
        if fm == 0.0 {
            // Flat zero region: keep narrowing toward its middle.
            let left = bisect_edge(lo, mid, &mut f, flo)?;
            let right = bisect_edge(mid, hi, &mut f, fm)?;
            return Ok(Some(0.5 * (left + right)));
        }
        if fm.signum() == flo.signum() {
            lo = mid;
            flo = fm;
        } else {
            hi = mid;
        }
        if hi - lo < 1e-4 {
            break;
        }
    }
    Ok(Some(0.5 * (lo + hi)))
}

/// Find where `f` stops/starts being exactly zero between `a` and `b`.
fn bisect_edge(a: f32, b: f32, f: &mut impl FnMut(f32) -> Result<f32>, fa: f32) -> Result<f32> {
    let (mut lo, mut hi) = (a, b);
    let a_zero = fa == 0.0;
    for _ in 0..14 {
        let mid = 0.5 * (lo + hi);
        let z = f(mid)? == 0.0;
        if z == a_zero {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(0.5 * (lo + hi))
}

/// Encode an RGBA buffer as JPEG.
pub fn rgba_to_jpeg(rgba: &[u8], w: u32, h: u32, quality: u8) -> Result<Vec<u8>> {
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
    enc.encode(&rgb, w, h, image::ExtendedColorType::Rgb8)?;
    Ok(out)
}

/// Save an RGBA buffer as PNG or JPEG (by extension).
pub fn save_rgba(rgba: &[u8], w: u32, h: u32, path: &std::path::Path) -> Result<()> {
    let img = image::RgbaImage::from_raw(w, h, rgba.to_vec()).ok_or_else(|| anyhow!("bad buffer"))?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    image::DynamicImage::ImageRgba8(img).to_rgb8().save(path)?;
    Ok(())
}

/// Measured "no empty canvas" envelope for a moving virtual camera
/// (broadcast view): for each FOV and yaw, the pitch range whose view is
/// fully covered by picture.
#[derive(Debug, Clone)]
pub struct CoverageTable {
    fovs: Vec<f32>,
    yaws: Vec<f32>,
    /// ranges[f][y] = Some((pitch_min, pitch_max)) or None (no safe pitch).
    ranges: Vec<Vec<Option<(f32, f32)>>>,
    margin: f32,
}

impl CoverageTable {
    /// Measure the envelope for an output aspect ratio.
    pub fn build(cal: &MatchCalibration, in_w: u32, in_h: u32, aspect: f32) -> Result<Self> {
        let aw = 256u32;
        let ah = ((aw as f32 / aspect).round() as u32).max(16) & !1;
        let mut r = Renderer::new(cal, aw, ah, in_w, in_h)?;
        let white = flat_frame(in_w, in_h, 180);
        let fovs: Vec<f32> = (0..=6).map(|i| 20.0 + 6.0 * i as f32).collect(); // 20..56
        let yaws: Vec<f32> = (0..=32).map(|i| -1.0 + 0.0625 * i as f32).collect();
        let cov = |r: &mut Renderer, y: f32, p: f32, f: f32| -> Result<Coverage> {
            r.set_fov(f);
            let px = r.render(&white, &white, y, p)?;
            Ok(coverage_of(&px, aw, ah))
        };
        let mut ranges = Vec::with_capacity(fovs.len());
        for &f in &fovs {
            let mut row = Vec::with_capacity(yaws.len());
            for &y in &yaws {
                let mid = bisect(-0.8, 0.8, |p| {
                    let c = cov(&mut r, y, p, f)?;
                    Ok(c.top as f32 - c.bottom as f32)
                })?
                .unwrap_or(0.0);
                if cov(&mut r, y, mid, f)?.total != 0 {
                    row.push(None);
                    continue;
                }
                let mut bounds = [0f32; 2];
                for (k, up) in [true, false].into_iter().enumerate() {
                    let (mut ok, mut bad) = (mid, if up { 0.9 } else { -0.9 });
                    for _ in 0..8 {
                        let m = 0.5 * (ok + bad);
                        if cov(&mut r, y, m, f)?.total == 0 {
                            ok = m;
                        } else {
                            bad = m;
                        }
                    }
                    bounds[k] = ok;
                }
                row.push(Some((bounds[1], bounds[0])));
            }
            ranges.push(row);
        }
        Ok(Self {
            fovs,
            yaws,
            ranges,
            margin: 0.012,
        })
    }

    /// Safe pitch range at (fov index, yaw), conservative between grid yaws.
    fn range_at(&self, fi: usize, yaw: f32) -> Option<(f32, f32)> {
        let n = self.yaws.len();
        if yaw < self.yaws[0] || yaw > self.yaws[n - 1] {
            return None;
        }
        let pos = (yaw - self.yaws[0]) / (self.yaws[1] - self.yaws[0]);
        let i = (pos.floor() as usize).min(n - 1);
        let j = (i + 1).min(n - 1);
        let a = self.ranges[fi][i]?;
        let b = self.ranges[fi][j]?;
        let lo = a.0.max(b.0) + self.margin;
        let hi = a.1.min(b.1) - self.margin;
        (lo <= hi).then_some((lo, hi))
    }

    /// Clamp a pose so the view shows no empty canvas. FOV is only ever
    /// reduced, yaw only moved toward the centre.
    pub fn clamp(&self, yaw: f32, pitch: f32, fov: f32) -> (f32, f32, f32) {
        let mut fi = self.fovs.iter().position(|&f| f >= fov).unwrap_or(self.fovs.len() - 1);
        let mut fov = fov.min(self.fovs[fi]);
        loop {
            let mut y = yaw;
            for _ in 0..60 {
                if let Some((lo, hi)) = self.range_at(fi, y) {
                    return (y, pitch.clamp(lo, hi), fov);
                }
                y -= 0.02 * y.signum();
                if y.abs() < 0.02 {
                    y = 0.0;
                }
            }
            if fi == 0 {
                return (0.0, pitch, fov);
            }
            fi -= 1;
            fov = self.fovs[fi];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bisect_finds_crossing() {
        let r = bisect(-1.0, 1.0, |x| Ok(x - 0.3)).unwrap().unwrap();
        assert!((r - 0.3).abs() < 1e-3);
        assert!(bisect(0.0, 1.0, |x| Ok(x + 5.0)).unwrap().is_none());
    }

    #[test]
    fn bisect_centres_flat_zero_region() {
        // Zero between -0.2 and 0.4: answer should be ~0.1.
        let f = |x: f32| Ok(if x < -0.2 { x + 0.2 } else if x > 0.4 { x - 0.4 } else { 0.0 });
        let r = bisect(-1.0, 1.0, f).unwrap().unwrap();
        assert!((r - 0.1).abs() < 0.01, "{r}");
    }

    #[test]
    fn coverage_counts_quadrants() {
        let (w, h) = (4u32, 2u32);
        let mut px = vec![255u8; (w * h * 4) as usize];
        // Black top-left pixel.
        px[0..4].copy_from_slice(&[0, 0, 0, 255]);
        let c = coverage_of(&px, w, h);
        assert_eq!((c.total, c.top, c.left, c.bottom, c.right), (1, 1, 1, 0, 0));
    }
}
