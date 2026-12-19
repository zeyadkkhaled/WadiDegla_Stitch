//! Lens profiles: search reco's embedded Gyroflow database, scale a profile to
//! the actual video size, and save/load profiles as Gyroflow JSON.
//!
//! Phones carry no lens metadata, so reco cannot auto-detect a profile; the
//! user (or our preset) picks one. Profiles are calibrated at a specific
//! resolution, so the intrinsics are scaled: fx/cx by the width ratio, fy/cy by
//! the height ratio. Distortion coefficients (KB4 / fisheye model, in
//! normalised coordinates) are resolution independent.

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use reco_calibrate::lens_database::LensDatabase;
use reco_calibrate::types::LensProfileSummary;
use reco_core::calibration::CameraParams;
use serde::{Deserialize, Serialize};

/// A profile from the database, as shown in the lens picker.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LensCandidate {
    /// "Brand Model".
    pub camera: String,
    /// Lens / mode name.
    pub lens: String,
    /// Calibration width.
    pub width: u32,
    /// Calibration height.
    pub height: u32,
}

impl From<LensProfileSummary> for LensCandidate {
    fn from(s: LensProfileSummary) -> Self {
        Self {
            camera: s.camera,
            lens: s.lens,
            width: s.width,
            height: s.height,
        }
    }
}

impl LensCandidate {
    fn summary(&self) -> LensProfileSummary {
        LensProfileSummary {
            camera: self.camera.clone(),
            lens: self.lens.clone(),
            width: self.width,
            height: self.height,
        }
    }

    /// Display label.
    pub fn label(&self) -> String {
        format!("{} - {} ({}x{})", self.camera, self.lens, self.width, self.height)
    }
}

/// A profile ready to use: where it came from plus scaled intrinsics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LensChoice {
    /// Source profile (None for a custom/loaded file).
    pub candidate: Option<LensCandidate>,
    /// Intrinsics scaled to the video size.
    pub params: CameraParams,
}

/// Search the embedded database. Results that match the video's size come
/// first, then same aspect ratio. Pass 0x0 to ignore resolution.
pub fn search(query: &str, video_w: u32, video_h: u32) -> Vec<LensCandidate> {
    let db = LensDatabase::embedded();
    db.search(query, video_w, video_h)
        .into_iter()
        .map(Into::into)
        .collect()
}

/// One phone + lens in the picker (the profile closest to the video size).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogEntry {
    /// "Apple", "Samsung", ...
    pub brand: String,
    /// "iPhone 14 Pro", ...
    pub model: String,
    /// "main" (1x) | "ultra" (0.5x ultra-wide) | "tele" | "other".
    pub kind: String,
    /// Profile to load.
    pub candidate: LensCandidate,
}

/// Lens kind from the profile's lens text.
pub fn lens_kind(lens: &str) -> &'static str {
    let l = lens.to_lowercase();
    // "14mm", "23mm (4k)": 35 mm-equivalent focal length.
    if let Some(i) = l.find("mm") {
        let num: String = l[..i].chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
        if let Ok(f) = num.parse::<f32>() {
            return if f <= 17.0 { "ultra" } else if f <= 35.0 { "main" } else { "tele" };
        }
    }
    if l.contains("ultra") || l.contains("0.5") || l.contains("0,5") || l.contains(" uw") || l.starts_with("uw") {
        "ultra"
    } else if l.contains("tele") || l.contains("2x") || l.contains("3x") || l.contains("5x") || l.contains("zoom") {
        "tele"
    } else if l.is_empty() || l.contains("main") || l.contains("wide") || l.contains("1x") || l.contains("default") || l.contains("standard") {
        "main"
    } else {
        "other"
    }
}

/// The whole database as brand -> model -> lens, one profile per phone + lens
/// (exact video size first, then same aspect ratio, then the largest).
pub fn catalog(video_w: u32, video_h: u32) -> Vec<CatalogEntry> {
    let rank = |c: &LensCandidate| -> (u8, i64) {
        let exact = c.width == video_w && c.height == video_h;
        let aspect = video_h > 0 && c.height > 0 && ((c.width as f64 / c.height as f64) - (video_w as f64 / video_h as f64)).abs() < 0.05;
        (if exact { 0 } else if aspect { 1 } else { 2 }, -((c.width as i64) * (c.height as i64)))
    };
    let mut best: std::collections::BTreeMap<(String, String), LensCandidate> = Default::default();
    for s in LensDatabase::embedded().iter_profiles() {
        let c: LensCandidate = s.into();
        let key = (c.camera.clone(), c.lens.clone());
        match best.get(&key) {
            Some(old) if rank(old) <= rank(&c) => {}
            _ => {
                best.insert(key, c);
            }
        }
    }
    best.into_values()
        .map(|c| {
            let (brand, model) = c.camera.split_once(' ').unwrap_or((c.camera.as_str(), ""));
            CatalogEntry {
                brand: brand.to_string(),
                model: model.to_string(),
                kind: lens_kind(&c.lens).to_string(),
                candidate: c.clone(),
            }
        })
        .collect()
}

