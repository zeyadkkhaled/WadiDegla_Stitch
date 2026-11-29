//! FFmpeg / FFprobe command-line helpers.
//!
//! reco links FFmpeg as a library for decode/encode; we additionally use the
//! `ffmpeg` / `ffprobe` executables for container-level work (probe, concat,
//! normalise, audio extraction, proxies), exactly like reco's own
//! `calibration_io::extract_audio_pcm` does. The executables are looked up in
//! this order: `$PANO_FFMPEG_DIR`, the directory of the running executable
//! (bundled app), then `PATH`.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

/// Locate an FFmpeg tool (`"ffmpeg"` or `"ffprobe"`).
pub fn tool_path(name: &str) -> PathBuf {
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    if let Ok(dir) = std::env::var("PANO_FFMPEG_DIR") {
        let p = Path::new(&dir).join(&exe);
        if p.is_file() {
            return p;
        }
    }
    if let Ok(me) = std::env::current_exe()
        && let Some(dir) = me.parent()
    {
        for cand in [dir.join(&exe), dir.join("ffmpeg").join(&exe), dir.join("resources").join(&exe)] {
            if cand.is_file() {
                return cand;
            }
        }
    }
    PathBuf::from(exe)
}

/// Make sure child processes started by reco (which calls plain `ffmpeg`)
/// find the same executable we use. Call once at startup.
pub fn export_tool_dir_to_path() {
    let ff = tool_path("ffmpeg");
    if let Some(dir) = ff.parent().filter(|d| !d.as_os_str().is_empty()) {
        let old = std::env::var_os("PATH").unwrap_or_default();
        let mut paths: Vec<PathBuf> = std::env::split_paths(&old).collect();
        if !paths.iter().any(|p| p == dir) {
            paths.insert(0, dir.to_path_buf());
            if let Ok(joined) = std::env::join_paths(paths) {
                // SAFETY: called once at startup before worker threads exist.
                unsafe { std::env::set_var("PATH", joined) };
            }
        }
    }
}

