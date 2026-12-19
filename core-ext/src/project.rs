//! Match and venue files (JSON), stored in the app's library folder.
//!
//! A **venue** is everything that stays the same when the phones are set up
//! at the same spot: lenses, calibration layout, field outline, and the
//! computed full-pitch view. Re-using it skips the venue step next time.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reco_core::calibration::{FieldRoi, MatchCalibration};
use serde::{Deserialize, Serialize};

use crate::export::Segment;
use crate::lens::LensChoice;
use crate::prepare::PreparedPair;
use crate::suggest::Suggestion;
use crate::sync::SyncReport;
use crate::view::FullPitchView;

/// Reusable venue setup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Venue {
    /// Unique id (file stem).
    pub id: String,
    /// Display name ("Wadi Degla main pitch").
    pub name: String,
    /// Left lens.
    pub left_lens: Option<LensChoice>,
    /// Right lens.
    pub right_lens: Option<LensChoice>,
    /// Calibration (layout; its sync offset is replaced per match).
    pub calibration: Option<MatchCalibration>,
    /// Field outline (normalised camera coordinates).
    pub field_roi: Option<FieldRoi>,
    /// Full-pitch views computed per output aspect, keyed "WxH".
    #[serde(default)]
    pub full_pitch_views: Vec<(String, FullPitchView)>,
    /// Video size this venue was calibrated at.
    pub video_size: Option<(u32, u32)>,
    /// Framing rule for the full-pitch view.
    #[serde(default = "default_framing")]
    pub framing: crate::view::Framing,
    /// Curved (cylindrical) projection.
    #[serde(default = "default_true")]
    pub cylindrical: bool,
    /// Hand-set view (Manual framing): yaw, pitch (rad), vertical FOV (deg).
    #[serde(default)]
    pub manual: Option<(f32, f32, f32)>,
    /// The user confirmed the whole pitch is visible.
    #[serde(default)]
    pub framing_confirmed: bool,
    /// Last modified (RFC 3339).
    pub updated: String,
    /// How each lens was chosen (shown in Venue setup).
    #[serde(default)]
    pub lens_info: Option<[LensInfo; 2]>,
    /// Projection for Fit pitch; None = pick the best automatically.
    #[serde(default)]
    pub projection: Option<crate::frame::Projection>,
    /// Panini strength (0 = flat look, 1 = classic Panini).
    #[serde(default = "default_panini")]
    pub panini: f32,
    /// Manual framing with independent edges (lens shift).
    #[serde(default)]
    pub manual_frame: Option<crate::frame::Frame>,
    /// Per-camera adjustments (roll, exposure, colour).
    #[serde(default)]
    pub adjust: [crate::frame::CameraAdjust; 2],
    /// Seam position: fraction into the right camera's picture (0 = default).
    #[serde(default)]
    pub seam_offset: f32,
    /// Seam blend width override (fraction of the picture width).
    #[serde(default)]
    pub blend: Option<f32>,
    /// How areas no camera saw are filled.
    #[serde(default)]
    pub fill_style: crate::frame::FillStyle,
    /// Colour for the solid fill style (sRGB 0..1).
    #[serde(default)]
    pub fill_color: Option<[f32; 3]>,
    /// Curved: straightening k (0 = full cylinder, up to 0.6).
    #[serde(default)]
    pub curve: f32,
    /// Flat (cropped): picture shape (width / height); None = the export's.
    #[serde(default)]
    pub flat_aspect: Option<f32>,
    /// Projection alert closed by the user: (projection, severity then).
    #[serde(default)]
    pub alert_dismissed: Option<(crate::frame::Projection, f32)>,
    /// A lens guessed by an older beta was set back to automatic: the venue
    /// must be calibrated again (the app starts it on the Venue step).
    #[serde(default)]
    pub lens_reset: bool,
}

fn default_panini() -> f32 {
    1.0
}

