//! Per-camera phone / lens detection.
//!
//! 1. Metadata: every format + stream tag of the original file (Apple
//!    `com.apple.quicktime.make/model/software`, Android `manufacturer/model`,
//!    lens model and focal lengths when present). A known model picks that
//!    model's main (1x) lens, or the ultra-wide when the 35 mm-equivalent focal
//!    length says 0.5x.
//! 2. No usable metadata (exported / edited files): try candidate profiles and
//!    score them. Cheap first pass: how straight the far touchline is after
//!    undistorting it with each profile. Then a real calibration for the best
//!    few per camera: matches, reco's confidence and reprojection error.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reco_core::calibration::CameraParams;
use serde::{Deserialize, Serialize};

use crate::lens::{self, LensCandidate, LensChoice};
use crate::media;

/// What a file says about the camera that recorded it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CameraId {
    /// Manufacturer ("Apple", "samsung", ...).
    pub make: Option<String>,
    /// Model ("iPhone 14 Pro", "SM-S911B", ...).
    pub model: Option<String>,
    /// OS / firmware version.
    pub software: Option<String>,
    /// Lens description when the phone writes one.
    pub lens_model: Option<String>,
    /// Focal length (mm) when present.
    pub focal_mm: Option<f32>,
    /// 35 mm-equivalent focal length when present.
    pub focal_35mm: Option<f32>,
    /// Writing application (e.g. "HandBrake 1.11.2" = re-encoded, metadata lost).
    pub encoder: Option<String>,
    /// All tags, for diagnostics.
    pub tags: BTreeMap<String, String>,
}

impl CameraId {
    /// "iPhone 14 Pro" / "Samsung SM-S911B" / None.
    pub fn display(&self) -> Option<String> {
        let model = self.model.clone()?;
        match &self.make {
            Some(m) if !model.to_lowercase().contains(&m.to_lowercase()) && !m.eq_ignore_ascii_case("apple") => {
                Some(format!("{m} {model}"))
            }
            _ => Some(model),
        }
    }
}

#[derive(Deserialize)]
struct TagsOut {
    #[serde(default)]
    format: Option<TagHolder>,
    #[serde(default)]
    streams: Vec<TagHolder>,
}

#[derive(Deserialize)]
struct TagHolder {
    #[serde(default)]
    tags: BTreeMap<String, String>,
}

/// Read all metadata tags of a file (format + every stream).
pub fn identify(path: &Path) -> Result<CameraId> {
    let out = media::command("ffprobe")
        .args(["-v", "error", "-show_entries", "format_tags:stream_tags", "-of", "json"])
        .arg(path)
        .output()
        .context("run ffprobe")?;
    let t: TagsOut = serde_json::from_slice(&out.stdout).context("parse ffprobe tags")?;
    let mut tags = BTreeMap::new();
    for h in t.format.into_iter().chain(t.streams) {
        for (k, v) in h.tags {
            tags.entry(k.to_lowercase()).or_insert(v);
        }
    }
    let find = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|k| tags.get(*k))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let num = |keys: &[&str]| -> Option<f32> {
        find(keys).and_then(|v| v.split(|c: char| !(c.is_ascii_digit() || c == '.')).find(|s| !s.is_empty())?.parse().ok())
    };
    Ok(CameraId {
        make: find(&["com.apple.quicktime.make", "make", "com.android.manufacturer", "manufacturer"]),
        model: find(&["com.apple.quicktime.model", "model", "com.android.model"]),
        software: find(&["com.apple.quicktime.software", "software", "com.android.version"]),
        lens_model: find(&["com.apple.quicktime.camera.lens_model", "lens_model", "lensmodel"]),
        focal_mm: num(&["com.apple.quicktime.camera.focal_length", "focal_length"]),
        focal_35mm: num(&["com.apple.quicktime.camera.focal_length.35mm_equivalent", "focal_length_35mm"]),
        encoder: find(&["encoder", "com.apple.quicktime.encoder"]),
        tags,
    })
}

/// Where a lens choice came from.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LensSource {
    /// Phone model read from the file.
    Metadata,
    /// Best-scoring candidate.
    Auto,
    /// Picked by the user.
    Manual,
    /// Nothing to go on: generic fallback (iPhone 13 main).
    Fallback,
}