/// A `Command` for an FFmpeg tool with no console window on Windows.
pub fn command(name: &str) -> Command {
    #[allow(unused_mut)]
    let path = tool_path(name);
    let mut cmd = Command::new(&path);
    // macOS app bundle: the tools' libraries live in Contents/Frameworks. Some
    // are loaded by name at run time (sdl2-compat loads libSDL3 that way); let
    // them find the bundled copy instead of failing with an error dialog.
    #[cfg(target_os = "macos")]
    if let Some(fw) = std::path::Path::new(&path).parent().and_then(|d| d.parent()).map(|c| c.join("Frameworks")).filter(|f| f.is_dir()) {
        cmd.env("DYLD_FALLBACK_LIBRARY_PATH", fw);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Basic facts about one video file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VideoInfo {
    /// File path.
    pub path: PathBuf,
    /// Coded width (before rotation).
    pub width: u32,
    /// Coded height (before rotation).
    pub height: u32,
    /// Frame rate numerator.
    pub fps_num: u32,
    /// Frame rate denominator.
    pub fps_den: u32,
    /// Duration in seconds.
    pub duration: f64,
    /// Video codec name (h264, hevc, ...).
    pub codec: String,
    /// Display rotation in degrees (0, 90, 180, 270), normalised to positive.
    pub rotation: i32,
    /// Container creation time (ISO 8601) if present.
    pub creation_time: Option<String>,
    /// Device model tag (e.g. "iPhone 14 Pro") if present.
    pub model: Option<String>,
    /// Audio codec, if the file has audio.
    pub audio_codec: Option<String>,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Transfer characteristic (e.g. "bt709", "arib-std-b67" = HLG, "smpte2084" = PQ).
    #[serde(default)]
    pub color_transfer: Option<String>,
    /// Colour primaries (e.g. "bt709", "bt2020").
    #[serde(default)]
    pub color_primaries: Option<String>,
    /// Pixel format (e.g. "yuv420p", "yuv420p10le").
    #[serde(default)]
    pub pix_fmt: Option<String>,
    /// Dolby Vision metadata present.
    #[serde(default)]
    pub dolby_vision: bool,
    /// 35 mm-equivalent focal length from phone metadata (e.g. 26 = 1x, 13 = 0.5x).
    #[serde(default)]
    pub focal_35mm: Option<f32>,
}

impl VideoInfo {
    /// HDR video (HLG / PQ transfer or BT.2020 primaries) that must be
    /// tone-mapped to SDR before stitching.
    pub fn is_hdr(&self) -> bool {
        matches!(self.color_transfer.as_deref(), Some("arib-std-b67" | "smpte2084"))
            || self.color_primaries.as_deref() == Some("bt2020")
            || self.dolby_vision
    }

    /// Frames per second as a float.
    pub fn fps(&self) -> f64 {
        if self.fps_den == 0 {
            0.0
        } else {
            self.fps_num as f64 / self.fps_den as f64
        }
    }

    /// Size as displayed (rotation applied).
    pub fn display_size(&self) -> (u32, u32) {
        if self.rotation == 90 || self.rotation == 270 {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

#[derive(Deserialize)]
struct ProbeOut {
    #[serde(default)]
    streams: Vec<ProbeStream>,
    format: Option<ProbeFormat>,
}

#[derive(Deserialize)]
struct ProbeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    color_transfer: Option<String>,
    color_primaries: Option<String>,
    pix_fmt: Option<String>,
    duration: Option<String>,
    #[serde(default)]
    tags: std::collections::HashMap<String, String>,
    #[serde(default)]
    side_data_list: Vec<serde_json::Value>,
    disposition: Option<std::collections::HashMap<String, i32>>,
}

#[derive(Deserialize)]
struct ProbeFormat {
    duration: Option<String>,
    size: Option<String>,
    #[serde(default)]
    tags: std::collections::HashMap<String, String>,
}

fn parse_rational(s: &str) -> Option<(u32, u32)> {
    let (n, d) = s.split_once('/')?;
    let n: u32 = n.trim().parse().ok()?;
    let d: u32 = d.trim().parse().ok()?;
    if n == 0 || d == 0 { None } else { Some((n, d)) }
}

/// Probe a video file with ffprobe.
pub fn probe(path: &Path) -> Result<VideoInfo> {
    if !path.is_file() {
        bail!("file not found: {}", path.display());
    }
    let out = command("ffprobe")
        .args(["-v", "error", "-print_format", "json", "-show_streams", "-show_format"])
        .arg(path)
        .output()
        .with_context(|| format!("could not run ffprobe ({})", tool_path("ffprobe").display()))?;
    if !out.status.success() {
        bail!(
            "ffprobe failed on {}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let p: ProbeOut = serde_json::from_slice(&out.stdout).context("parse ffprobe output")?;
    let video = p
        .streams
        .iter()
        .filter(|s| s.codec_type.as_deref() == Some("video"))
        // Skip cover art / thumbnails.
        .find(|s| {
            s.disposition
                .as_ref()
                .and_then(|d| d.get("attached_pic"))
                .copied()
                .unwrap_or(0)
                == 0
        })
        .ok_or_else(|| anyhow!("{} has no video stream", path.display()))?;
    let audio = p
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("audio"));

    let (fps_num, fps_den) = video
        .r_frame_rate
        .as_deref()
        .and_then(parse_rational)
        .filter(|(n, d)| (*n as f64 / *d as f64) < 241.0)
        .or_else(|| video.avg_frame_rate.as_deref().and_then(parse_rational))
        .unwrap_or((30, 1));

    let mut rotation = 0i32;
    let mut dolby_vision = false;
    for sd in &video.side_data_list {
        if let Some(r) = sd.get("rotation").and_then(|v| v.as_f64()) {
            rotation = r.round() as i32;
        }
        if sd
            .get("side_data_type")
            .and_then(|v| v.as_str())
            .is_some_and(|t| t.contains("DOVI"))
        {
            dolby_vision = true;
        }
    }
    if rotation == 0
        && let Some(r) = video.tags.get("rotate").and_then(|r| r.parse::<i32>().ok())
    {
        rotation = r;
    }
    let rotation = rotation.rem_euclid(360);

    let fmt = p.format.as_ref();
    let duration = fmt
        .and_then(|f| f.duration.as_deref())
        .or(video.duration.as_deref())
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.0);
    let tag = |k: &str| -> Option<String> {
        fmt.and_then(|f| f.tags.get(k).cloned())
            .or_else(|| video.tags.get(k).cloned())
    };
    let size_bytes = fmt
        .and_then(|f| f.size.as_deref())
        .and_then(|s| s.parse().ok())
        .or_else(|| std::fs::metadata(path).ok().map(|m| m.len()))
        .unwrap_or(0);

    Ok(VideoInfo {
        path: path.to_path_buf(),
        width: video.width.unwrap_or(0),
        height: video.height.unwrap_or(0),
        fps_num,
        fps_den,
        duration,
        codec: video.codec_name.clone().unwrap_or_default(),
        rotation,
        creation_time: tag("com.apple.quicktime.creationdate").or_else(|| tag("creation_time")),
        model: tag("com.apple.quicktime.model"),
        audio_codec: audio.and_then(|a| a.codec_name.clone()),
        size_bytes,
        color_transfer: video.color_transfer.clone().filter(|v| v != "unknown"),
        color_primaries: video.color_primaries.clone().filter(|v| v != "unknown"),
        pix_fmt: video.pix_fmt.clone(),
        dolby_vision,
        focal_35mm: tag("com.apple.quicktime.camera.focal_length.35mm_equivalent").and_then(|v| v.trim().parse().ok()),
    })
}

/// Run an ffmpeg command to completion, reporting progress (0..1) based on
/// `expected_secs` of output and honouring `cancel`.
///
/// Adds `-progress pipe:1 -nostats` automatically.
pub fn run_ffmpeg(
    args: &[std::ffi::OsString],
    expected_secs: f64,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(f64),
) -> Result<()> {
    let mut cmd = command("ffmpeg");
    cmd.args(["-hide_banner", "-y", "-progress", "pipe:1", "-nostats"]);
    cmd.args(args);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    log::info!("ffmpeg {:?}", args);
    let mut child: Child = cmd
        .spawn()
        .with_context(|| format!("could not start ffmpeg ({})", tool_path("ffmpeg").display()))?;

    // Drain stderr on a thread so the pipe never fills; keep the tail for errors.
    let stderr = child.stderr.take().expect("stderr piped");
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = BufReader::new(stderr).read_to_string(&mut s);
        s
    });

    let stdout = child.stdout.take().expect("stdout piped");
    let reader = BufReader::new(stdout);
    for line in reader.lines() {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("cancelled");
        }
        let Ok(line) = line else { break };
        if let Some(v) = line.strip_prefix("out_time_us=")
            && let Ok(us) = v.trim().parse::<f64>()
            && expected_secs > 0.0
        {
            on_progress((us / 1e6 / expected_secs).clamp(0.0, 1.0));
        }
    }
    let status = child.wait()?;
    let err = err_thread.join().unwrap_or_default();
    if cancel.load(Ordering::Relaxed) {
        bail!("cancelled");
    }
    if !status.success() {
        let tail: String = err
            .lines()
            .rev()
            .take(12)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        bail!("ffmpeg failed ({status}):\n{tail}");
    }
    on_progress(1.0);
    Ok(())
}

/// Decode a video to raw frames of `w`x`h` gray8 at `fps` frames/second,
/// calling `on_frame(index, pixels)` for each. Uses key-frame-only decoding
/// when `keyframes_only` (much faster; fine for ~1 fps proxies).
#[allow(clippy::too_many_arguments)]
pub fn decode_gray_proxy(
    path: &Path,
    start_secs: f64,
    duration_secs: Option<f64>,
    fps: f64,
    w: u32,
    h: u32,
    keyframes_only: bool,
    cancel: &AtomicBool,
    mut on_frame: impl FnMut(usize, &[u8]),
) -> Result<usize> {
    let mut cmd = command("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    if keyframes_only {
        cmd.args(["-skip_frame", "nokey"]);
    }
    if start_secs > 0.0 {
        cmd.args(["-ss", &format!("{start_secs:.3}")]);
    }
    cmd.arg("-i").arg(path);
    if let Some(d) = duration_secs {
        cmd.args(["-t", &format!("{d:.3}")]);
    }
    cmd.args([
        "-an",
        "-vf",
        &format!("fps={fps},scale={w}:{h}:flags=area,format=gray"),
        "-f",
        "rawvideo",
        "-",
    ]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().context("could not start ffmpeg for proxy decode")?;
    let stderr = child.stderr.take().expect("stderr piped");
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = BufReader::new(stderr).read_to_string(&mut s);
        s
    });
    let mut stdout = child.stdout.take().expect("stdout piped");
    let frame_len = (w * h) as usize;
    let mut buf = vec![0u8; frame_len];
    let mut n = 0usize;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("cancelled");
        }
        match stdout.read_exact(&mut buf) {
            Ok(()) => {
                on_frame(n, &buf);
                n += 1;
            }
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        }
    }
    let status = child.wait()?;
    let err = err_thread.join().unwrap_or_default();
    if !status.success() && n == 0 {
        bail!("proxy decode failed for {}: {}", path.display(), err.trim());
    }
    Ok(n)
}

