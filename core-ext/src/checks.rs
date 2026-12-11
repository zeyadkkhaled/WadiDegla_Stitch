//! Footage checks after import: friendly warnings (never blocking) with a
//! short "why this matters".

use serde::{Deserialize, Serialize};

use crate::media::VideoInfo;
use crate::sync::SyncReport;

/// One warning for the UI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FootageWarning {
    /// Stable code (for tests / analytics-free UI logic).
    pub code: String,
    /// Short headline.
    pub title: String,
    /// What we found.
    pub detail: String,
    /// Why it matters / what to do next time.
    pub why: String,
}

fn w(code: &str, title: &str, detail: String, why: &str) -> FootageWarning {
    FootageWarning {
        code: code.into(),
        title: title.into(),
        detail,
        why: why.into(),
    }
}

fn mmss(s: f64) -> String {
    let s = s.abs().round() as u64;
    if s >= 60 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

/// Run all checks. `sync` and `free_bytes` are optional (not known yet at import).
pub fn check(
    left: &[VideoInfo],
    right: &[VideoInfo],
    sync: Option<&SyncReport>,
    free_bytes: Option<u64>,
) -> Vec<FootageWarning> {
    let mut out = Vec::new();
    let (Some(l), Some(r)) = (left.first(), right.first()) else {
        return out;
    };
    if let Some(s) = sync
        && s.offset_secs.abs() > 30.0
    {
        let who = if s.offset_secs > 0.0 { "right" } else { "left" };
        out.push(w(
            "start_apart",
            "Phones started far apart",
            format!("The {who} phone started {} earlier.", mmss(s.offset_secs)),
            "The app lines them up by sound, so this works, but the extra minutes cost storage and processing time. Start both phones within a few seconds and clap once in view of both.",
        ));
    }
    if (l.width, l.height) != (r.width, r.height)
        || (l.fps() - r.fps()).abs() > 0.5
        || l.codec != r.codec
    {
        out.push(w(
            "mismatch",
            "The two phones recorded differently",
            format!(
                "Left {}x{} {:.0} fps {}, right {}x{} {:.0} fps {}.",
                l.width, l.height, l.fps(), l.codec, r.width, r.height, r.fps(), r.codec
            ),
            "The app converts them to match, which takes extra time and some quality. Set both phones to the same resolution and frame rate (e.g. 1080p 30 fps).",
        ));
    }
    for (side, v) in [("left", l), ("right", r)] {
        if v.is_hdr() {
            out.push(w(
                "hdr",
                "HDR video detected",
                format!("The {side} phone recorded HDR{}.", if v.dolby_vision { " (Dolby Vision)" } else { "" }),
                "HDR must be converted to normal video, which takes longer and can shift colours. Turn it off: Settings > Camera > Record Video > HDR Video.",
            ));
        }
        if v.display_size().1 <= 720 {
            out.push(w(
                "low_res",
                "Low resolution",
                format!("The {side} phone recorded {}x{}.", v.width, v.height),
                "Players far away will be blurry. Record at 1080p or 4K.",
            ));
        }
        if v.rotation != 0 {
            out.push(w(
                "rotated",
                "Video is rotated",
                format!("The {side} video is stored rotated by {}°.", v.rotation),
                "The phone was upside down or in portrait. The app fixes it, but it costs time. Mount the phones in landscape, the right way up.",
            ));
        }
        if v.focal_35mm.is_some_and(|f| f < 18.0) {
            out.push(w(
                "ultra_wide",
                "0.5x (ultra-wide) lens used",
                format!("The {side} phone used the {:.0} mm (0.5x) lens.", v.focal_35mm.unwrap_or(0.0)),
                "The ultra-wide lens bends lines strongly and makes players tiny. Use the 1x main lens and pick the matching lens in Venue setup.",
            ));
        }
    }
    let shortest = left
        .iter()
        .map(|v| v.duration)
        .sum::<f64>()
        .min(right.iter().map(|v| v.duration).sum::<f64>());
    if shortest > 0.0 && shortest < 30.0 * 60.0 && shortest > 120.0 {
        out.push(w(
            "short",
            "Recording shorter than a half",
            format!("The shorter recording is {}.", mmss(shortest)),
            "A half is usually 40-45 minutes. Check that the phones didn't stop early (storage full, a call, overheating). Use aeroplane mode and free storage.",
        ));
    }
    for (side, v) in [("left", l), ("right", r)] {
        if let Some(why) = looks_recompressed(v) {
            out.push(w(
                "compressed_copy",
                "Compressed copy",
                format!("The {side} video looks like a compressed copy ({why})."),
                "This looks like a compressed copy; use the original file from the phone for best quality and reliable sync.",
            ));
        }
    }
    if let Some(free) = free_bytes
        && free < 30_000_000_000
    {
        out.push(w(
            "disk",
            "Low disk space",
            format!("{:.0} GB free.", free as f64 / 1e9),
            "Processing a full half needs about 30 GB while it runs. Free some space or choose another drive in Settings.",
        ));
    }
    out
}

/// Why a file looks re-compressed (shared/exported copy rather than the
/// phone original): name says "compressed", an sRGB transfer tag (made by an
/// editing/compression tool, phones write BT.709 or HDR), or a bitrate far
/// below a phone's for its resolution.
pub fn looks_recompressed(v: &VideoInfo) -> Option<String> {
    let name = v
        .path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if name.contains("compressed") {
        return Some("file name".into());
    }
    if v.color_transfer.as_deref() == Some("iec61966-2-1") {
        return Some("sRGB colour tag".into());
    }
    let px = v.width as f64 * v.height as f64 * v.fps().max(1.0);
    if v.size_bytes > 0 && v.duration > 10.0 && px > 0.0 {
        let mbps = v.size_bytes as f64 * 8.0 / v.duration / 1e6;
        // Phones: ~0.15-0.3 bits per pixel (1080p30 H.264 ~ 17 Mbit/s). Below 0.05 is a re-encode.
        if v.size_bytes as f64 * 8.0 / v.duration / px < 0.05 {
            return Some(format!(
                "only {mbps:.1} Mbit/s for {}p",
                v.height.min(v.width)
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vi(w: u32, h: u32, fps: u32, hdr: bool) -> VideoInfo {
        VideoInfo {
            path: "x".into(),
            width: w,
            height: h,
            fps_num: fps,
            fps_den: 1,
            duration: 2700.0,
            codec: "h264".into(),
            rotation: 0,
            creation_time: None,
            model: None,
            audio_codec: None,
            size_bytes: 0,
            color_transfer: hdr.then(|| "arib-std-b67".into()),
            color_primaries: None,
            pix_fmt: None,
            dolby_vision: false,
            focal_35mm: None,
        }
    }

    #[test]
    fn compressed_copies_are_noted() {
        let mut a = vi(1280, 720, 30, false);
        a.path = "IMG_2272-compressed.mp4".into();
        assert!(looks_recompressed(&a).is_some());
        let mut b = vi(1280, 720, 30, false);
        b.color_transfer = Some("iec61966-2-1".into());
        assert!(looks_recompressed(&b).is_some());
        let mut c = vi(1920, 1080, 30, false);
        c.size_bytes = (2_000_000.0 / 8.0 * c.duration) as u64; // 2 Mbit/s 1080p30
        assert!(looks_recompressed(&c).is_some());
        c.size_bytes = (17_000_000.0 / 8.0 * c.duration) as u64; // phone original
        assert!(looks_recompressed(&c).is_none());
        let codes: Vec<_> = check(&[a.clone()], &[a], None, None)
            .into_iter()
            .map(|w| w.code)
            .collect();
        assert!(codes.contains(&"compressed_copy".to_string()));
    }

    #[test]
    fn clean_footage_has_no_warnings() {
        let a = vi(1920, 1080, 30, false);
        assert!(check(&[a.clone()], &[a], None, Some(100_000_000_000)).is_empty());
    }

    #[test]
    fn real_match_problems_are_reported() {
        let l = vi(1920, 1080, 60, true);
        let mut r = vi(1280, 720, 30, true);
        r.rotation = 180;
        let sync = SyncReport {
            offset_secs: 814.4,
            offset_frames: 24408,
            fps: 29.97,
            confidence: 0.95,
            verdict: String::new(),
            estimates: Vec::new(),
            drift_ms_per_min: None,
        };
        let codes: Vec<String> = check(&[l], &[r], Some(&sync), Some(10_000_000_000))
            .into_iter()
            .map(|w| w.code)
            .collect();
        for c in [
            "start_apart",
            "mismatch",
            "hdr",
            "low_res",
            "rotated",
            "disk",
        ] {
            assert!(codes.contains(&c.to_string()), "{c} missing in {codes:?}");
        }
        let detail = check(
            &[vi(1920, 1080, 30, false)],
            &[vi(1920, 1080, 30, false)],
            Some(&sync),
            None,
        )[0]
        .detail
        .clone();
        assert!(detail.contains("13 min 34 s"), "{detail}");
    }
}
