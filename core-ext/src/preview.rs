//! Live preview for the app: keeps both decoders and a renderer open and
//! returns JPEG frames of the stitched view (or the raw cameras).

use std::path::Path;

use anyhow::{Result, anyhow};
use reco_core::calibration::{FieldRoi, MatchCalibration};
use reco_core::source::YuvFrame;
use reco_io::ffmpeg::decoder::VideoDecoder;

use crate::sync::Timeline;
use crate::view::{Renderer, rgba_to_jpeg};

/// Pose for the preview camera.
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Pose {
    /// Yaw (rad).
    pub yaw: f32,
    /// Pitch (rad).
    pub pitch: f32,
    /// Vertical FOV (deg).
    pub fov: f32,
    /// Curved (cylindrical) projection.
    #[serde(default)]
    pub cylindrical: bool,
    /// Soft edge fill for areas no camera saw.
    #[serde(default)]
    pub fill: bool,
    /// Per-camera colour matching (+ manual adjustments).
    #[serde(default)]
    pub color: Option<[[f32; 6]; 2]>,
    /// Off-centre framing (overrides yaw / pitch / fov / cylindrical).
    #[serde(default)]
    pub frame: Option<crate::frame::Frame>,
    /// Seam position (fraction into the right camera's picture).
    #[serde(default)]
    pub seam: f32,
    /// Fill style (0 smart, 1 blur, 2 solid).
    #[serde(default)]
    pub fill_style: u8,
    /// Solid fill colour.
    #[serde(default)]
    pub fill_color: Option<[f32; 3]>,
}

impl Pose {
    /// Pose of a full-pitch view.
    pub fn from_view(v: &crate::view::FullPitchView) -> Self {
        Self {
            yaw: v.yaw,
            pitch: v.pitch,
            fov: v.fov,
            cylindrical: v.cylindrical,
            fill: v.fill,
            color: None,
            frame: v.frame,
            seam: 0.0,
            fill_style: v.fill_style,
            fill_color: Some(v.fill_color),
        }
    }

    /// Render pose (the projection centre for framed poses).
    pub fn render_pose(&self) -> (f32, f32) {
        match &self.frame {
            Some(f) => (f.yaw, 0.0),
            None => (self.yaw, self.pitch),
        }
    }

    fn apply(&self, r: &mut Renderer) {
        match &self.frame {
            Some(f) => {
                r.set_projection(f.projection.engine_kind(), f.param());
                r.set_window(Some(f.window));
                r.set_fov(crate::view::WINDOW_CLAMP_FOV);
            }
            None => {
                r.set_projection(if self.cylindrical { 1 } else { 0 }, 0.0);
                r.set_window(None);
                r.set_fov(self.fov);
            }
        }
        r.set_edge_fill(self.fill);
        r.set_fill_style(self.fill_style, self.fill_color.unwrap_or(crate::frame::BRAND_BLACK));
        r.set_seam_offset(self.seam);
        r.set_color_transfer(self.color.unwrap_or(crate::color::IDENTITY));
    }
}

/// Open decoders + renderer.
pub struct PreviewSession {
    left: VideoDecoder,
    right: VideoDecoder,
    renderer: Option<Renderer>,
    timeline: Timeline,
    fps: f64,
    last: Option<(YuvFrame, YuvFrame)>,
    /// Next timeline time the sequential decoders are positioned at.
    cursor: f64,
    outline: Option<FieldRoi>,
    outline_masks: Option<(String, YuvFrame, YuvFrame)>,
}

/// Decode the frame at (or just after) `secs` from a decoder.
fn frame_at(d: &mut VideoDecoder, secs: f64, fps: f64) -> Result<YuvFrame> {
    d.seek_to_secs(secs.max(0.0)).map_err(|e| anyhow!("seek: {e}"))?;
    let mut last = None;
    while let Some(f) = d.next_frame().map_err(|e| anyhow!("decode: {e}"))? {
        let ft = f.timestamp_us as f64 / 1e6;
        last = Some(f);
        if ft >= secs - 0.5 / fps {
            break;
        }
    }
    last.ok_or_else(|| anyhow!("no frame at {secs:.2}s"))
}

impl PreviewSession {
    /// Open a preview. `calibration` may be None (raw camera previews only).
    pub fn open(
        left: &Path,
        right: &Path,
        timeline: Timeline,
        calibration: Option<&MatchCalibration>,
        out_w: u32,
        out_h: u32,
    ) -> Result<Self> {
        reco_io::init();
        let l = VideoDecoder::open(left).map_err(|e| anyhow!("open left video: {e}"))?;
        let r = VideoDecoder::open(right).map_err(|e| anyhow!("open right video: {e}"))?;
        let fps = l.fps();
        let renderer = match calibration {
            Some(c) => Some(Renderer::new(c, out_w, out_h, l.width(), l.height())?),
            None => None,
        };
        Ok(Self {
            left: l,
            right: r,
            renderer,
            timeline: timeline,
            fps,
            last: None,
            cursor: -1.0,
            outline: None,
            outline_masks: None,
        })
    }

    /// Replace the calibration (after re-calibrating).
    pub fn set_calibration(&mut self, c: &MatchCalibration, out_w: u32, out_h: u32) -> Result<()> {
        self.renderer = Some(Renderer::new(c, out_w, out_h, self.left.width(), self.left.height())?);
        Ok(())
    }

    /// The stitch renderer (None before calibration).
    pub fn renderer_mut(&mut self) -> Option<&mut Renderer> {
        self.renderer.as_mut()
    }

    /// Change the sync offset.
    pub fn set_timeline(&mut self, t: Timeline) {
        self.timeline = t;
        self.cursor = -1.0;
    }

