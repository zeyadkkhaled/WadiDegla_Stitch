//! Panorama Studio engine extensions on top of reco.
//!
//! * [`prepare`]: join split recordings, normalise size / fps / rotation.
//! * [`lens`]: lens profile search, presets and scaling.
//! * [`sync`]: long-range audio sync with confidence.
//! * [`calibrate`]: calibration with our lens + sync choices.
//! * [`view`]: renderer helpers and the full-pitch (no black areas) solver.
//! * [`export`]: full-pitch / broadcast export over time segments.
//! * [`suggest`]: start / end / half-time suggestions.
//! * [`preview`]: decoders + renderer for live JPEG previews.
//! * [`project`]: match and venue files.
//! * [`media`]: ffmpeg / ffprobe helpers.

/// reco crates, re-exported so the app needs no direct engine dependency.
pub use reco_core;
pub use reco_io;

pub mod broadcast;
pub mod calibrate;
pub mod checks;
pub mod clock;
pub mod color;
pub mod export;
pub mod frame;
pub mod lens;
pub mod lensdetect;
pub mod media;
pub mod pitch;
pub mod prepare;
pub mod preview;
pub mod project;
pub mod report;
pub mod selfcheck;
pub mod suggest;
pub mod sync;
pub mod tonemap_check;
pub mod view;

/// Crate version (shown in the About box and diagnostics).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Output size presets for the full-pitch view.
pub const FULL_PITCH_SIZES: &[(u32, u32, &str)] = &[
    (3840, 1080, "3840 x 1080 (default)"),
    (2560, 720, "2560 x 720"),
    (1920, 540, "1920 x 540"),
    (1920, 1080, "1920 x 1080 (16:9, letterboxed)"),
];

/// Output size presets for the broadcast view.
pub const BROADCAST_SIZES: &[(u32, u32, &str)] = &[
    (1920, 1080, "1920 x 1080 (default)"),
    (1280, 720, "1280 x 720"),
    (3840, 2160, "3840 x 2160"),
];

/// Initialise logging for CLI tools (RUST_LOG respected).
pub fn init_cli_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,wgpu=warn,naga=warn")),
        )
        .with_writer(std::io::stderr)
        .try_init();
}
