//! Tone-map routes are validated by their *output*, not just by exit code.
//!
//! An Intel Arc laptop ran the libplacebo route without error but produced a
//! green/magenta picture (D3D11/QSV -> Vulkan hand-over). So once per
//! GPU/driver/FFmpeg each route tone-maps a small synthetic HDR clip and is
//! compared with the reference look (Windows libplacebo BT.2390, the same look
//! as `ci/hdr-reference.png`): mean CIE76 dE plus a colour-cast check (shift
//! of the mean a*/b*). After prepare, [`check_prepared`] compares a few
//! frames of the prepared file with the same frames tone-mapped by the LUT.

use crate::media::{self, ToneMap};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Size of the frames compared (RGB24).
pub const W: usize = 160;
pub const H: usize = 90;
/// Windows libplacebo BT.2390 output of [`SCENE`] (RGB24, W x H), made with
/// `pano tonemap-check --write-reference` on an NVIDIA GPU.
static REFERENCE: &[u8] = include_bytes!("../assets/tonemap_check_ref.rgb");
/// Pitch-like synthetic HDR (HLG, BT.2020) scene; same levels as the CI pipeline test.
const SCENE: &str = "testsrc2=size=480x270:rate=30:duration=0.4,eq=brightness=-0.1:saturation=0.6,\
colorchannelmixer=rr=0.75:gg=0.95:bb=0.65,format=yuv420p10le";
/// Bump when the scene, reference or scoring changes (invalidates caches).
const CHECK_VERSION: u32 = 2;

/// Largest mean dE vs the reference for a route to count as correct. zscale is a
/// different (darker) look by design, so it only has to be free of a cast.
pub fn max_de(route: ToneMap) -> f64 {
    if route == ToneMap::Zscale { 20.0 } else { 6.0 }
}
/// Largest shift of the mean a*/b* (a green/magenta or blue/yellow cast).
pub const MAX_CAST: f64 = 4.0;