/// Score of one candidate profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateScore {
    /// Profile.
    pub candidate: LensCandidate,
    /// Far-touchline straightness after undistortion: RMS deviation (deg).
    pub line_rms_deg: Option<f64>,
    /// Calibration run with this profile: matched pairs.
    pub matches: Option<usize>,
    /// reco calibration confidence 0-1.
    pub calib_confidence: Option<f64>,
    /// Mean reprojection error (px).
    pub reproj_px: Option<f64>,
    /// Combined score 0-1 (higher is better).
    pub score: f64,
}

/// Result for one camera.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LensDetection {
    /// What the file said.
    pub camera: CameraId,
    /// Chosen profile.
    pub choice: LensChoice,
    /// How it was chosen.
    pub source: LensSource,
    /// 0-1.
    pub confidence: f64,
    /// Candidates that were scored (best first).
    pub scored: Vec<CandidateScore>,
}

impl LensDetection {
    /// "iPhone 14 Pro, 1x (from file metadata)" style text.
    pub fn summary(&self) -> String {
        let name = self.choice.candidate.as_ref().map(short_label).unwrap_or_else(|| "custom profile".into());
        match self.source {
            LensSource::Metadata => format!("{name} (from file metadata)"),
            LensSource::Auto => format!("best match {name} (auto-detected, {:.0} % confidence)", self.confidence * 100.0),
            LensSource::Manual => format!("{name} (chosen by hand)"),
            LensSource::Fallback => format!("{name} (automatic - no phone model in the file)"),
        }
    }
}

/// "iPhone 14 Pro, 1x" / "iPhone 13, 0.5x" from a database entry.
pub fn short_label(c: &LensCandidate) -> String {
    let cam = c.camera.replace("Apple ", "").replace("IPhone", "iPhone");
    let l = c.lens.to_lowercase();
    let lens = if l.contains("ultra") || l.contains("0.5") || l.contains("13mm") {
        "0.5x"
    } else if l.contains("tele") || l.contains("3x") || l.contains("2x") {
        "tele"
    } else {
        "1x"
    };
    format!("{cam}, {lens}")
}

fn load_choice(c: &LensCandidate, w: u32, h: u32) -> Option<LensChoice> {
    lens::load(c).ok().map(|p| LensChoice {
        params: lens::scale_to(&p, w, h),
        candidate: Some(c.clone()),
    })
}

/// Ultra-wide profiles of a model, best first.
fn ultra_wide_for(model: &str, w: u32, h: u32) -> Vec<LensCandidate> {
    let key = model.trim().to_lowercase();
    let aspect = w as f64 / h.max(1) as f64;
    let mut v: Vec<LensCandidate> = lens::search(model, w, h)
        .into_iter()
        .filter(|c| {
            let cam = c.camera.to_lowercase();
            let l = c.lens.to_lowercase();
            (cam.ends_with(&format!(" {key}")) || cam == key) && (l.contains("ultra") || l.contains("0.5") || l.contains("13mm"))
        })
        .collect();
    v.sort_by_key(|c| {
        let same = ((c.width as f64 / c.height.max(1) as f64) / aspect - 1.0).abs() < 0.02;
        (!same, std::cmp::Reverse(c.width as u64 * c.height as u64))
    });
    v
}

/// Candidate profiles to try when the file has no usable metadata:
/// recent iPhone main lenses, two iPhone ultra-wides and common Android
/// main lenses. Near-identical profiles are dropped.
pub fn generic_candidates(w: u32, h: u32) -> Vec<LensCandidate> {
    let mut out: Vec<LensCandidate> = Vec::new();
    let mut seen: Vec<(i64, i64)> = Vec::new();
    let mut push = |c: LensCandidate, out: &mut Vec<LensCandidate>| {
        if let Some(ch) = load_choice(&c, w, h) {
            // Same horizontal FOV (1 %) and similar k1 = practically the same lens.
            let key = ((ch.params.fx / w as f64 * 100.0).round() as i64, (ch.params.d[0] * 50.0).round() as i64);
            if !seen.contains(&key) {
                seen.push(key);
                out.push(c);
            }
        }
    };
    for m in [
        "iPhone 13", "iPhone 14 Pro", "iPhone 15 Pro", "iPhone 12", "iPhone 11", "iPhone 14", "iPhone 15", "iPhone 16 Pro", "iPhone 13 Pro",
    ] {
        if let Some(c) = lens::ranked_for_model(m, w, h).into_iter().next()
            && c.camera.to_lowercase().ends_with(&m.to_lowercase())
        {
            push(c, &mut out);
        }
    }
    for m in ["iPhone 13 Pro", "iPhone 11", "iPhone 14 Pro"] {
        if let Some(c) = ultra_wide_for(m, w, h).into_iter().next() {
            push(c, &mut out);
        }
    }
    for q in ["Galaxy S23", "Galaxy S22", "Pixel 7", "Pixel 8"] {
        if let Some(c) = lens::search(q, w, h).into_iter().find(|c| {
            let l = c.lens.to_lowercase();
            !l.contains("ultra") && !l.contains("tele") && !l.contains("front")
        }) {
            push(c, &mut out);
        }
    }
    out
}