/// Short record of a lens decision for one camera.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LensInfo {
    /// "iPhone 14 Pro, 1x (from file metadata)".
    pub summary: String,
    /// metadata | auto | manual | fallback.
    pub source: crate::lensdetect::LensSource,
    /// 0-1.
    pub confidence: f64,
    /// Phone model from the file, if any.
    pub camera_model: Option<String>,
}

fn default_framing() -> crate::view::Framing {
    crate::view::Framing::FitPitch
}

fn default_true() -> bool {
    true
}

impl Venue {
    /// v0.4.0 betas could store a lens guessed from calibration scores
    /// (source "auto"). Set those sides back to automatic and drop the
    /// calibration made with them; lenses picked by hand are kept.
    /// Returns true when something changed.
    pub fn migrate_auto_lenses(&mut self) -> bool {
        let Some(info) = self.lens_info.as_mut() else { return false };
        let mut changed = false;
        for (i, li) in info.iter_mut().enumerate() {
            if li.source == crate::lensdetect::LensSource::Auto {
                *li = LensInfo { summary: "automatic".into(), source: crate::lensdetect::LensSource::Fallback, confidence: 0.0, camera_model: li.camera_model.clone() };
                if i == 0 {
                    self.left_lens = None;
                } else {
                    self.right_lens = None;
                }
                changed = true;
            }
        }
        if changed {
            self.calibration = None;
            self.full_pitch_views.clear();
            self.lens_reset = true;
        }
        changed
    }

    /// Compute (and cache) the full-pitch view for an output size according
    /// to the venue's framing settings.
    pub fn resolve_view(&mut self, w: u32, h: u32) -> anyhow::Result<FullPitchView> {
        let sig = self.view_sig();
        if let Some(v) = self.view_for(w, h)
            && v.sig == sig
        {
            return Ok(v);
        }
        let mut v = self.compute_view(w, h)?;
        v.sig = sig;
        // Never black: areas no camera saw are filled in every mode.
        v.fill = true;
        v.fill_style = self.fill_style.engine();
        v.fill_color = self.fill_color.unwrap_or(crate::frame::BRAND_BLACK);
        self.set_view(w, h, v);
        Ok(v)
    }

    /// Hash of everything the framing depends on.
    pub fn view_sig(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let s = serde_json::to_string(&(
            self.framing,
            self.cylindrical,
            self.manual,
            self.projection,
            self.panini,
            self.manual_frame,
            &self.field_roi,
            self.adjust.map(|a| a.roll_deg),
            self.fill_style,
            self.fill_color,
            self.curve,
            self.flat_aspect,
            5u8, // bump to invalidate caches when the solver changes
        ))
        .unwrap_or_default();
        s.hash(&mut h);
        h.finish()
    }

    /// Calibration with the per-camera roll fine-tune applied.
    pub fn effective_calibration(&self) -> Option<MatchCalibration> {
        self.calibration.as_ref().map(|c| crate::frame::calibration_with(c, &self.adjust))
    }

    /// The projection in effect: one setting for every framing mode.
    /// None = Auto. Older venues without one fall back to their Curved / Flat
    /// switch outside Fit pitch.
    pub fn effective_projection(&self) -> Option<crate::frame::Projection> {
        use crate::frame::Projection;
        match (self.projection, self.framing) {
            (Some(p), _) => Some(p),
            (None, crate::view::Framing::FitPitch) => None,
            (None, _) => Some(if self.cylindrical { Projection::Curved } else { Projection::Flat }),
        }
    }

    /// The picture's own shape when it is not the export's (Flat (cropped)
    /// with a chosen aspect); None = fills the export size.
    pub fn picture_aspect(&self) -> Option<f32> {
        (self.effective_projection() == Some(crate::frame::Projection::Flat)).then_some(self.flat_aspect).flatten()
    }

    /// Fit margin for the outline (tighter when the empty areas are cropped).
    pub fn fit_margin(&self) -> f32 {
        if self.fill_style == crate::frame::FillStyle::Crop { 0.004 } else { 0.025 }
    }