/// Extract mono signed 16-bit PCM at `sample_rate` from `start` for up to
/// `max_secs` seconds (whole file when `None`).
pub fn extract_audio_pcm(
    path: &Path,
    sample_rate: u32,
    start: f64,
    max_secs: Option<f64>,
) -> Result<Vec<i16>> {
    let mut cmd = command("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    if start > 0.0 {
        cmd.args(["-ss", &format!("{start:.3}")]);
    }
    cmd.arg("-i").arg(path);
    if let Some(t) = max_secs {
        cmd.args(["-t", &format!("{t:.3}")]);
    }
    cmd.args(["-vn", "-ac", "1", "-ar", &sample_rate.to_string(), "-f", "s16le", "-"]);
    let out = cmd.output().context("could not run ffmpeg for audio extraction")?;
    if !out.status.success() {
        bail!(
            "audio extraction failed for {}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    let samples: Vec<i16> = out
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    if samples.is_empty() {
        bail!("{} has no audio", path.display());
    }
    Ok(samples)
}

/// Grab one frame at `secs` as an RGB image scaled to `width` (keeps aspect).
pub fn grab_frame(path: &Path, secs: f64, width: u32) -> Result<image::RgbImage> {
    let out = command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-ss", &format!("{:.3}", secs.max(0.0))])
        .arg("-i")
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={width}:-2"),
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "-",
        ])
        .output()
        .context("could not run ffmpeg to grab a frame")?;
    if !out.status.success() || out.stdout.is_empty() {
        bail!(
            "could not read a frame at {secs:.1}s from {}: {}",
            path.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(image::load_from_memory(&out.stdout)?.to_rgb8())
}

/// Available H.264 encoders on this machine, best first.
///
/// Each candidate is verified with a tiny test encode because ffmpeg lists
/// hardware encoders even when no matching GPU/driver is present.
pub fn available_h264_encoders() -> Vec<String> {
    let candidates: &[&str] = if cfg!(target_os = "macos") {
        &["h264_videotoolbox", "libx264"]
    } else {
        &["h264_nvenc", "h264_qsv", "h264_amf", "libx264"]
    };
    candidates
        .iter()
        .filter(|enc| test_encoder(enc))
        .map(|s| s.to_string())
        .collect()
}

/// Does this ffmpeg encoder work on this machine? Cached.
pub fn encoder_works(enc: &str) -> bool {
    static CACHE: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());
    if let Some((_, ok)) = CACHE.lock().unwrap().iter().find(|(e, _)| e == enc) {
        return *ok;
    }
    // Hardware encoders need a realistic size (NVENC rejects tiny frames).
    let ok = command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-f", "lavfi", "-i", "color=c=gray:size=1280x720:rate=30:duration=0.2", "-c:v", enc, "-f", "null", "-"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    CACHE.lock().unwrap().push((enc.to_string(), ok));
    ok
}

/// Hardware / software encoders tried for a codec, best first.
pub fn encoder_candidates(prefix: &str) -> Vec<String> {
    let fams: &[&str] = if cfg!(target_os = "macos") {
        &["videotoolbox"]
    } else {
        &["nvenc", "qsv", "amf"]
    };
    let mut v: Vec<String> = fams.iter().map(|f| format!("{prefix}_{f}")).collect();
    match prefix {
        "h264" => v.push("libx264".into()),
        "hevc" => v.push("libx265".into()),
        _ => {}
    }
    v
}

/// Which output codecs this machine can encode: (codec prefix, encoder, hardware).
/// AV1 is only offered with a hardware encoder (software AV1 is far too slow).
pub fn available_output_codecs() -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    for prefix in ["hevc", "h264", "av1"] {
        if let Some(e) = encoder_candidates(prefix).into_iter().find(|e| encoder_works(e)) {
            out.push((prefix.to_string(), e.clone(), !e.starts_with("lib")));
        }
    }
    out
}

