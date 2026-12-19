//! Finish notifications (system notification + sound + taskbar flash / Dock bounce)
//! and "open the app on that match" after a notification is clicked.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::jobs::{JobInfo, Status};
use crate::AppState;

/// Where a clicked notification should take the user.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpenTarget {
    /// A match at a step (0 videos .. 4 export).
    Match { id: String, step: u8 },
}

static PENDING: Mutex<Option<(OpenTarget, Instant)>> = Mutex::new(None);
/// A notification target is used when the app is brought forward within this time.
const PENDING_FOR: Duration = Duration::from_secs(15 * 60);

/// Notification texts (shown by the Rust side when a job ends).
mod text {
    pub const PREPARE_DONE: &str = "Videos ready";
    pub const PREPARE_DONE_BODY: &str = "{m}: synced and ready for the next step.";
    pub const PREPARE_FAILED: &str = "Preparing the videos failed";
    pub const EXPORT_DONE: &str = "Export finished";
    pub const EXPORT_DONE_BODY: &str = "{m} is ready.";
    pub const EXPORT_FAILED: &str = "Export failed";
    pub const CALIBRATE_DONE: &str = "Calibration finished";
    pub const CALIBRATE_DONE_BODY: &str = "{m}: the cameras are lined up.";
    pub const CALIBRATE_FAILED: &str = "Calibration failed";
}

/// The match name from a job title ("Preparing videos - <name>", "<label> - <name>").
fn match_name(info: &JobInfo) -> String {
    info.title.rsplit_once(" - ").map(|(_, n)| n).unwrap_or(&info.title).to_string()
}

/// Called by the job worker when a job ends.
pub fn job_ended(app: &AppHandle, info: &JobInfo) {
    let failed = match info.status {
        Status::Done => false,
        Status::Failed => true,
        _ => return,
    };
    let secs = info.elapsed_secs.unwrap_or(0.0);
    let (title, body, step) = match (info.kind.as_str(), failed) {
        ("prepare", false) => (text::PREPARE_DONE, text::PREPARE_DONE_BODY.to_string(), 1),
        ("prepare", true) => (text::PREPARE_FAILED, info.error.clone().unwrap_or_default(), 0),
        ("export", false) => (text::EXPORT_DONE, text::EXPORT_DONE_BODY.to_string(), 4),
        ("export", true) => (text::EXPORT_FAILED, info.error.clone().unwrap_or_default(), 4),
        ("calibrate", false) if secs > 30.0 => (text::CALIBRATE_DONE, text::CALIBRATE_DONE_BODY.to_string(), 2),
        ("calibrate", true) if secs > 30.0 => (text::CALIBRATE_FAILED, info.error.clone().unwrap_or_default(), 2),
        _ => return,
    };
    let (on, sound) = {
        let s = app.state::<AppState>();
        let s = s.settings.lock().unwrap();
        (s.notify_done, s.notify_sound)
    };
    if !on {
        return;
    }
    // Exports: the whole title ("Broadcast (clip) - <match>").
    let who = if info.kind == "export" { info.title.clone() } else { match_name(info) };
    let body = body.replace("{m}", &who);
    let focused = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_focused().unwrap_or(false) && w.is_visible().unwrap_or(false));
    *PENDING.lock().unwrap() = (!focused).then(|| (OpenTarget::Match { id: info.match_id.clone(), step }, Instant::now()));
    show(app, title, &body, sound);
    if !focused && let Some(w) = app.get_webview_window("main") {
        // Flash the taskbar button (Windows) / bounce the Dock icon (Mac).
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
}

fn show(app: &AppHandle, title: &str, body: &str, sound: bool) {
    let mut n = app.notification().builder().title(title).body(body);
    if sound {
        n = n.sound(if cfg!(target_os = "macos") { "default" } else { "Default" });
    }
    if let Err(e) = n.show() {
        log::warn!("notification failed: {e}");
    }
}

/// The app was brought forward: tell the UI to pick up a pending target (if any).
pub fn brought_forward(app: &AppHandle) {
    let fresh = PENDING
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|(_, at)| at.elapsed() < PENDING_FOR);
    if fresh {
        let _ = app.emit("pending-open", ());
    }
}

/// Where to go after a notification click (taken once).
#[tauri::command]
pub fn take_pending_open() -> Option<OpenTarget> {
    PENDING
        .lock()
        .unwrap()
        .take()
        .filter(|(_, at)| at.elapsed() < PENDING_FOR)
        .map(|(t, _)| t)
}

/// Show the main window (second launch, clicked notification).
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
    brought_forward(app);
}