    /// The three looks with their numbers, for the comparison strip and the
    /// projection alert (same settings as the main preview).
    pub fn projection_options(&self, w: u32, h: u32) -> anyhow::Result<Vec<crate::frame::ProjectionOption>> {
        let cal = self.effective_calibration().ok_or_else(|| anyhow::anyhow!("the venue is not calibrated yet"))?;
        let roi = self.field_roi.as_ref().filter(|r| r.left.len() >= 3 && r.right.len() >= 3).ok_or_else(|| anyhow::anyhow!("no field outline"))?;
        let (iw, ih) = self.video_size.unwrap_or((cal.left.width, cal.left.height));
        crate::view::projection_options(&cal, iw, ih, w as f32 / h as f32, roi, self.panini, self.curve, self.fit_margin(), self.flat_aspect)
    }

    fn compute_view(&self, w: u32, h: u32) -> anyhow::Result<FullPitchView> {
        use crate::frame::Projection;
        use crate::view::Framing;
        let cal = self.effective_calibration().ok_or_else(|| anyhow::anyhow!("the venue is not calibrated yet"))?;
        let (iw, ih) = self.video_size.unwrap_or((cal.left.width, cal.left.height));
        let aspect = w as f32 / h as f32;
        let proj = self.effective_projection();
        let roi_ok = self.field_roi.as_ref().is_some_and(|r| r.left.len() >= 3 && r.right.len() >= 3);
        // Flat (cropped): the classic symmetric view, no empty areas, in every
        // mode (Manual: pan / tilt / zoom by hand). Its own picture shape.
        if proj == Some(Projection::Flat) {
            let fa = self.flat_aspect.unwrap_or(aspect);
            if self.framing == Framing::Manual
                && let Some((yaw, pitch, fov)) = self.manual
            {
                return Ok(FullPitchView {
                    yaw,
                    pitch,
                    fov,
                    max_fov: fov,
                    aspect: fa,
                    field_cut_left: None,
                    field_cut_right: None,
                    framing: Framing::Manual,
                    fill: true,
                    cylindrical: false,
                    frame: None,
                    sig: 0,
                    fill_style: 0,
                    fill_color: crate::frame::BRAND_BLACK,
                });
            }
            return crate::view::flat_cropped(&cal, iw, ih, fa);
        }
        match self.framing {
            Framing::Manual => {
                if let Some(mut fr) = self.manual_frame {
                    // Same frame at another aspect: keep width and centre height.
                    let cy = 0.5 * (fr.window[2] + fr.window[3]);
                    let hh = (fr.window[1] - fr.window[0]) / aspect / 2.0;
                    fr.window[2] = cy - hh;
                    fr.window[3] = cy + hh;
                    return Ok(crate::view::view_from_frame(fr, aspect, Framing::Manual));
                }
            }
            Framing::FitPitch if roi_ok => {
                let roi = self.field_roi.as_ref().expect("checked");
                let margin = self.fit_margin();
                let fr = match proj {
                    Some(Projection::Curved) => crate::frame::fit_frame(&cal, roi, Projection::Curved, self.curve, aspect, margin),
                    Some(p) => crate::frame::fit_frame(&cal, roi, p, self.panini, aspect, margin),
                    None => crate::view::fit_options(&cal, iw, ih, aspect, roi, self.panini, self.curve, margin).map(|o| o[0].frame),
                };
                match fr {
                    Ok(fr) => return Ok(crate::view::view_from_frame(fr, aspect, Framing::FitPitch)),
                    Err(e) => log::warn!("window fit failed ({e:#}); falling back to the symmetric solver"),
                }
            }
            _ => {}
        }
        // No empty areas (or no outline): the classic symmetric solver, curved
        // unless Flat was chosen (Panini is fitted to the whole pitch and is not
        // offered here).
        self.compute_view_legacy(w, h, &cal)
    }