/// Number of profiles in the embedded database.
pub fn database_size() -> usize {
    LensDatabase::embedded().len()
}

/// Load the raw (unscaled) parameters of a candidate.
pub fn load(c: &LensCandidate) -> Result<CameraParams> {
    LensDatabase::embedded()
        .load_by_summary(&c.summary())
        .ok_or_else(|| anyhow!("lens profile not found: {}", c.label()))
}

/// Scale intrinsics to a new frame size.
///
/// When the aspect ratios match this is a plain scale. When the profile was
/// calibrated at a different aspect (e.g. 4:3 sensor mode, 16:9 video), the
/// video is assumed to be a centred crop of the sensor at the same horizontal
/// field of view: scale uniformly by the width ratio and re-centre vertically.
pub fn scale_to(p: &CameraParams, w: u32, h: u32) -> CameraParams {
    let sx = w as f64 / p.width as f64;
    let sy = h as f64 / p.height as f64;
    let same_aspect = (sx / sy - 1.0).abs() < 0.02;
    let mut out = p.clone();
    out.width = w;
    out.height = h;
    if same_aspect {
        out.fx = p.fx * sx;
        out.cx = p.cx * sx;
        out.fy = p.fy * sy;
        out.cy = p.cy * sy;
    } else {
        out.fx = p.fx * sx;
        out.fy = p.fy * sx;
        out.cx = p.cx * sx;
        out.cy = p.cy * sx - (p.height as f64 * sx - h as f64) / 2.0;
    }
    out
}

/// Last-resort default when a camera has no metadata and detection failed:
/// iPhone 13, 1x main ("Wide") lens.
///
/// Tries plain iPhone 13 first, then 13 Pro / Pro Max (whose wide lens is a
/// close match and is what worked in testing), preferring same-aspect
/// profiles and the highest resolution (best calibration).
pub fn default_preset(video_w: u32, video_h: u32) -> Option<LensChoice> {
    preset_for_model("iPhone 13", video_w, video_h)
}

/// Best profile for a phone model string (e.g. from the
/// `com.apple.quicktime.model` tag), main/wide lens.
pub fn preset_for_model(model: &str, video_w: u32, video_h: u32) -> Option<LensChoice> {
    ranked_for_model(model, video_w, video_h).into_iter().find_map(|c| {
        load(&c).ok().map(|p| LensChoice {
            params: scale_to(&p, video_w, video_h),
            candidate: Some(c),
        })
    })
}