/// Post-prepare: re-prepare when the prepared frames differ this much from the LUT.
pub const PREPARED_MAX_DE: f64 = 8.0;
pub const PREPARED_MAX_CAST: f64 = 6.0;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RouteScore {
    pub route: String,
    pub de: f64,
    pub cast: f64,
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Validation {
    /// GPU / driver / FFmpeg the scores belong to.
    pub key: String,
    pub scores: Vec<RouteScore>,
    #[serde(default)]
    pub cached: bool,
}

impl Validation {
    pub fn summary(&self) -> String {
        self.scores
            .iter()
            .map(|s| match &s.error {
                Some(e) => format!("{} FAILED ({e})", s.route),
                None => format!(
                    "{} {} (dE {:.2}, cast {:.2})",
                    s.route,
                    if s.ok { "ok" } else { "REJECTED" },
                    s.de,
                    s.cast
                ),
            })
            .collect::<Vec<_>>()
            .join("; ")
    }
}

// ------------------------------------------------------------------ colour maths

fn srgb_to_lab(r: u8, g: u8, b: u8) -> [f64; 3] {
    fn lin(c: u8) -> f64 {
        let c = c as f64 / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f64| {
        if t > 0.008856 {
            t.cbrt()
        } else {
            7.787 * t + 16.0 / 116.0
        }
    };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Mean dE (CIE76) and colour cast (distance between the mean a*/b*) of two RGB24
/// frames of the same size. A green/magenta corruption gives a large cast.
pub fn color_sanity(frame: &[u8], reference: &[u8]) -> (f64, f64) {
    assert_eq!(frame.len(), reference.len(), "frames differ in size");
    let n = (frame.len() / 3).max(1) as f64;
    let (mut de, mut da, mut db) = (0.0, 0.0, 0.0);
    for (p, q) in frame.chunks_exact(3).zip(reference.chunks_exact(3)) {
        let a = srgb_to_lab(p[0], p[1], p[2]);
        let b = srgb_to_lab(q[0], q[1], q[2]);
        de += ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        da += a[1] - b[1];
        db += a[2] - b[2];
    }
    (de / n, ((da / n).powi(2) + (db / n).powi(2)).sqrt())
}

// ------------------------------------------------------------------ ffmpeg helpers

/// Run ffmpeg, return stdout; fail on a non-zero exit or after `limit`.
fn ffmpeg_out(args: &[String], limit: Duration) -> Result<Vec<u8>> {
    let mut child = media::command("ffmpeg")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("start ffmpeg")?;
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = out.read_to_end(&mut v);
        v
    });
    let t_err = std::thread::spawn(move || {
        let mut v = String::new();
        let _ = err.read_to_string(&mut v);
        v
    });
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            bail!("no answer within {} s", limit.as_secs());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let stdout = t_out.join().unwrap_or_default();
    let stderr = t_err.join().unwrap_or_default();
    if !status.success() {
        let last = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("ffmpeg failed");
        bail!("{}", last.trim());
    }
    Ok(stdout)
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn work_dir() -> PathBuf {
    let d = std::env::temp_dir().join("panorama-studio");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Small HEVC 10-bit HLG clip of [`SCENE`], so the check goes through the same
/// hardware decode -> tone-map path as a real phone video. None = no libx265
/// (then the scene is fed straight from lavfi).
fn test_clip() -> Option<PathBuf> {
    let p = work_dir().join(format!("tonemap_check_v{CHECK_VERSION}.mp4"));
    if p.is_file() {
        return Some(p);
    }
    let tmp = p.with_extension("tmp.mp4");
    let mut a = s(&[
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-y",
        "-f",
        "lavfi",
        "-i",
        SCENE,
    ]);
    a.extend(s(&[
        "-c:v",
        "libx265",
        "-crf",
        "4",
        "-tag:v",
        "hvc1",
        "-x265-params",
        "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:range=limited",
        "-color_primaries",
        "bt2020",
        "-color_trc",
        "arib-std-b67",
        "-colorspace",
        "bt2020nc",
        "-color_range",
        "tv",
    ]));
    a.push(tmp.display().to_string());
    ffmpeg_out(&a, Duration::from_secs(60)).ok()?;
    std::fs::rename(&tmp, &p).ok()?;
    Some(p)
}

/// Tone-map the test clip's first frame with `route`, downscaled to W x H RGB24.
pub fn render_route(route: ToneMap) -> Result<Vec<u8>> {
    let clip = test_clip();
    // The LUT route measures the content peak like libplacebo's peak detection does.
    let peak = match (&clip, route) {
        (Some(c), ToneMap::Lut3d) => media::hdr_peak(c, 0.4),
        _ => 1.0,
    };
    let tonemap = media::hdr_to_sdr_filter_for(route, Some("arib-std-b67"), peak)?;
    let mut a = s(&["-hide_banner", "-loglevel", "error", "-nostdin"]);
    if route.uses_vulkan() {
        a.extend(s(&["-init_hw_device", "vulkan"]));
    }
    match clip {
        Some(clip) => {
            a.extend(s(&["-hwaccel", route.hwaccel(), "-i"]));
            a.push(clip.display().to_string());
        }
        None => {
            a.extend(s(&["-f", "lavfi", "-i"]));
            a.push(format!(
                "{SCENE},setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc:range=tv"
            ));
        }
    }
    a.push("-vf".into());
    a.push(format!(
        "{tonemap},scale={W}:{H}:flags=bicubic,format=rgb24"
    ));
    a.extend(s(&["-frames:v", "1", "-f", "rawvideo", "-"]));
    let out = ffmpeg_out(&a, Duration::from_secs(90))?;
    if out.len() != W * H * 3 {
        bail!("got {} bytes instead of one {W}x{H} frame", out.len());
    }
    Ok(out)
}

/// Score one route against the reference.
pub fn score_route(route: ToneMap) -> RouteScore {
    let filters = media::ffmpeg_filters();
    if let Some(f) = route.filters().iter().find(|f| !filters.contains(**f)) {
        return RouteScore {
            route: route.id().into(),
            de: f64::NAN,
            cast: f64::NAN,
            ok: false,
            error: Some(format!("no {f} filter")),
        };
    }
    match render_route(route) {
        Ok(frame) => {
            let (de, cast) = color_sanity(&frame, REFERENCE);
            let ok = de <= max_de(route) && cast <= MAX_CAST;
            RouteScore {
                route: route.id().into(),
                de,
                cast,
                ok,
                error: None,
            }
        }
        Err(e) => RouteScore {
            route: route.id().into(),
            de: f64::NAN,
            cast: f64::NAN,
            ok: false,
            error: Some(e.to_string()),
        },
    }
}

// ------------------------------------------------------------------ GPU / driver

/// GPU name(s) and driver version(s), for diagnostics and the cache key.
pub fn gpu_info() -> String {
    static G: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    G.get_or_init(|| {
        #[cfg(windows)]
        {
            let out = media::command("powershell")
                .args([
                    "-NoProfile", "-NonInteractive", "-Command",
                    "Get-CimInstance Win32_VideoController | ForEach-Object { \"$($_.Name) (driver $($_.DriverVersion))\" }",
                ])
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output();
            if let Ok(o) = out {
                let t = String::from_utf8_lossy(&o.stdout).lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ");
                if !t.is_empty() {
                    return t;
                }
            }
        }
        // Elsewhere: the Vulkan device FFmpeg picks (if any) is what matters.
        let out = media::command("ffmpeg")
            .args(["-hide_banner", "-v", "verbose", "-nostdin", "-init_hw_device", "vulkan", "-f", "lavfi", "-i", "nullsrc=s=16x16", "-frames:v", "1", "-f", "null", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .output();
        out.ok()
            .and_then(|o| {
                String::from_utf8_lossy(&o.stderr)
                    .lines()
                    .find_map(|l| l.split_once("selected: ").map(|(_, d)| d.trim().to_string()))
            })
            .unwrap_or_else(|| format!("{} (no Vulkan device)", std::env::consts::OS))
    })
    .clone()
}

fn ffmpeg_version() -> String {
    media::command("ffmpeg")
        .arg("-version")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

// ------------------------------------------------------------------ cached validation

/// Score every candidate route (cached per GPU/driver/FFmpeg on disk, once per run in memory).
pub fn validated() -> &'static Validation {
    static V: std::sync::OnceLock<Validation> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        let key = format!(
            "v{CHECK_VERSION} | {} | {} | {}",
            gpu_info(),
            ffmpeg_version(),
            crate::VERSION
        );
        let cache = work_dir().join("tonemap_validation.json");
        if let Ok(t) = std::fs::read_to_string(&cache)
            && let Ok(mut v) = serde_json::from_str::<Validation>(&t)
            && v.key == key
        {
            v.cached = true;
            log::info!("HDR tone-map validation (cached): {}", v.summary());
            return v;
        }
        let v = Validation {
            key,
            scores: media::tonemap_candidates()
                .iter()
                .map(|r| score_route(*r))
                .collect(),
            cached: false,
        };
        log::info!("HDR tone-map validation on {}: {}", gpu_info(), v.summary());
        if let Ok(t) = serde_json::to_string_pretty(&v) {
            let _ = std::fs::write(&cache, t);
        }
        v
    })
}

/// Score of a route in the current validation (for logs).
pub fn score_of(route: ToneMap) -> Option<&'static RouteScore> {
    validated().scores.iter().find(|s| s.route == route.id())
}

// ------------------------------------------------------------------ post-prepare check

/// Frames of `path` at `times`, after `vf`, downscaled to W x H RGB24.
fn grab(path: &Path, times: &[f64], pre: &[String], vf: &str) -> Result<Vec<Vec<u8>>> {
    let mut frames = Vec::new();
    for t in times {
        let mut a = s(&["-hide_banner", "-loglevel", "error", "-nostdin"]);
        a.extend(pre.iter().cloned());
        a.extend(s(&["-ss", &format!("{t:.3}"), "-i"]));
        a.push(path.display().to_string());
        a.push("-vf".into());
        a.push(if vf.is_empty() {
            format!("scale={W}:{H}:flags=bicubic,format=rgb24")
        } else {
            format!("{vf},scale={W}:{H}:flags=bicubic,format=rgb24")
        });
        a.extend(s(&["-frames:v", "1", "-f", "rawvideo", "-"]));
        let f = ffmpeg_out(&a, Duration::from_secs(120))?;
        if f.len() != W * H * 3 {
            bail!("could not read a frame at {t:.1} s of {}", path.display());
        }
        frames.push(f);
    }
    Ok(frames)
}

/// Compare 3 frames of a prepared file with the same frames of the HDR `source`
/// tone-mapped by the LUT route (software decode, same scale/crop). Returns the
/// worst (dE, cast).
pub fn check_prepared(
    prepared: &Path,
    source: &Path,
    src_duration: f64,
    trc: Option<&str>,
    width: u32,
    height: u32,
) -> Result<(f64, f64)> {
    let peak = media::hdr_peak(source, src_duration);
    let lut = media::hdr_to_sdr_filter_for(ToneMap::Lut3d, trc, peak)?;
    let times: Vec<f64> = [0.25, 0.5, 0.75]
        .iter()
        .map(|f| (src_duration * f).max(0.0))
        .collect();
    let mine = grab(prepared, &times, &[], "")?;
    let refs = grab(
        source,
        &times,
        &s(&["-hwaccel", "none"]),
        &format!(
            "{lut},scale={width}:{height}:force_original_aspect_ratio=increase:flags=lanczos,crop={width}:{height}"
        ),
    )?;
    let mut worst = (0.0f64, 0.0f64);
    for (m, r) in mine.iter().zip(&refs) {
        let (de, cast) = color_sanity(m, r);
        worst = (worst.0.max(de), worst.1.max(cast));
    }
    Ok(worst)
}

pub fn prepared_ok(de: f64, cast: f64) -> bool {
    de <= PREPARED_MAX_DE && cast <= PREPARED_MAX_CAST
}

/// For `pano tonemap-check --write-reference`.
pub fn write_reference(route: ToneMap, out: &Path) -> Result<()> {
    std::fs::write(out, render_route(route)?)?;
    Ok(())
}

/// A green/magenta corruption of an RGB24 frame like the Intel Arc one
/// (chroma planes swapped and pushed off-centre), for tests.
pub fn corrupt_green_magenta(frame: &[u8]) -> Vec<u8> {
    frame
        .chunks_exact(3)
        .flat_map(|p| {
            let (r, g, b) = (p[0] as f64, p[1] as f64, p[2] as f64);
            let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let (cb, cr) = ((b - y) / 1.8556, (r - y) / 1.5748);
            // swap Cb/Cr and add a green offset
            let (cb, cr) = (cr - 25.0, cb - 25.0);
            let r2 = y + 1.5748 * cr;
            let b2 = y + 1.8556 * cb;
            let g2 = (y - 0.2126 * r2 - 0.0722 * b2) / 0.7152;
            [r2, g2, b2].map(|v| v.round().clamp(0.0, 255.0) as u8)
        })
        .collect()
}

pub fn reference() -> &'static [u8] {
    REFERENCE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_passes_itself() {
        let (de, cast) = color_sanity(REFERENCE, REFERENCE);
        assert!(de < 1e-9 && cast < 1e-9);
    }

    #[test]
    fn catches_green_magenta_corruption() {
        let bad = corrupt_green_magenta(REFERENCE);
        let (de, cast) = color_sanity(&bad, REFERENCE);
        assert!(
            cast > MAX_CAST && cast > PREPARED_MAX_CAST,
            "cast {cast:.2} not caught"
        );
        assert!(!prepared_ok(de, cast));
    }

    #[test]
    fn small_differences_pass() {
        // +-2 code values of noise and a 2 % brightness change: still fine.
        let near: Vec<u8> = REFERENCE
            .iter()
            .enumerate()
            .map(|(i, v)| {
                ((*v as f64 * 1.02) + if i % 2 == 0 { 2.0 } else { -2.0 })
                    .round()
                    .clamp(0.0, 255.0) as u8
            })
            .collect();
        let (de, cast) = color_sanity(&near, REFERENCE);
        assert!(
            de < max_de(ToneMap::Libplacebo) && cast < MAX_CAST,
            "dE {de:.2} cast {cast:.2}"
        );
        assert!(prepared_ok(de, cast));
    }

    /// Forces each route through real ffmpeg (skips when ffmpeg is not on PATH).
    #[test]
    fn each_route_scored_and_corruption_rejected() {
        if media::command("ffmpeg")
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            eprintln!("no ffmpeg; skipped");
            return;
        }
        for r in media::tonemap_candidates() {
            let sc = score_route(*r);
            eprintln!("{:?}", sc);
            if let Ok(frame) = render_route(*r) {
                let (_, cast) = color_sanity(&corrupt_green_magenta(&frame), REFERENCE);
                assert!(
                    cast > MAX_CAST,
                    "{}: corrupted output not caught (cast {cast:.2})",
                    r.id()
                );
            }
        }
        // The LUT route needs only built-in filters: it must always validate.
        assert!(
            score_route(ToneMap::Lut3d).ok,
            "LUT route failed validation"
        );
    }
}
