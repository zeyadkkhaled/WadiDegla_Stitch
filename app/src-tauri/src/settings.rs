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
}

impl Default for Settings {
    fn default() -> Self {
        let videos = dirs::video_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let docs = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            output_dir: videos.join("Panorama Studio"),
            library_dir: docs.join("Panorama Studio"),
            default_quality: "standard".into(),
            encoder: String::new(),
            update_channel: "stable".into(),
            check_updates: true,
            language: "en".into(),
            last_dirs: HashMap::new(),
            last_venue: None,
            last_lens_query: None,
            model_path: None,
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
