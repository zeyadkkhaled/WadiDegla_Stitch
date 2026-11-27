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
    /// Compute (and cache) the full-pitch view for an output size according
    /// to the venue's framing settings.
    pub fn resolve_view(&mut self, w: u32, h: u32) -> anyhow::Result<FullPitchView> {
        if let Some(v) = self.view_for(w, h)
            && v.framing == self.framing
            && v.cylindrical == self.cylindrical
            && (self.framing != crate::view::Framing::Manual
                || self.manual.is_some_and(|m| (m.0, m.1, m.2) == (v.yaw, v.pitch, v.fov)))
        {
            return Ok(v);
        }
        let cal = self
            .calibration
            .clone()
            .ok_or_else(|| anyhow::anyhow!("the venue is not calibrated yet"))?;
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
                    cylindrical: self.cylindrical,
                };
                v.fill = crate::view::empty_fraction(&cal, iw, ih, &v)? > 0.0;
                v
            }
            (crate::view::Framing::FitPitch, Some(roi), _) if roi.left.len() >= 3 && roi.right.len() >= 3 => {
                crate::view::solve_fit_pitch(&cal, iw, ih, aspect, roi, 0.025, self.cylindrical)?
            }
            _ => crate::view::solve_full_pitch(
                &cal,
                iw,
                ih,
                &crate::view::SolveOptions {
                    aspect,
                    cylindrical: self.cylindrical,
                    ..Default::default()
                },
            )?,
        };
        self.set_view(w, h, v);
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
        read_json(&self.root.join("venues").join(format!("{id}.json")))
    }

    /// All venues.
    pub fn list_venues(&self) -> Vec<Venue> {
        let mut v: Vec<Venue> = std::fs::read_dir(self.root.join("venues"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| read_json(&e.path()).ok())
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
