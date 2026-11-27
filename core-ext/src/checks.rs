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
    if s >= 60 { format!("{} min {} s", s / 60, s % 60) } else { format!("{s} s") }
}

/// Run all checks. `sync` and `free_bytes` are optional (not known yet at import).
pub fn check(left: &[VideoInfo], right: &[VideoInfo], sync: Option<&SyncReport>, free_bytes: Option<u64>) -> Vec<FootageWarning> {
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
    if (l.width, l.height) != (r.width, r.height) || (l.fps() - r.fps()).abs() > 0.5 || l.codec != r.codec {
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
    let shortest = left.iter().map(|v| v.duration).sum::<f64>().min(right.iter().map(|v| v.duration).sum::<f64>());
    if shortest > 0.0 && shortest < 30.0 * 60.0 && shortest > 120.0 {
        out.push(w(
            "short",
            "Recording shorter than a half",
            format!("The shorter recording is {}.", mmss(shortest)),
            "A half is usually 40-45 minutes. Check that the phones didn't stop early (storage full, a call, overheating). Use aeroplane mode and free storage.",
        ));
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
        let codes: Vec<String> = check(&[l], &[r], Some(&sync), Some(10_000_000_000)).into_iter().map(|w| w.code).collect();
        for c in ["start_apart", "mismatch", "hdr", "low_res", "rotated", "disk"] {
            assert!(codes.contains(&c.to_string()), "{c} missing in {codes:?}");
        }
        let detail = check(&[vi(1920, 1080, 30, false)], &[vi(1920, 1080, 30, false)], Some(&sync), None)[0].detail.clone();
        assert!(detail.contains("13 min 34 s"), "{detail}");
    }
}