    fn compute_view_legacy(&self, w: u32, h: u32, cal: &MatchCalibration) -> anyhow::Result<FullPitchView> {
        let cal = cal.clone();
        let cylindrical = self.effective_projection() != Some(crate::frame::Projection::Flat);
        let (iw, ih) = self.video_size.unwrap_or((cal.left.width, cal.left.height));
        let aspect = w as f32 / h as f32;
        let v = match (self.framing, &self.field_roi, self.manual) {
            (crate::view::Framing::Manual, _, Some((yaw, pitch, fov))) => {
                let mut v = FullPitchView {
                    yaw,
                    pitch,
                    fov,
                    max_fov: fov,
                    aspect,
                    field_cut_left: None,
                    field_cut_right: None,
                    framing: crate::view::Framing::Manual,
                    fill: true,
                    cylindrical,
                    frame: None,
                    sig: 0,
                    fill_style: 0,
                    fill_color: crate::frame::BRAND_BLACK,
                };
                // Never black: areas no camera saw are always filled.
                v.fill = true;
                v
            }
            (crate::view::Framing::FitPitch, Some(roi), _) if roi.left.len() >= 3 && roi.right.len() >= 3 => {
                crate::view::solve_fit_pitch(&cal, iw, ih, aspect, roi, 0.025, cylindrical)?
            }
            _ => crate::view::solve_full_pitch(
                &cal,
                iw,
                ih,
                &crate::view::SolveOptions {
                    aspect,
                    cylindrical,
                    ..Default::default()
                },
            )?,
        };
        Ok(v)
    }

    /// Full-pitch view for an output size, if computed.
    pub fn view_for(&self, w: u32, h: u32) -> Option<FullPitchView> {
        let key = format!("{w}x{h}");
        self.full_pitch_views
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
    }

    /// Store a full-pitch view for an output size.
    pub fn set_view(&mut self, w: u32, h: u32, v: FullPitchView) {
        let key = format!("{w}x{h}");
        self.full_pitch_views.retain(|(k, _)| *k != key);
        self.full_pitch_views.push((key, v));
    }
}

/// One match project.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MatchProject {
    /// Unique id (folder name).
    pub id: String,
    /// Title ("Wadi Degla vs Pyramids").
    pub name: String,
    /// Match date (YYYY-MM-DD).
    pub date: String,
    /// Home team.
    pub home: String,
    /// Away team.
    pub away: String,
    /// Original left files.
    pub left_files: Vec<PathBuf>,
    /// Original right files.
    pub right_files: Vec<PathBuf>,
    /// Prepared inputs.
    pub prepared: Option<PreparedPair>,
    /// Sync analysis.
    pub sync: Option<SyncReport>,
    /// Manual sync override (frames), if the user nudged it.
    pub sync_override: Option<i64>,
    /// Per-camera colour matching measured for this match.
    #[serde(default)]
    pub color_match: Option<[[f32; 6]; 2]>,
    /// Venue id used.
    pub venue_id: Option<String>,
    /// Start/end suggestion.
    pub suggestion: Option<Suggestion>,
    /// Chosen segments (timeline seconds).
    #[serde(default)]
    pub segments: Vec<Segment>,
    /// How many of `segments` make up the match itself (1, or 2 with a
    /// half-time cut); the rest are extra clips. None = all (older projects).
    #[serde(default)]
    pub main_parts: Option<usize>,
    /// Match clock / score bug settings.
    #[serde(default)]
    pub clock: Option<crate::clock::ClockOptions>,
    /// Computed on load (not stored): the working videos were cleaned up.
    #[serde(default, skip_deserializing)]
    pub work_missing: bool,
    /// Finished exports.
    #[serde(default)]
    pub exports: Vec<ExportRecord>,
    /// Thumbnail (JPEG path).
    pub thumbnail: Option<PathBuf>,
    /// Created (RFC 3339).
    pub created: String,
    /// Last change (RFC 3339).
    pub updated: String,
}

/// A finished export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportRecord {
    /// Output file.
    pub path: PathBuf,
    /// "full_pitch" / "broadcast".
    pub mode: String,
    /// Size.
    pub width: u32,
    /// Size.
    pub height: u32,
    /// When (RFC 3339).
    pub finished: String,
    /// Processing time (s).
    pub elapsed_secs: f64,
    /// File size (bytes) when it finished.
    #[serde(default)]
    pub size_bytes: u64,
}

