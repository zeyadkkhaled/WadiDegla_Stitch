//! Input preparation: join split recordings and normalise the two sides to a
//! common resolution / frame rate / orientation.
//!
//! reco's `stitch` requires both inputs to have identical frame size (it
//! crashes with "frame data size mismatch" otherwise) and the same frame rate.
//! Phones also split long recordings and may record rotated. This module
//! turns 1..N files per side into exactly one ready-to-stitch file per side,
//! re-encoding only what actually differs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::media::{self, VideoInfo};

/// Common output format both sides are brought to.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct TargetFormat {
    /// Width in pixels (even).
    pub width: u32,
    /// Height in pixels (even).
    pub height: u32,
    /// Frame-rate numerator.
    pub fps_num: u32,
    /// Frame-rate denominator.
    pub fps_den: u32,
}

impl TargetFormat {
    /// Frames per second.
    pub fn fps(&self) -> f64 {
        self.fps_num as f64 / self.fps_den.max(1) as f64
    }
}

/// One prepared side.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedSide {
    /// The single file to feed the engine.
    pub path: PathBuf,
    /// Probe of `path`.
    pub info: VideoInfo,
    /// Original files in playback order.
    pub sources: Vec<PathBuf>,
    /// True when several files were joined.
    pub joined: bool,
    /// True when the video was re-encoded (size/fps/rotation change).
    pub reencoded: bool,
}

/// Both sides, ready to calibrate and stitch.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedPair {
    /// Left camera.
    pub left: PreparedSide,
    /// Right camera.
    pub right: PreparedSide,
    /// The common format.
    pub target: TargetFormat,
    /// Human-readable notes about what was done.
    pub notes: Vec<String>,
}

/// Options for [`prepare_pair`].
#[derive(Debug, Clone)]
pub struct PrepareOptions {
    /// Folder for joined / normalised intermediates.
    pub work_dir: PathBuf,
    /// Force a specific ffmpeg H.264 encoder (otherwise best available).
    pub encoder: Option<String>,
}

/// Progress callback payload.
#[derive(Debug, Clone, Serialize)]
pub struct PrepareProgress {
    /// What is happening ("Joining left", "Converting right", ...).
    pub stage: String,
    /// 0..1 within the stage.
    pub fraction: f64,
}

/// Sort files into playback order: container creation time when every file
/// has one, otherwise natural filename order.
pub fn order_files(files: &[PathBuf]) -> Result<Vec<(PathBuf, VideoInfo)>> {
    let mut v: Vec<(PathBuf, VideoInfo)> = files
        .iter()
        .map(|f| media::probe(f).map(|i| (f.clone(), i)))
        .collect::<Result<_>>()?;
    let all_have_time = v.iter().all(|(_, i)| i.creation_time.is_some());
    v.sort_by(|(pa, ia), (pb, ib)| {
        let by_time = if all_have_time {
            let ta = parse_time(ia.creation_time.as_deref());
            let tb = parse_time(ib.creation_time.as_deref());
            ta.partial_cmp(&tb).unwrap_or(std::cmp::Ordering::Equal)
        } else {
            std::cmp::Ordering::Equal
        };
        by_time.then_with(|| natural_cmp(&file_name(pa), &file_name(pb)))
    });
    Ok(v)
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

fn parse_time(s: Option<&str>) -> f64 {
    s.and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.timestamp_millis() as f64)
        .unwrap_or(f64::MAX)
}

