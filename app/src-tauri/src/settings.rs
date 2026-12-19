//! User settings (JSON in the app config folder).

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Persistent settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Where finished videos go.
    pub output_dir: PathBuf,
    /// Where match projects, venues and intermediates live.
    pub library_dir: PathBuf,
    /// "draft" | "standard" | "high".
    pub default_quality: String,
    /// Forced H.264 encoder ("" = automatic).
    pub encoder: String,
    /// "stable" | "beta".
    pub update_channel: String,
    /// Check for updates on launch.
    pub check_updates: bool,
    /// UI language code (only "en" today; strings live in one file).
    pub language: String,
    /// Last folders used per picker ("left", "right", "export", ...).
    pub last_dirs: HashMap<String, String>,
    /// Last venue used.
    pub last_venue: Option<String>,
    /// Last lens query typed.
    pub last_lens_query: Option<String>,
    /// Optional override of the AI model file.
    pub model_path: Option<PathBuf>,
    /// Keep the prepared working videos after export (off: deleted to save
    /// space and re-created when needed).
    pub keep_intermediates: bool,
    /// The Recording tips screen was shown once.
    pub tips_seen: bool,
    /// "dark" | "light".
    pub theme: String,
    /// Visual direction: "floodlight" (default) | "matchday" | "pitchside".
    pub design: String,
    /// Guided tours already finished or skipped ("main", "videos", "sync", ...).
    pub tours_seen: Vec<String>,
    /// System notification when a long job finishes or fails.
    pub notify_done: bool,
    /// ... with a sound.
    pub notify_sound: bool,
    /// The Mac notification-permission explanation was shown.
    pub notify_asked: bool,
    /// Recently picked lens preset ids (newest first).
    pub recent_lenses: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let videos = dirs::video_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let docs = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        // New installs: put videos and working files on the drive with the
        // most free space (they need tens of GB per match).
        let (output_dir, library_dir) = match roomier_drive(&docs) {
            Some(d) => (d.join("Panorama Studio").join("Videos"), d.join("Panorama Studio").join("Library")),
            None => (videos.join("Panorama Studio"), docs.join("Panorama Studio")),
        };
        Self {
            output_dir,
            library_dir,
            default_quality: "standard".into(),
            encoder: String::new(),
            update_channel: "stable".into(),
            check_updates: true,
            language: "en".into(),
            last_dirs: HashMap::new(),
            last_venue: None,
            last_lens_query: None,
            model_path: None,
            keep_intermediates: false,
            tips_seen: false,
            theme: "dark".into(),
            design: "floodlight".into(),
            tours_seen: Vec::new(),
            notify_done: true,
            notify_sound: true,
            notify_asked: false,
            recent_lenses: Vec::new(),
        }
    }
}

impl Settings {
    /// Load from disk (defaults when missing / unreadable).
    pub fn load(path: &std::path::Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Save to disk.
    pub fn save(&self, path: &std::path::Path) -> anyhow::Result<()> {
        panorama_core::project::write_json(path, self)
    }
}

/// Another fixed drive with clearly more free space than the one holding
/// `home` (Windows only; macOS keeps the home folder).
pub fn roomier_drive(home: &std::path::Path) -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let free = |p: &std::path::Path| panorama_core::media::free_space_bytes(p).unwrap_or(0);
    let home_free = free(home);
    let best = ('C'..='Z')
        .map(|c| PathBuf::from(format!("{c}:\\")))
        .filter(|p| p.is_dir())
        .map(|p| (free(&p), p))
        .max_by_key(|(f, _)| *f)?;
    // Only move when the other drive has at least 20 GB and 1.5x more room.
    (best.0 > 20_000_000_000 && best.0 as f64 > home_free as f64 * 1.5 && !home.starts_with(&best.1)).then_some(best.1)
}