/// ffmpeg arguments for a final-output re-encode (letterbox / frame rate)
/// with the same codec and quality value (0-100) as the render.
pub fn output_encoder_args(prefix: &str, q: u8) -> Vec<String> {
    let enc = encoder_candidates(prefix)
        .into_iter()
        .find(|e| encoder_works(e))
        .unwrap_or_else(|| "libx264".into());
    let cq = format!("{:.0}", 40.0 - q as f64 * 0.28);
    let mut v: Vec<String> = match enc.as_str() {
        e if e.ends_with("_nvenc") => ["-c:v", e, "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", &cq, "-b:v", "0", "-spatial-aq", "1"]
            .map(String::from)
            .to_vec(),
        e if e.ends_with("_qsv") => ["-c:v", e, "-global_quality", &cq].map(String::from).to_vec(),
        e if e.ends_with("_amf") => ["-c:v", e, "-rc", "cqp", "-qp_i", &cq, "-qp_p", &cq].map(String::from).to_vec(),
        e if e.ends_with("_videotoolbox") => {
            let vt = format!("{:.0}", 40.0 + q as f64 * 0.35);
            ["-c:v", e, "-q:v", &vt].map(String::from).to_vec()
        }
        e => ["-c:v", e, "-preset", "faster", "-crf", &cq].map(String::from).to_vec(),
    };
    if prefix == "hevc" {
        v.extend(["-tag:v", "hvc1"].map(String::from));
    }
    v.extend(
        ["-pix_fmt", "yuv420p", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-color_range", "tv"]
            .map(String::from),
    );
    v
}

fn test_encoder(enc: &str) -> bool {
    command("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=c=gray:size=256x144:rate=30:duration=0.2",
            "-c:v",
            enc,
            "-f",
            "null",
            "-",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Encoder arguments for a high-quality intermediate with the given encoder.
pub fn intermediate_encoder_args(enc: &str) -> Vec<String> {
    let v: Vec<&str> = match enc {
        "h264_nvenc" => vec!["-c:v", "h264_nvenc", "-preset", "p5", "-tune", "hq", "-rc", "vbr", "-cq", "18", "-b:v", "0", "-spatial-aq", "1"],
        "h264_qsv" => vec!["-c:v", "h264_qsv", "-global_quality", "17"],
        "h264_amf" => vec!["-c:v", "h264_amf", "-quality", "quality", "-rc", "cqp", "-qp_i", "16", "-qp_p", "18"],
        "h264_videotoolbox" => vec!["-c:v", "h264_videotoolbox", "-q:v", "80"],
        _ => vec!["-c:v", "libx264", "-preset", "faster", "-crf", "16"],
    };
    let mut out: Vec<String> = v.into_iter().map(String::from).collect();
    // SDR BT.709 limited range, tagged so every player shows it correctly.
    out.extend(
        [
            "-pix_fmt", "yuv420p", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709",
            "-color_range", "tv",
        ]
        .map(String::from),
    );
    // Some hardware encoders drop the primaries / transfer tags: stamp them
    // into the bitstream so players never guess.
    if enc.starts_with("h264") || enc == "libx264" {
        out.extend(
            ["-bsf:v", "h264_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0"]
                .map(String::from),
        );
    }
    out
}

/// Can this ffmpeg run libplacebo (GPU tone-mapping via Vulkan)? Checked once.
pub fn has_libplacebo() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        command("ffmpeg")
            .args([
                "-hide_banner", "-loglevel", "error", "-nostdin", "-init_hw_device", "vulkan", "-f", "lavfi", "-i",
                "testsrc2=size=256x144:duration=0.1,format=yuv420p10le,setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc",
                "-vf", "libplacebo=tonemapping=bt.2390:colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv:format=yuv420p",
                "-f", "null", "-",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// FFmpeg filter that converts HDR (HLG / PQ / Dolby Vision, BT.2020) to SDR
/// BT.709 with tone-mapping. `gpu` = libplacebo (BT.2390), otherwise the CPU
/// zscale + mobius chain.
pub fn hdr_to_sdr_filter(gpu: bool) -> &'static str {
    if gpu {
        "libplacebo=tonemapping=bt.2390:colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv:format=yuv420p"
    } else {
        "zscale=t=linear:npl=203,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=mobius:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p"
    }
}

/// Free bytes on the volume that holds `path` (best effort).
pub fn free_space_bytes(path: &Path) -> Option<u64> {
    let mut p = path.to_path_buf();
    while !p.exists() {
        if !p.pop() {
            return None;
        }
    }
    fs_free(&p)
}

#[cfg(windows)]
fn fs_free(p: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(
            dir: *const u16,
            avail: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let (mut a, mut t, mut f) = (0u64, 0u64, 0u64);
    // SAFETY: valid NUL-terminated wide string and out-pointers.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut a, &mut t, &mut f) };
    if ok != 0 { Some(a) } else { None }
}

#[cfg(not(windows))]
fn fs_free(p: &Path) -> Option<u64> {
    // `df -k <path>`: second line, 4th column = available KiB.
    let out = Command::new("df").arg("-k").arg(p).output().ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let line = s.lines().nth(1)?;
    let avail: u64 = line.split_whitespace().nth(3)?.parse().ok()?;
    Some(avail * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_parsing() {
        assert_eq!(parse_rational("30000/1001"), Some((30000, 1001)));
        assert_eq!(parse_rational("0/0"), None);
        assert_eq!(parse_rational("garbage"), None);
    }

    #[test]
    fn display_size_swaps_on_portrait_rotation() {
        let mut v = VideoInfo {
            path: "x".into(),
            width: 1920,
            height: 1080,
            fps_num: 30,
            fps_den: 1,
            duration: 1.0,
            codec: "h264".into(),
            rotation: 90,
            creation_time: None,
            model: None,
            audio_codec: None,
            size_bytes: 0,
            color_transfer: None,
            color_primaries: None,
            pix_fmt: None,
            dolby_vision: false,
            focal_35mm: None,
        };
        assert_eq!(v.display_size(), (1080, 1920));
        v.rotation = 180;
        assert_eq!(v.display_size(), (1920, 1080));
        assert!((v.fps() - 30.0).abs() < 1e-9);
    }
}