impl MatchProject {
    /// True when the prepared (working) videos were cleaned up and must be
    /// re-created before previews / exports.
    pub fn prepared_missing(&self) -> bool {
        self.prepared.as_ref().is_some_and(|p| !p.left.path.is_file() || !p.right.path.is_file())
    }

    /// The clock with its recording offset filled in from the sync (seconds
    /// the earlier phone ran before the stitched timeline starts).
    pub fn clock_with_offset(&self, c: &crate::clock::ClockOptions) -> crate::clock::ClockOptions {
        let fps = self.sync.as_ref().map(|s| s.fps).filter(|f| *f > 1.0).unwrap_or(30000.0 / 1001.0);
        crate::clock::ClockOptions { recording_offset: self.sync_offset().unsigned_abs() as f64 / fps, ..c.clone() }
    }

    /// The sync offset in effect (override or detected).
    pub fn sync_offset(&self) -> i64 {
        self.sync_override
            .or(self.sync.as_ref().map(|s| s.offset_frames))
            .unwrap_or(0)
    }
}

/// Current time as RFC 3339.
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Filesystem-safe slug.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let t = out.trim_matches('-').to_string();
    if t.is_empty() { "untitled".into() } else { t }
}

/// Library folder layout: `<root>/matches/<id>/match.json`, `<root>/venues/<id>.json`.
#[derive(Debug, Clone)]
pub struct Library {
    /// Root folder.
    pub root: PathBuf,
}

impl Library {
    /// Open (and create) a library.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        std::fs::create_dir_all(root.join("matches"))?;
        std::fs::create_dir_all(root.join("venues"))?;
        Ok(Self { root })
    }

    /// Folder of a match.
    pub fn match_dir(&self, id: &str) -> PathBuf {
        self.root.join("matches").join(id)
    }

    /// Save a match.
    pub fn save_match(&self, m: &MatchProject) -> Result<()> {
        let d = self.match_dir(&m.id);
        std::fs::create_dir_all(&d)?;
        write_json(&d.join("match.json"), m)
    }

    /// Load a match.
    pub fn load_match(&self, id: &str) -> Result<MatchProject> {
        let mut m: MatchProject = read_json(&self.match_dir(id).join("match.json"))?;
        m.work_missing = m.prepared_missing();
        Ok(m)
    }

    /// All matches, newest first.
    pub fn list_matches(&self) -> Vec<MatchProject> {
        let mut v: Vec<MatchProject> = std::fs::read_dir(self.root.join("matches"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| read_json(&e.path().join("match.json")).ok())
            .collect();
        v.sort_by(|a: &MatchProject, b| b.updated.cmp(&a.updated));
        v
    }

    /// Delete a match folder (project files and intermediates; never the
    /// original recordings or exported videos outside the folder).
    /// Working-files folder of a match (prepared videos, temp renders).
    pub fn work_dir(&self, id: &str) -> PathBuf {
        self.match_dir(id).join("work")
    }

    /// Bytes used by a match's working files.
    pub fn work_bytes(&self, id: &str) -> u64 {
        dir_bytes(&self.work_dir(id))
    }

    /// Delete a match's working files (never the original recordings or
    /// exported videos). Returns the bytes freed.
    pub fn clean_work(&self, id: &str) -> Result<u64> {
        let d = self.work_dir(id);
        let n = dir_bytes(&d);
        if d.starts_with(self.root.join("matches")) && d.is_dir() {
            std::fs::remove_dir_all(&d)?;
        }
        Ok(n)
    }

    pub fn delete_match(&self, id: &str) -> Result<()> {
        let d = self.match_dir(id);
        if d.starts_with(self.root.join("matches")) && d.is_dir() {
            std::fs::remove_dir_all(&d)?;
        }
        Ok(())
    }

    /// Save a venue.
    pub fn save_venue(&self, v: &Venue) -> Result<()> {
        write_json(&self.root.join("venues").join(format!("{}.json", v.id)), v)
    }

    /// Load a venue.
    pub fn load_venue(&self, id: &str) -> Result<Venue> {
        let mut v: Venue = read_json(&self.root.join("venues").join(format!("{id}.json")))?;
        if v.migrate_auto_lenses() {
            log::info!("venue {}: guessed lens set back to automatic", v.id);
            self.save_venue(&v)?;
        }
        Ok(v)
    }

    /// All venues.
    pub fn list_venues(&self) -> Vec<Venue> {
        let mut v: Vec<Venue> = std::fs::read_dir(self.root.join("venues"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| read_json::<Venue>(&e.path()).ok())
            .map(|mut v| {
                if v.migrate_auto_lenses() {
                    log::info!("venue {}: guessed lens set back to automatic", v.id);
                    let _ = self.save_venue(&v);
                }
                v
            })
            .collect();
        v.sort_by(|a: &Venue, b| a.name.cmp(&b.name));
        v
    }

    /// Unique id for a new match.
    pub fn new_match_id(&self, name: &str, date: &str) -> String {
        let base = slug(&format!("{date} {name}"));
        let mut id = base.clone();
        let mut n = 2;
        while self.match_dir(&id).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    }
}

/// Write JSON atomically (temp file + rename).
pub fn write_json<T: Serialize>(path: &Path, v: &T) -> Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v)?)?;
    std::fs::rename(&tmp, path).with_context(|| format!("save {}", path.display()))
}