    /// Load the frame pair at timeline time `t` (seeks).
    pub fn seek(&mut self, t: f64) -> Result<()> {
        let lf = frame_at(&mut self.left, self.timeline.to_left(t), self.fps)?;
        let rf = frame_at(&mut self.right, self.timeline.to_right(t), self.fps)?;
        self.last = Some((lf, rf));
        self.cursor = t + 1.0 / self.fps;
        Ok(())
    }

    /// Advance sequentially by `step` seconds (cheap playback; no seek when
    /// moving forward a little).
    pub fn advance(&mut self, step: f64) -> Result<f64> {
        if self.cursor < 0.0 {
            self.seek(0.0)?;
            return Ok(0.0);
        }
        let target = self.cursor + step - 1.0 / self.fps;
        let frames = ((step * self.fps).round() as i64).max(1);
        let mut lf = None;
        let mut rf = None;
        for _ in 0..frames {
            lf = self.left.next_frame().map_err(|e| anyhow!("{e}"))?;
            rf = self.right.next_frame().map_err(|e| anyhow!("{e}"))?;
            if lf.is_none() || rf.is_none() {
                break;
            }
        }
        match (lf, rf) {
            (Some(l), Some(r)) => {
                self.last = Some((l, r));
                self.cursor = target + 1.0 / self.fps;
                Ok(target)
            }
            _ => Err(anyhow!("end of video")),
        }
    }

    /// Stitched JPEG of the current frame pair.
    pub fn stitched_jpeg(&mut self, pose: Pose, quality: u8) -> Result<Vec<u8>> {
        let (l, r) = self.last.as_ref().ok_or_else(|| anyhow!("no frame loaded"))?;
        let rd = self.renderer.as_mut().ok_or_else(|| anyhow!("not calibrated yet"))?;
        pose.apply(rd);
        let mut px = { let (yw, pt) = pose.render_pose(); rd.render(l, r, yw, pt) }?;
        let (w, h) = rd.size();
        if let Some(roi) = self.outline.clone() {
            // Draw the field outline over the picture (accent green).
            let key = serde_json::to_string(&roi).unwrap_or_default();
            if self.outline_masks.as_ref().is_none_or(|(k, _, _)| *k != key) {
                let (iw, ih) = rd.input_size();
                self.outline_masks = Some((
                    key,
                    crate::view::boundary_mask_frame(iw, ih, &roi.left),
                    crate::view::boundary_mask_frame(iw, ih, &roi.right),
                ));
            }
            let (_, lm, rm) = self.outline_masks.as_ref().expect("set above");
            // The mask must not be filled / feathered / colour-shifted.
            rd.set_edge_fill(false);
            rd.set_color_transfer(crate::color::IDENTITY);
            rd.set_seam_offset(0.0);
            let mask = { let (yw, pt) = pose.render_pose(); rd.render(lm, rm, yw, pt) };
            pose.apply(rd);
            let mask = mask?;
            for (p, m) in px.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                if m[0] as u32 + m[1] as u32 + m[2] as u32 > 450 {
                    p[0] = 34;
                    p[1] = 230;
                    p[2] = 94;
                }
            }
        }
        rgba_to_jpeg(&px, w, h, quality)
    }

    /// Draw this field outline over stitched previews (None = off).
    pub fn set_outline(&mut self, roi: Option<FieldRoi>) {
        self.outline = roi;
    }

    /// Stitched RGBA of the current frame pair.
    pub fn stitched_rgba(&mut self, pose: Pose) -> Result<(Vec<u8>, u32, u32)> {
        let (l, r) = self.last.as_ref().ok_or_else(|| anyhow!("no frame loaded"))?;
        let rd = self.renderer.as_mut().ok_or_else(|| anyhow!("not calibrated yet"))?;
        pose.apply(rd);
        let px = { let (yw, pt) = pose.render_pose(); rd.render(l, r, yw, pt) }?;
        let (w, h) = rd.size();
        Ok((px, w, h))
    }

    /// Raw camera JPEG (left = true) scaled to `width`.
    pub fn camera_jpeg(&self, left: bool, width: u32, quality: u8) -> Result<Vec<u8>> {
        let (l, r) = self.last.as_ref().ok_or_else(|| anyhow!("no frame loaded"))?;
        let f = if left { l } else { r };
        yuv_to_jpeg(f, width, quality)
    }
}

/// Convert a YUV420P frame to a scaled JPEG (BT.709 limited range).
pub fn yuv_to_jpeg(f: &YuvFrame, width: u32, quality: u8) -> Result<Vec<u8>> {
    let w = width.min(f.width).max(2);
    let h = ((f.height as u64 * w as u64 / f.width as u64) as u32).max(2);
    let cw = f.width.div_ceil(2);
    let mut rgb = vec![0u8; (w * h * 3) as usize];
    for y in 0..h {
        let sy = (y as u64 * f.height as u64 / h as u64) as u32;
        for x in 0..w {
            let sx = (x as u64 * f.width as u64 / w as u64) as u32;
            let yy = f.y[(sy * f.width + sx) as usize] as f32 - 16.0;
            let ci = ((sy / 2) * cw + sx / 2) as usize;
            let u = f.u[ci] as f32 - 128.0;
            let v = f.v[ci] as f32 - 128.0;
            let c = 1.164 * yy;
            let r = c + 1.793 * v;
            let g = c - 0.213 * u - 0.533 * v;
            let b = c + 2.112 * u;
            let o = ((y * w + x) * 3) as usize;
            rgb[o] = r.clamp(0.0, 255.0) as u8;
            rgb[o + 1] = g.clamp(0.0, 255.0) as u8;
            rgb[o + 2] = b.clamp(0.0, 255.0) as u8;
        }
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(
        &rgb,
        w,
        h,
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(out)
}
