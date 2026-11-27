//! Colour / exposure matching between the two cameras.
//!
//! Phones pick their own exposure and white balance, so the same grass can be
//! brighter or warmer on one side, which shows as a colour step at the seam.
//! We sample points both cameras see (the overlap), compare their average
//! Y / U / V, and move each camera halfway towards the other:
//! luma by a gain, chroma by an offset. The result is applied by reco's
//! stitch shader (`set_color_transfer`), so it costs nothing per frame.

use std::path::Path;

use anyhow::{Result, anyhow};
use reco_core::calibration::MatchCalibration;
use reco_core::detect::detector::CameraId;
use reco_core::projection::panorama_to_camera;
use reco_core::render::scene::SceneGeometry;
use reco_core::source::YuvFrame;
use reco_io::ffmpeg::decoder::VideoDecoder;
use serde::{Deserialize, Serialize};

use crate::sync::Timeline;

/// Identity transfer (no change).
pub const IDENTITY: [[f32; 6]; 2] = [[1.0, 1.0, 1.0, 0.0, 0.0, 0.0]; 2];

/// Result of [`compute`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct ColorMatch {
    /// `[left, right]`, each `[sy, su, sv, oy, ou, ov]`.
    pub transfer: [[f32; 6]; 2],
    /// Mean (Y, U, V) of the overlap in the left camera (Y 0..1, U/V -0.5..0.5).
    pub left_mean: [f32; 3],
    /// Same for the right camera.
    pub right_mean: [f32; 3],
    /// Overlap samples used.
    pub samples: usize,
}

/// Points (left uv, right uv) seen by both cameras, normalised [0,1].
pub fn overlap_points(cal: &MatchCalibration) -> Vec<((f32, f32), (f32, f32))> {
    let aspect = cal.left.width as f32 / cal.left.height.max(1) as f32;
    let scene = SceneGeometry::from_layout_with_aspect(&cal.layout, aspect);
    let mut pts = Vec::new();
    let mut yaw = -0.6f32;
    while yaw <= 0.6 {
        let mut pitch = -0.5f32;
        while pitch <= 0.3 {
            if let (Some(l), Some(r)) = (
                panorama_to_camera(yaw, pitch, CameraId::Left, cal, &scene),
                panorama_to_camera(yaw, pitch, CameraId::Right, cal, &scene),
            ) {
                let inside = |p: (f32, f32)| p.0 > 0.02 && p.0 < 0.98 && p.1 > 0.02 && p.1 < 0.98;
                if inside(l) && inside(r) {
                    pts.push((l, r));
                }
            }
            pitch += 0.01;
        }
        yaw += 0.005;
    }
    pts
}

/// Sample (Y, U, V) in shader units at normalised `p` (3x3 average).
fn sample(f: &YuvFrame, p: (f32, f32)) -> [f32; 3] {
    let (w, h) = (f.width as i32, f.height as i32);
    let cx = (p.0 * w as f32) as i32;
    let cy = (p.1 * h as f32) as i32;
    let (cw, ch) = ((w + 1) / 2, (h + 1) / 2);
    let mut acc = [0f32; 3];
    let mut n = 0f32;
    for dy in -1..=1 {
        for dx in -1..=1 {
            let x = (cx + dx * 2).clamp(0, w - 1);
            let y = (cy + dy * 2).clamp(0, h - 1);
            let yv = f.y[(y * w + x) as usize] as f32;
            let ci = ((y / 2).min(ch - 1) * cw + (x / 2).min(cw - 1)) as usize;
            acc[0] += (yv - 16.0) / 219.0;
            acc[1] += (f.u[ci] as f32 - 128.0) / 224.0;
            acc[2] += (f.v[ci] as f32 - 128.0) / 224.0;
            n += 1.0;
        }
    }
    [acc[0] / n, acc[1] / n, acc[2] / n]
}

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
    last.ok_or_else(|| anyhow!("no frame at {secs:.1}s"))
}