/// Undistort one pixel with the KB4 fisheye model into normalised
/// pinhole coordinates.
fn undistort(p: &CameraParams, u: f64, v: f64) -> (f64, f64) {
    let (x, y) = ((u - p.cx) / p.fx, (v - p.cy) / p.fy);
    let td = (x * x + y * y).sqrt();
    if td < 1e-9 {
        return (x, y);
    }
    let [k1, k2, k3, k4] = p.d;
    let mut th = td;
    for _ in 0..12 {
        let t2 = th * th;
        let f = th * (1.0 + t2 * (k1 + t2 * (k2 + t2 * (k3 + t2 * k4)))) - td;
        let df = 1.0 + t2 * (3.0 * k1 + t2 * (5.0 * k2 + t2 * (7.0 * k3 + t2 * 9.0 * k4)));
        th -= f / df.max(1e-6);
    }
    let r = th.clamp(0.0, 1.5).tan();
    (x * r / td, y * r / td)
}

/// Far edge of the pitch (top of the green area) per column: (x, y) pixels.
pub fn far_edge(img: &image::RgbImage) -> Vec<(f64, f64)> {
    let (w, h) = img.dimensions();
    let green = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        crate::pitch::is_pitch_colour(p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0)
    };
    let mut pts = Vec::new();
    let run = (h / 40).max(4);
    for x in (w / 10..w * 9 / 10).step_by(4) {
        // First row from the top that starts a solid run of green.
        let mut y = h / 8;
        while y + run < h * 9 / 10 {
            if (0..run).all(|k| green(x, y + k)) {
                pts.push((x as f64, y as f64));
                break;
            }
            y += 1;
        }
    }
    // Drop outliers (players, goal posts) with a running median.
    if pts.len() < 20 {
        return Vec::new();
    }
    let ys: Vec<f64> = pts.iter().map(|p| p.1).collect();
    let k = 7;
    pts.iter()
        .enumerate()
        .filter(|(i, p)| {
            let lo = i.saturating_sub(k);
            let hi = (i + k + 1).min(ys.len());
            let mut win: Vec<f64> = ys[lo..hi].to_vec();
            win.sort_by(|a, b| a.total_cmp(b));
            (p.1 - win[win.len() / 2]).abs() < h as f64 / 60.0
        })
        .map(|(_, p)| *p)
        .collect()
}

/// RMS deviation (degrees) of undistorted far-edge points from their best
/// straight line. Uses the longest smooth stretch only: the far touchline is
/// straight in the world, so a correct lens profile makes it straight.
pub fn line_rms_deg(edge: &[(f64, f64)], p: &CameraParams) -> Option<f64> {
    if edge.len() < 20 {
        return None;
    }
    let q: Vec<(f64, f64)> = edge.iter().map(|&(u, v)| undistort(p, u, v)).collect();
    // Robust line fit: least squares, drop the worst 20 %, fit again.
    let fit = |pts: &[(f64, f64)]| {
        let n = pts.len() as f64;
        let (mx, my) = (pts.iter().map(|p| p.0).sum::<f64>() / n, pts.iter().map(|p| p.1).sum::<f64>() / n);
        let (mut sxx, mut sxy) = (0.0, 0.0);
        for p in pts {
            sxx += (p.0 - mx) * (p.0 - mx);
            sxy += (p.0 - mx) * (p.1 - my);
        }
        let b = sxy / sxx.max(1e-12);
        (my - b * mx, b)
    };
    let (a, b) = fit(&q);
    let mut res: Vec<(f64, (f64, f64))> = q.iter().map(|p| ((p.1 - a - b * p.0).abs(), *p)).collect();
    res.sort_by(|x, y| x.0.total_cmp(&y.0));
    let keep: Vec<(f64, f64)> = res[..res.len() * 4 / 5].iter().map(|r| r.1).collect();
    let (a, b) = fit(&keep);
    let rms = (keep.iter().map(|p| (p.1 - a - b * p.0).powi(2)).sum::<f64>() / keep.len() as f64).sqrt();
    // Normalised units ~ radians near the centre.
    Some(rms.atan().to_degrees() / (1.0 + b * b).sqrt())
}