/// Read JSON.
pub fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let s = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_slice(&s).with_context(|| format!("parse {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guessed_lens_goes_back_to_automatic() {
        let mut v: Venue = serde_json::from_value(serde_json::json!({
            "id": "home-ground", "name": "Home ground",
            "left_lens": null, "right_lens": null,
            "calibration": null, "field_roi": null, "video_size": [1920, 1080],
            "updated": "2026-12-01T00:00:00Z",
            "lens_info": [
                {"summary": "best match Samsung Galaxy S23 Ultra, 1x (auto-detected, 84 % confidence)", "source": "auto", "confidence": 0.84, "camera_model": null},
                {"summary": "iPhone 13, 1x (chosen by hand)", "source": "manual", "confidence": 1.0, "camera_model": null}
            ]
        }))
        .unwrap();
        assert!(v.migrate_auto_lenses());
        let info = v.lens_info.as_ref().unwrap();
        assert_eq!(info[0].source, crate::lensdetect::LensSource::Fallback);
        assert_eq!(info[1].source, crate::lensdetect::LensSource::Manual);
        assert!(v.lens_reset && v.calibration.is_none());
        assert!(!v.migrate_auto_lenses(), "second run changes nothing");
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("2026-11-20 Wadi Degla vs Pyramids!"), "2026-11-20-wadi-degla-vs-pyramids");
        assert_eq!(slug("***"), "untitled");
    }

    #[test]
    fn library_roundtrip() {
        let d = tempfile::tempdir().unwrap();
        let lib = Library::open(d.path()).unwrap();
        let id = lib.new_match_id("A vs B", "2026-11-20");
        let m = MatchProject {
            id: id.clone(),
            name: "A vs B".into(),
            created: now(),
            updated: now(),
            sync_override: Some(-3),
            ..Default::default()
        };
        lib.save_match(&m).unwrap();
        assert_eq!(lib.list_matches().len(), 1);
        assert_eq!(lib.load_match(&id).unwrap().sync_offset(), -3);
        assert_ne!(lib.new_match_id("A vs B", "2026-11-20"), id);
        lib.delete_match(&id).unwrap();
        assert!(lib.list_matches().is_empty());
    }
}

/// Total size of the files under a folder.
pub fn dir_bytes(d: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(d) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_bytes(&e.path()),
            Ok(_) => e.metadata().map(|m| m.len()).unwrap_or(0),
            Err(_) => 0,
        })
        .sum()
}