/// All main-lens candidates for a model, best first. Falls back to the
/// iPhone 13 Pro "Wide" profile family (verified on the client's footage)
/// when the model has no usable entries.
pub fn ranked_for_model(model: &str, video_w: u32, video_h: u32) -> Vec<LensCandidate> {
    let m = model.trim().to_lowercase();
    let target_aspect = video_w as f64 / video_h.max(1) as f64;
    let mut out = Vec::new();
    for key in [m.clone(), "iphone 13 pro".to_string()] {
        let mut cands: Vec<LensCandidate> = LensDatabase::embedded()
            .iter_profiles()
            .map(LensCandidate::from)
            .filter(|c| {
                let cam = c.camera.to_lowercase();
                (cam.ends_with(&format!(" {key}")) || cam == key) && is_main_lens(&c.lens)
            })
            .collect();
        cands.sort_by(|a, b| {
            let score = |c: &LensCandidate| {
                let aspect = c.width as f64 / c.height.max(1) as f64;
                let same = ((aspect / target_aspect) - 1.0).abs() < 0.02;
                (
                    lens_name_score(&c.lens),
                    same as i32,
                    (c.width >= c.height) as i32,
                    (c.width as u64) * (c.height as u64),
                )
            };
            score(b).cmp(&score(a)).then_with(|| a.lens.cmp(&b.lens))
        });
        for c in cands {
            if !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

/// How clearly a lens name says "main 1x lens, default settings".
fn lens_name_score(lens: &str) -> i32 {
    let l = lens.to_lowercase();
    let mut s = 0;
    if ["1x", "main", "wide", "26mm", "26 mm", "24mm", "24 mm", "standard"]
        .iter()
        .any(|k| l.contains(k))
    {
        s += 3;
    }
    if l.trim().is_empty() || l.trim() == "()" {
        s += 1;
    }
    // Third-party app / unusual settings: slightly less trustworthy.
    if ["filmic", "blackmagic", "prores", "log", "magnet", "portrait", "cinematic", "fps", "24)"]
        .iter()
        .any(|k| l.contains(k))
    {
        s -= 2;
    }
    s
}

fn is_main_lens(lens: &str) -> bool {
    let l = lens.to_lowercase();
    let bad = [
        "ultra", "tele", "front", "selfie", "0.5", "0,5", "macro", "2x", "3x", "5x", "x3", "13mm",
        "77mm", "3 times",
    ];
    !bad.iter().any(|b| l.contains(b))
}

/// Gyroflow-format profile JSON (the subset reco reads).
#[derive(Serialize, Deserialize)]
struct GyroflowProfile {
    name: String,
    camera_brand: String,
    camera_model: String,
    lens_model: String,
    calib_dimension: Dim,
    fisheye_params: Fisheye,
}

#[derive(Serialize, Deserialize)]
struct Dim {
    w: u32,
    h: u32,
}

#[derive(Serialize, Deserialize)]
struct Fisheye {
    camera_matrix: [[f64; 3]; 3],
    distortion_coeffs: [f64; 4],
}

/// Save scaled parameters as a Gyroflow JSON profile (loadable by
/// `reco calibrate --left-profile`).
pub fn save_profile(choice: &LensChoice, path: &Path) -> Result<()> {
    let p = &choice.params;
    let (brand, model, lens) = match &choice.candidate {
        Some(c) => {
            let (b, m) = c.camera.split_once(' ').unwrap_or((&c.camera, ""));
            (b.to_string(), m.to_string(), c.lens.clone())
        }
        None => ("Custom".into(), "".into(), "".into()),
    };
    let prof = GyroflowProfile {
        name: format!("{brand} {model} {lens} scaled to {}x{}", p.width, p.height),
        camera_brand: brand,
        camera_model: model,
        lens_model: lens,
        calib_dimension: Dim {
            w: p.width,
            h: p.height,
        },
        fisheye_params: Fisheye {
            camera_matrix: [[p.fx, 0.0, p.cx], [0.0, p.fy, p.cy], [0.0, 0.0, 1.0]],
            distortion_coeffs: p.d,
        },
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(&prof)?)
        .with_context(|| format!("write {}", path.display()))
}

/// Load a profile JSON (Gyroflow or reco formats) and scale to the video.
pub fn load_profile_file(path: &Path, video_w: u32, video_h: u32) -> Result<LensChoice> {
    let p = reco_calibrate::lens_database::load_from_file(path)
        .map_err(|e| anyhow!("could not read lens profile {}: {e}", path.display()))?;
    Ok(LensChoice {
        candidate: None,
        params: scale_to(&p, video_w, video_h),
    })
}

#[cfg(test)]
mod catalog_tests {
    #[test]
    fn catalog_covers_brands() {
        let c = super::catalog(3840, 2160);
        let mut brands: Vec<_> = c.iter().map(|e| e.brand.clone()).collect();
        brands.sort();
        brands.dedup();
        let kinds = |k: &str| c.iter().filter(|e| e.kind == k).count();
        println!("catalog: {} phone+lens entries, {} brands ({:?}...), main {}, ultra {}, tele {}, other {}",
            c.len(), brands.len(), &brands[..brands.len().min(8)], kinds("main"), kinds("ultra"), kinds("tele"), kinds("other"));
        assert_eq!(super::lens_kind("14mm (Open Gate)"), "ultra");
        assert_eq!(super::lens_kind("23mm"), "main");
        assert_eq!(super::lens_kind("230mm (4k)"), "tele");
        assert!(brands.len() > 1, "more than one brand");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(w: u32, h: u32) -> CameraParams {
        CameraParams {
            width: w,
            height: h,
            fx: 3000.0,
            fy: 3000.0,
            cx: w as f64 / 2.0,
            cy: h as f64 / 2.0,
            d: [0.1, 0.0, 0.0, 0.0],
        }
    }

    #[test]
    fn scaling_same_aspect() {
        let p = params(3840, 2160);
        let s = scale_to(&p, 1920, 1080);
        assert_eq!((s.width, s.height), (1920, 1080));
        assert!((s.fx - 1500.0).abs() < 1e-9 && (s.fy - 1500.0).abs() < 1e-9);
        assert!((s.cx - 960.0).abs() < 1e-9 && (s.cy - 540.0).abs() < 1e-9);
        assert_eq!(s.d, p.d);
    }

    #[test]
    fn scaling_crop_aspect_keeps_centre() {
        let p = params(4032, 3024); // 4:3
        let s = scale_to(&p, 1920, 1080); // 16:9
        assert!((s.cx - 960.0).abs() < 1e-6);
        assert!((s.cy - 540.0).abs() < 1e-6);
        assert!((s.fx - s.fy).abs() < 1e-9);
    }

    #[test]
    fn embedded_db_has_iphones_and_default_preset() {
        assert!(database_size() > 1000);
        let c = default_preset(1920, 1080).expect("an iPhone 13-ish profile exists");
        assert_eq!((c.params.width, c.params.height), (1920, 1080));
        let cand = c.candidate.unwrap();
        assert!(cand.camera.to_lowercase().contains("iphone"), "{cand:?}");
    }

    #[test]
    fn profile_roundtrip() {
        let c = default_preset(1920, 1080).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("lens.json");
        save_profile(&c, &f).unwrap();
        let back = load_profile_file(&f, 1920, 1080).unwrap();
        assert!((back.params.fx - c.params.fx).abs() < 1e-6);
        assert_eq!(back.params.d, c.params.d);
    }
}