/// Frames to judge one camera (prepared video, timeline-independent).
pub fn sample_frames(video: &Path, duration: f64, n: usize, width: u32) -> Vec<image::RgbImage> {
    (0..n)
        .filter_map(|i| media::grab_frame(video, duration * (i as f64 + 1.0) / (n as f64 + 1.0), width).ok())
        .collect()
}

/// Straightness score of a profile over several frames (mean RMS, degrees).
pub fn straightness(frames: &[image::RgbImage], c: &LensCandidate) -> Option<f64> {
    let (w, h) = frames.first()?.dimensions();
    let ch = load_choice(c, w, h)?;
    let v: Vec<f64> = frames.iter().filter_map(|f| line_rms_deg(&far_edge(f), &ch.params)).collect();
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

/// Combined 0-1 score from the pieces that are known.
/// reco's confidence is often 1.0 for every plausible profile, so the
/// reprojection error and the number of matches carry most of the weight. An
/// error above 50 px means the optimiser failed with that profile.
pub fn combine(s: &CandidateScore) -> f64 {
    let line = s.line_rms_deg.map(|r| (-r / 0.5).exp()).unwrap_or(0.5);
    match (s.calib_confidence, s.reproj_px) {
        (Some(_), Some(e)) if e > 50.0 => 0.05 * line,
        (Some(c), Some(e)) => {
            let m = s.matches.map(|m| (m as f64 / 800.0).min(1.0)).unwrap_or(0.5);
            0.25 * c + 0.45 / (1.0 + e / 0.5) + 0.15 * m + 0.15 * line
        }
        (Some(c), None) => 0.3 * c * line,
        _ => 0.3 * line,
    }
}

/// Inputs for detection on one match.
pub struct DetectInput<'a> {
    /// Original recordings (for metadata), per side.
    pub left_originals: &'a [PathBuf],
    /// See `left_originals`.
    pub right_originals: &'a [PathBuf],
    /// Prepared videos (what is calibrated).
    pub left: &'a Path,
    /// See `left`.
    pub right: &'a Path,
    /// Prepared video size.
    pub width: u32,
    /// Prepared video size.
    pub height: u32,
    /// Seconds of video to sample frames from.
    pub left_duration: f64,
    /// See `left_duration`.
    pub right_duration: f64,
}

/// Calibrate with a pair of profiles on `frames` sampled frame pairs and
/// return (confidence, matches, error).
pub type CalibrateFn<'a> = dyn FnMut(&CameraParams, &CameraParams, usize) -> Option<(f64, usize, Option<f64>)> + 'a;

/// Frame pairs for the first calibration pass, and for the re-test of close
/// candidates (one 6-frame sample is noisy: on the full first half the top
/// three swapped places between 05:00 and 30:00).
pub const FRAMES_FIRST: usize = 6;
/// See [`FRAMES_FIRST`].
pub const FRAMES_RETEST: usize = 12;

/// Confidence of the best calibrated candidate: softmax over the calibrated
/// scores (temperature 0.05). `v` sorted best first.
pub fn best_confidence(v: &[CandidateScore]) -> f64 {
    let Some(best) = v.first() else { return 0.0 };
    let z: f64 = v.iter().filter(|s| s.calib_confidence.is_some()).map(|s| ((s.score - best.score) / 0.05).exp()).sum();
    (1.0 / z.max(1.0)).clamp(0.0, 0.99)
}

/// Automatic lenses (the default path): the phone model from each file's
/// metadata, otherwise the iPhone 13 main lens. Never guesses from
/// calibration scores.
pub fn automatic(left_originals: &[PathBuf], right_originals: &[PathBuf], w: u32, h: u32) -> Result<[LensDetection; 2]> {
    let fallback = lens::default_preset(w, h).context("no default lens profile")?;
    let one = |files: &[PathBuf]| -> LensDetection {
        let id = files.first().map(|p| identify(p).unwrap_or_default()).unwrap_or_default();
        match metadata_choice(&id, w, h) {
            Some(ch) => LensDetection { camera: id, choice: ch, source: LensSource::Metadata, confidence: 0.95, scored: Vec::new() },
            None => LensDetection { camera: id, choice: fallback.clone(), source: LensSource::Fallback, confidence: 0.0, scored: Vec::new() },
        }
    };
    Ok([one(left_originals), one(right_originals)])
}