/// Natural ordering ("clip2" < "clip10").
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek(), bi.peek()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, _) => return std::cmp::Ordering::Less,
            (_, None) => return std::cmp::Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                    na.push(c);
                    ai.next();
                }
                let mut nb = String::new();
                while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                    nb.push(c);
                    bi.next();
                }
                let (x, y) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
            }
            (Some(ca), Some(cb)) => {
                let o = ca.cmp(cb);
                if o != std::cmp::Ordering::Equal {
                    return o;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

/// Pick the common format for two sides.
///
/// * Frame rate: the lower of the two when they differ by more than 0.5 fps
///   (dropping frames is lossless in quality; inventing them is not).
/// * Size: the larger of the two display sizes (by area), rounded to even.
pub fn choose_target(left: &VideoInfo, right: &VideoInfo) -> TargetFormat {
    let (fps_num, fps_den) = if (left.fps() - right.fps()).abs() > 0.5 {
        if left.fps() < right.fps() {
            (left.fps_num, left.fps_den)
        } else {
            (right.fps_num, right.fps_den)
        }
    } else {
        (left.fps_num, left.fps_den)
    };
    let (lw, lh) = left.display_size();
    let (rw, rh) = right.display_size();
    let (w, h) = if (lw as u64 * lh as u64) >= (rw as u64 * rh as u64) {
        (lw, lh)
    } else {
        (rw, rh)
    };
    TargetFormat {
        width: w & !1,
        height: h & !1,
        fps_num,
        fps_den,
    }
}

/// Does `info` need re-encoding to match `t`?
pub fn needs_reencode(info: &VideoInfo, t: &TargetFormat) -> bool {
    info.is_hdr()
        || info.rotation != 0
        || info.width != t.width
        || info.height != t.height
        || (info.fps() - t.fps()).abs() > 0.01
}

/// Join + normalise both sides.
pub fn prepare_pair(
    left_files: &[PathBuf],
    right_files: &[PathBuf],
    opts: &PrepareOptions,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(PrepareProgress),
) -> Result<PreparedPair> {
    if left_files.is_empty() || right_files.is_empty() {
        bail!("pick at least one video for each side");
    }
    std::fs::create_dir_all(&opts.work_dir)
        .with_context(|| format!("create work folder {}", opts.work_dir.display()))?;
    let mut notes = Vec::new();

    let left = order_files(left_files)?;
    let right = order_files(right_files)?;
    check_side_consistent("left", &left)?;
    check_side_consistent("right", &right)?;

    let target = choose_target(&left[0].1, &right[0].1);
    let encoder = match &opts.encoder {
        Some(e) => e.clone(),
        None => media::available_h264_encoders()
            .into_iter()
            .next()
            .unwrap_or_else(|| "libx264".into()),
    };

    let any_hdr = left[0].1.is_hdr() || right[0].1.is_hdr();
    let tonemap_route = if any_hdr {
        let r = media::tonemap_route().ok_or_else(|| anyhow::anyhow!(media::NO_TONEMAP_MSG))?;
        let score = crate::tonemap_check::score_of(r)
            .map(|s| format!("dE {:.2}, cast {:.2}", s.de, s.cast))
            .unwrap_or_else(|| "forced".into());
        log::info!("GPU: {}", crate::tonemap_check::gpu_info());
        log::info!(
            "HDR tone-map route: {} (validation {score}); decode -hwaccel {}",
            r.name(),
            r.hwaccel()
        );
        notes.push(format!("HDR tone-map route: {}", r.name()));
        Some(r)
    } else {
        None
    };
    let mut sides = Vec::new();
    for (name, files) in [("left", &left), ("right", &right)] {
        let first = &files[0].1;
        let reencode = needs_reencode(first, &target);
        let total_secs: f64 = files.iter().map(|(_, i)| i.duration).sum();
        let sources: Vec<PathBuf> = files.iter().map(|(p, _)| p.clone()).collect();
        let joined = files.len() > 1;
        // Fresh per side: a route rejected on the other side is skipped here too.
        let mut route = tonemap_route
            .and_then(|_| media::tonemap_route())
            .or(tonemap_route);
        let path = loop {
            let gpu_tonemap = route.is_some_and(|r| r.uses_vulkan());
            // HDR sources decode the way the route was validated; everything else as before.
            let hwaccel = if first.is_hdr() {
                route.map(|r| r.hwaccel()).unwrap_or("auto")
            } else {
                "auto"
            };
            let path = if !reencode && !joined {
                files[0].0.clone()
            } else {
                let out = opts.work_dir.join(format!("{name}_prepared.mp4"));
                let mut args: Vec<OsString> = Vec::new();
                if reencode && first.is_hdr() && gpu_tonemap {
                    args.extend(["-init_hw_device", "vulkan"].map(OsString::from));
                }
                let list;
                if joined {
                    list = write_concat_list(
                        &opts.work_dir.join(format!("{name}_list.txt")),
                        &sources,
                    )?;
                    args.extend(["-f", "concat", "-safe", "0"].map(OsString::from));
                    if reencode {
                        args.extend(["-hwaccel", hwaccel].map(OsString::from));
                    }
                    args.push("-i".into());
                    args.push(list.into_os_string());
                } else {
                    args.extend(["-hwaccel", hwaccel, "-i"].map(OsString::from));
                    args.push(files[0].0.clone().into_os_string());
                }
                args.extend(["-map", "0:v:0", "-map", "0:a:0?", "-dn", "-sn"].map(OsString::from));
                if reencode {
                    let mut what: Vec<String> = Vec::new();
                    if first.rotation != 0 {
                        what.push(format!("rotation {}°", first.rotation));
                    }
                    if first.display_size() != (target.width, target.height) {
                        let (w, h) = first.display_size();
                        what.push(format!("{w}x{h} -> {}x{}", target.width, target.height));
                    }
                    if (first.fps() - target.fps()).abs() > 0.01 {
                        what.push(format!("{:.2} -> {:.2} fps", first.fps(), target.fps()));
                    }
                    notes.push(format!(
                        "{name}: re-encoded with {encoder} ({})",
                        what.join(", ")
                    ));
                    if first.is_hdr() {
                        what.push(format!(
                            "HDR {} tone-mapped to SDR",
                            match first.color_transfer.as_deref() {
                                Some("arib-std-b67") => "HLG",
                                Some("smpte2084") => "PQ",
                                _ => "BT.2020",
                            }
                        ));
                    }
                    let tonemap = if first.is_hdr() {
                        let route = route.unwrap_or(media::ToneMap::Zscale);
                        let peak = if route == media::ToneMap::Lut3d {
                            let p = media::hdr_peak(&files[0].0, files[0].1.duration);
                            notes.push(format!("{name}: HDR peak {p:.3} (tone-map LUT)"));
                            p
                        } else {
                            1.0
                        };
                        // Test hook: PANO_TEST_CORRUPT_PREPARE=<route id> swaps the chroma planes
                        // after that route (the Intel Arc symptom), to exercise the re-prepare path.
                        let corrupt = std::env::var("PANO_TEST_CORRUPT_PREPARE")
                            .is_ok_and(|v| v == route.id());
                        format!(
                            "{},{}",
                            media::hdr_to_sdr_filter_for(
                                route,
                                first.color_transfer.as_deref(),
                                peak
                            )?,
                            if corrupt { "shuffleplanes=0:2:1," } else { "" }
                        )
                    } else {
                        String::new()
                    };
                    let vf = format!(
                        "fps={}/{},{}scale={}:{}:force_original_aspect_ratio=increase:flags=lanczos,crop={}:{},setsar=1",
                        target.fps_num,
                        target.fps_den,
                        tonemap,
                        target.width,
                        target.height,
                        target.width,
                        target.height
                    );
                    args.extend([
                        "-vf".into(),
                        OsString::from(vf),
                        "-fps_mode".into(),
                        "cfr".into(),
                    ]);
                    for a in media::intermediate_encoder_args(&encoder) {
                        args.push(a.into());
                    }
                    // Short GOP keeps seeking fast for previews and proxies.
                    let gop = (target.fps() * 2.0).round().max(1.0) as u32;
                    args.extend(["-g".into(), OsString::from(gop.to_string())]);
                    if first.audio_codec.as_deref() == Some("aac") {
                        args.extend(["-c:a", "copy"].map(OsString::from));
                    } else {
                        args.extend(["-c:a", "aac", "-b:a", "160k"].map(OsString::from));
                    }
                } else {
                    notes.push(format!(
                        "{name}: joined {} files without re-encoding",
                        files.len()
                    ));
                    args.extend(["-c", "copy"].map(OsString::from));
                }
                args.extend(["-movflags", "+faststart"].map(OsString::from));
                args.push(out.clone().into_os_string());
                let stage = if reencode {
                    format!("Converting {name} video")
                } else {
                    format!("Joining {name} videos")
                };
                media::run_ffmpeg(&args, total_secs, cancel, |f| {
                    on_progress(PrepareProgress {
                        stage: stage.clone(),
                        fraction: f,
                    })
                })?;
                out
            };
            // Check the result: a route can run fine and still give wrong colours
            // (libplacebo on Intel Arc). Compare with the LUT; on a mismatch, redo
            // this side with the next validated route.
            if let Some(r) =
                route.filter(|r| reencode && first.is_hdr() && *r != media::ToneMap::Lut3d)
                && std::env::var_os("PANO_SKIP_PREPARED_CHECK").is_none()
            {
                match crate::tonemap_check::check_prepared(
                    &path,
                    &files[0].0,
                    files[0].1.duration,
                    first.color_transfer.as_deref(),
                    target.width,
                    target.height,
                ) {
                    Ok((de, cast)) if crate::tonemap_check::prepared_ok(de, cast) => {
                        log::info!(
                            "{name}: prepared colours checked against the LUT: dE {de:.2}, cast {cast:.2} (ok)"
                        );
                    }
                    Ok((de, cast)) => {
                        media::reject_route(r);
                        let next = media::tonemap_route();
                        log::warn!(
                            "{name}: prepared colours wrong with {} (dE {de:.2}, cast {cast:.2}); retrying with {}",
                            r.name(),
                            next.map(|n| n.name()).unwrap_or("none")
                        );
                        let Some(n) = next.filter(|n| *n != r) else {
                            bail!(media::NO_TONEMAP_MSG)
                        };
                        notes.push(format!(
                        "{name}: colours from {} looked wrong on this computer, so the video was prepared again with {}.",
                        r.name(),
                        n.name()
                    ));
                        route = Some(n);
                        continue;
                    }
                    Err(e) => log::warn!("{name}: could not check the prepared colours: {e:#}"),
                }
            }
            break path;
        };
        let info = media::probe(&path)?;
        log::info!(
            "{name}: prepared {} ({}x{}, pix_fmt {}, decode -hwaccel {}{})",
            path.display(),
            info.width,
            info.height,
            info.pix_fmt.as_deref().unwrap_or("?"),
            if first.is_hdr() {
                route.map(|r| r.hwaccel()).unwrap_or("auto")
            } else {
                "auto"
            },
            route
                .filter(|_| first.is_hdr())
                .map(|r| format!(", tone-map {}", r.id()))
                .unwrap_or_default()
        );
        sides.push(PreparedSide {
            path,
            info,
            sources,
            joined,
            reencoded: reencode,
        });
    }
    let right = sides.pop().expect("two sides");
    let left = sides.pop().expect("two sides");
    if left.info.width != right.info.width || left.info.height != right.info.height {
        bail!(
            "internal: sides still differ after preparation ({}x{} vs {}x{})",
            left.info.width,
            left.info.height,
            right.info.width,
            right.info.height
        );
    }
    // A side prepared twice (colour check) adds its notes twice.
    let mut seen = std::collections::HashSet::new();
    notes.retain(|n| seen.insert(n.clone()));
    Ok(PreparedPair {
        left,
        right,
        target,
        notes,
    })
}

fn check_side_consistent(name: &str, files: &[(PathBuf, VideoInfo)]) -> Result<()> {
    let first = &files[0].1;
    for (p, i) in &files[1..] {
        if i.width != first.width
            || i.height != first.height
            || i.codec != first.codec
            || (i.fps() - first.fps()).abs() > 0.01
        {
            bail!(
                "the {name} videos have different formats ({} is {}x{} {} {:.2} fps, {} is {}x{} {} {:.2} fps); \
                 they look like recordings from different cameras",
                files[0].0.display(),
                first.width,
                first.height,
                first.codec,
                first.fps(),
                p.display(),
                i.width,
                i.height,
                i.codec,
                i.fps()
            );
        }
    }
    Ok(())
}

fn write_concat_list(list: &Path, files: &[PathBuf]) -> Result<PathBuf> {
    let mut s = String::new();
    for f in files {
        let abs = std::fs::canonicalize(f).unwrap_or_else(|_| f.clone());
        let mut p = abs.to_string_lossy().replace('\\', "/");
        if let Some(stripped) = p.strip_prefix("//?/") {
            p = stripped.to_string();
        }
        s.push_str(&format!("file '{}'\n", p.replace('\'', "'\\''")));
    }
    std::fs::write(list, s)?;
    Ok(list.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vi(w: u32, h: u32, n: u32, d: u32, rot: i32) -> VideoInfo {
        VideoInfo {
            path: "x".into(),
            width: w,
            height: h,
            fps_num: n,
            fps_den: d,
            duration: 10.0,
            codec: "h264".into(),
            rotation: rot,
            creation_time: None,
            model: None,
            audio_codec: Some("aac".into()),
            size_bytes: 0,
            color_transfer: None,
            color_primaries: None,
            pix_fmt: None,
            dolby_vision: false,
            focal_35mm: None,
        }
    }

    #[test]
    fn target_takes_larger_size_and_lower_fps() {
        let l = vi(1920, 1080, 60000, 1001, 0);
        let r = vi(1280, 720, 30000, 1001, 180);
        let t = choose_target(&l, &r);
        assert_eq!((t.width, t.height), (1920, 1080));
        assert_eq!((t.fps_num, t.fps_den), (30000, 1001));
        assert!(needs_reencode(&l, &t), "fps differs");
        assert!(needs_reencode(&r, &t), "size + rotation differ");
    }

    #[test]
    fn few_pixel_mismatch_is_normalised() {
        let l = vi(2548, 1436, 30, 1, 0);
        let r = vi(2556, 1438, 30, 1, 0);
        let t = choose_target(&l, &r);
        assert_eq!((t.width, t.height), (2556, 1438));
        assert!(needs_reencode(&l, &t));
        assert!(!needs_reencode(&r, &t));
    }

    #[test]
    fn identical_inputs_need_nothing() {
        let l = vi(1920, 1080, 30, 1, 0);
        let t = choose_target(&l, &l.clone());
        assert!(!needs_reencode(&l, &t));
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["clip10.mp4", "clip2.mp4", "clip1.mp4"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["clip1.mp4", "clip2.mp4", "clip10.mp4"]);
    }
}