/// Pure maths: transfer that moves both cameras halfway towards each other.
pub fn transfer_from_means(l: [f32; 3], r: [f32; 3]) -> [[f32; 6]; 2] {
    let ty = 0.5 * (l[0] + r[0]);
    let tu = 0.5 * (l[1] + r[1]);
    let tv = 0.5 * (l[2] + r[2]);
    // Keep gains modest: a bad sample must never wreck the picture.
    let gain = |m: f32| if m > 0.03 { (ty / m).clamp(0.8, 1.25) } else { 1.0 };
    let off = |t: f32, m: f32| (t - m).clamp(-0.06, 0.06);
    [
        [gain(l[0]), 1.0, 1.0, 0.0, off(tu, l[1]), off(tv, l[2])],
        [gain(r[0]), 1.0, 1.0, 0.0, off(tu, r[1]), off(tv, r[2])],
    ]
}

/// Measure the overlap on a few frames spread over `[start, end]` of the
/// match timeline and return the transfer.
pub fn compute(
    cal: &MatchCalibration,
    left: &Path,
    right: &Path,
    tl: &Timeline,
    start: f64,
    end: f64,
) -> Result<ColorMatch> {
    reco_io::init();
    let pts = overlap_points(cal);
    if pts.len() < 50 {
        return Err(anyhow!("cameras barely overlap ({} points); colour matching skipped", pts.len()));
    }
    // Thin out to at most ~1500 points.
    let step = (pts.len() / 1500).max(1);
    let pts: Vec<_> = pts.into_iter().step_by(step).collect();
    let mut ld = VideoDecoder::open(left).map_err(|e| anyhow!("{e}"))?;
    let mut rd = VideoDecoder::open(right).map_err(|e| anyhow!("{e}"))?;
    let fps = ld.fps();
    let (a, b) = (start.max(0.0), end.min(tl.duration()).max(start + 1.0));
    let mut ls: Vec<[f32; 3]> = Vec::new();
    let mut rs: Vec<[f32; 3]> = Vec::new();
    for i in 0..5 {
        let t = a + (b - a) * (i as f64 + 0.5) / 5.0;
        let (Ok(lf), Ok(rf)) = (frame_at(&mut ld, tl.to_left(t), fps), frame_at(&mut rd, tl.to_right(t), fps)) else {
            continue;
        };
        for (lp, rp) in &pts {
            let lv = sample(&lf, *lp);
            let rv = sample(&rf, *rp);
            // Skip clipped highlights / deep shadows: exposure differs there.
            if lv[0] > 0.05 && lv[0] < 0.95 && rv[0] > 0.05 && rv[0] < 0.95 {
                ls.push(lv);
                rs.push(rv);
            }
        }
    }
    if ls.len() < 100 {
        return Err(anyhow!("not enough usable overlap samples for colour matching"));
    }
    let median = |v: &[[f32; 3]], k: usize| {
        let mut c: Vec<f32> = v.iter().map(|x| x[k]).collect();
        c.sort_by(|a, b| a.partial_cmp(b).unwrap());
        c[c.len() / 2]
    };
    let lm = [median(&ls, 0), median(&ls, 1), median(&ls, 2)];
    let rm = [median(&rs, 0), median(&rs, 1), median(&rs, 2)];
    Ok(ColorMatch {
        transfer: transfer_from_means(lm, rm),
        left_mean: lm,
        right_mean: rm,
        samples: ls.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halfway_match() {
        let t = transfer_from_means([0.5, 0.0, 0.02], [0.4, 0.02, 0.0]);
        // Left darkened, right brightened towards 0.45.
        assert!((t[0][0] * 0.5 - 0.45).abs() < 1e-4);
        assert!((t[1][0] * 0.4 - 0.45).abs() < 1e-4);
        // Chroma offsets meet in the middle.
        assert!((0.0 + t[0][4] - (0.02 + t[1][4])).abs() < 1e-6);
        assert!((0.02 + t[0][5] - (0.0 + t[1][5])).abs() < 1e-6);
    }

    #[test]
    fn gains_are_clamped() {
        let t = transfer_from_means([0.9, 0.0, 0.0], [0.1, 0.0, 0.0]);
        assert!(t[0][0] >= 0.8 && t[1][0] <= 1.25);
    }
}