/// Lens for a phone model read from the file (main lens, or the ultra-wide
/// when the focal length / lens name says so).
pub fn metadata_choice(id: &CameraId, w: u32, h: u32) -> Option<LensChoice> {
    let model = id.model.as_ref()?;
    let ultra = id.focal_35mm.is_some_and(|f| f < 18.0) || id.lens_model.as_deref().is_some_and(|l| l.to_lowercase().contains("ultra"));
    let cands = if ultra { ultra_wide_for(model, w, h) } else { lens::ranked_for_model(model, w, h) };
    cands
        .into_iter()
        .filter(|c| c.camera.to_lowercase().ends_with(&model.to_lowercase()))
        .find_map(|c| load_choice(&c, w, h))
}

/// Detect both cameras by scoring candidates (diagnostics / `pano` only; the
/// app uses [`automatic`]). `calibrate` runs a real calibration for a pair of
/// profiles (None when it fails); it is only called when a side has no
/// usable metadata. `progress` gets short status texts.
pub fn detect(inp: &DetectInput, calibrate: &mut CalibrateFn, mut progress: impl FnMut(&str)) -> Result<[LensDetection; 2]> {
    let (w, h) = (inp.width, inp.height);
    let ids = [
        inp.left_originals.first().map(|p| identify(p).unwrap_or_default()).unwrap_or_default(),
        inp.right_originals.first().map(|p| identify(p).unwrap_or_default()).unwrap_or_default(),
    ];
    // 1. Metadata.
    let mut from_meta: [Option<LensChoice>; 2] = [None, None];
    for (i, id) in ids.iter().enumerate() {
        from_meta[i] = metadata_choice(id, w, h);
    }
    // 2. Score the rest.
    let fallback = lens::default_preset(w, h).context("no default lens profile")?;
    let mut scored: [Vec<CandidateScore>; 2] = [Vec::new(), Vec::new()];
    let videos = [(inp.left, inp.left_duration), (inp.right, inp.right_duration)];
    let generic = generic_candidates(w, h);
    for i in 0..2 {
        if from_meta[i].is_some() {
            continue;
        }
        progress(&format!("Checking lenses ({} camera)", if i == 0 { "left" } else { "right" }));
        let frames = sample_frames(videos[i].0, videos[i].1, 3, 960);
        let mut v: Vec<CandidateScore> = generic
            .iter()
            .map(|c| {
                let mut s = CandidateScore {
                    candidate: c.clone(),
                    line_rms_deg: straightness(&frames, c),
                    matches: None,
                    calib_confidence: None,
                    reproj_px: None,
                    score: 0.0,
                };
                s.score = combine(&s);
                s
            })
            .collect();
        v.sort_by(|a, b| b.score.total_cmp(&a.score));
        scored[i] = v;
    }
    // Calibration pass: best 3 by straightness per undetermined side (+ the
    // old default so it can be compared), the other side fixed.
    let pick = |i: usize, scored: &[Vec<CandidateScore>; 2]| -> LensChoice {
        from_meta[i]
            .clone()
            .or_else(|| scored[i].first().and_then(|s| load_choice(&s.candidate, w, h)))
            .unwrap_or_else(|| fallback.clone())
    };
    for i in 0..2 {
        if from_meta[i].is_some() || scored[i].is_empty() {
            continue;
        }
        let other = pick(1 - i, &scored);
        let fb = fallback.candidate.clone();
        let n = scored[i].len();
        for k in 0..n {
            let s = &scored[i][k];
            let top = k < 3 || Some(&s.candidate) == fb.as_ref();
            if !top {
                continue;
            }
            progress(&format!(
                "Testing lens {} on the {} camera",
                short_label(&s.candidate),
                if i == 0 { "left" } else { "right" }
            ));
            let Some(me) = load_choice(&s.candidate, w, h) else { continue };
            let res = if i == 0 { calibrate(&me.params, &other.params, FRAMES_FIRST) } else { calibrate(&other.params, &me.params, FRAMES_FIRST) };
            let s = &mut scored[i][k];
            if let Some((conf, matches, err)) = res {
                s.calib_confidence = Some(conf);
                s.matches = Some(matches);
                s.reproj_px = err;
            } else {
                s.calib_confidence = Some(0.0);
            }
            s.score = combine(s);
        }
        // Candidates that were not calibrated rank below calibrated ones.
        let order = |v: &mut Vec<CandidateScore>| {
            v.sort_by(|a, b| {
                (b.calib_confidence.is_some(), b.score).partial_cmp(&(a.calib_confidence.is_some(), a.score)).unwrap_or(std::cmp::Ordering::Equal)
            })
        };
        order(&mut scored[i]);
        // Close call: re-test the best three on a larger sample and rank by that.
        if best_confidence(&scored[i]) < 0.6 {
            for k in 0..scored[i].len().min(3) {
                if scored[i][k].calib_confidence.is_none() {
                    continue;
                }
                let c = scored[i][k].candidate.clone();
                progress(&format!("Re-testing lens {} on the {} camera", short_label(&c), if i == 0 { "left" } else { "right" }));
                let Some(me) = load_choice(&c, w, h) else { continue };
                let res = if i == 0 { calibrate(&me.params, &other.params, FRAMES_RETEST) } else { calibrate(&other.params, &me.params, FRAMES_RETEST) };
                if let Some((conf, matches, err)) = res {
                    let s = &mut scored[i][k];
                    s.calib_confidence = Some(conf);
                    s.matches = Some(matches);
                    s.reproj_px = err;
                    s.score = combine(s);
                }
            }
            order(&mut scored[i]);
        }
    }
    let make = |i: usize| -> LensDetection {
        if let Some(ch) = &from_meta[i] {
            return LensDetection { camera: ids[i].clone(), choice: ch.clone(), source: LensSource::Metadata, confidence: 0.95, scored: Vec::new() };
        }
        let v = &scored[i];
        match v.first().and_then(|s| load_choice(&s.candidate, w, h).map(|c| (s, c))) {
            Some((best, ch)) if best.score > 0.05 => {
                LensDetection { camera: ids[i].clone(), choice: ch, source: LensSource::Auto, confidence: best_confidence(v), scored: v.clone() }
            }
            _ => LensDetection { camera: ids[i].clone(), choice: fallback.clone(), source: LensSource::Fallback, confidence: 0.0, scored: v.clone() },
        }
    };
    Ok([make(0), make(1)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undistort_is_identity_without_distortion() {
        let p = CameraParams { width: 1920, height: 1080, fx: 1000.0, fy: 1000.0, cx: 960.0, cy: 540.0, d: [0.0; 4] };
        // KB4 with zero coefficients is the equidistant fisheye: pixel radius = theta.
        let (x, y) = undistort(&p, 1460.0, 540.0);
        assert!((x - 0.5f64.tan()).abs() < 1e-6 && y.abs() < 1e-9, "{x} {y}");
    }

    #[test]
    fn straight_line_scores_near_zero() {
        let p = CameraParams { width: 1920, height: 1080, fx: 1000.0, fy: 1000.0, cx: 960.0, cy: 540.0, d: [0.0; 4] };
        // A straight world line (pinhole y = -0.25 + 0.02 x), projected through the fisheye.
        let distort = |x: f64, y: f64| {
            let r = (x * x + y * y).sqrt();
            let s = r.atan() / r;
            (p.cx + p.fx * x * s, p.cy + p.fy * y * s)
        };
        let edge: Vec<(f64, f64)> = (0..100).map(|i| -0.7 + i as f64 * 0.014).map(|x| distort(x, -0.25 + 0.02 * x)).collect();
        assert!(line_rms_deg(&edge, &p).unwrap() < 0.01, "{:?}", line_rms_deg(&edge, &p));
        // The same pixels judged with a wrong lens model are bowed.
        let wrong = CameraParams { d: [-0.3, 0.0, 0.0, 0.0], ..p.clone() };
        assert!(line_rms_deg(&edge, &wrong).unwrap() > 0.05, "{:?}", line_rms_deg(&edge, &wrong));
    }

    #[test]
    fn labels() {
        let c = LensCandidate { camera: "Apple iPhone 14 Pro".into(), lens: "Wide 1x".into(), width: 3840, height: 2160 };
        assert_eq!(short_label(&c), "iPhone 14 Pro, 1x");
    }
}
