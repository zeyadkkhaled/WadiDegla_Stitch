//! Broadcast (AI camera) diagnostics: per-frame statistics from reco's
//! pipeline-event log, and a debug overlay video (full panorama with
//! detections, panner target and the virtual-camera rectangle, side by side
//! with the broadcast output).

use std::io::{BufRead, Write};
use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result, anyhow};
use reco_core::calibration::MatchCalibration;
use reco_io::ffmpeg::decoder::VideoDecoder;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::preview::{Pose, PreviewSession};
use crate::sync::Timeline;
use crate::view::FullPitchView;

/// What the AI camera should follow.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Follow {
    /// Mostly the ball when it is detected.
    Ball,
    /// Ball and players mixed.
    #[default]
    Balanced,
    /// The main group of players.
    Players,
}

/// How fast the AI camera may move.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    /// Slow, smooth moves.
    Calm,
    /// Default.
    #[default]
    Normal,
    /// Catches fast breaks quickly.
    Fast,
    /// reco's own defaults (what v0.1.x used) - for comparison.
    RecoDefault,
}

/// Broadcast options chosen in the app.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub struct BroadcastOptions {
    /// What to follow.
    #[serde(default)]
    pub follow: Follow,
    /// Camera speed.
    #[serde(default)]
    pub speed: Speed,
    /// Narrowest vertical FOV (degrees); `None` = 1/3 of the pitch.
    #[serde(default)]
    pub min_fov: Option<f32>,
}

/// reco field-panner settings for our footage: phones at the railing near
/// the halfway line, players small and far away.
pub fn panner_config(o: &BroadcastOptions, pitch_span_rad: Option<f32>, aspect: f32) -> reco_autocam::panners::FieldPannerConfig {
    let mut c = reco_autocam::panners::FieldPannerConfig::default();
    if o.speed == Speed::RecoDefault {
        c.ball_weight = 0.20;
        return c;
    }
    c.ball_weight = match o.follow {
        Follow::Ball => 0.8,
        Follow::Balanced => 0.4,
        Follow::Players => 0.0,
    };
    let (vmax, alpha, dead, vel_alpha) = match o.speed {
        Speed::Calm => (0.18, 0.010, 0.16, 0.05),
        Speed::Normal => (0.32, 0.018, 0.10, 0.08),
        Speed::Fast => (0.55, 0.035, 0.05, 0.14),
        Speed::RecoDefault => unreachable!(),
    };
    c.max_velocity_rad_per_sec = vmax;
    c.cluster_alpha = alpha;
    c.dead_zone_rad = dead;
    c.velocity_alpha = vel_alpha;
    // Never narrower than about a third of the pitch.
    let tight = o.min_fov.unwrap_or_else(|| {
        let span = pitch_span_rad.unwrap_or(2.4);
        2.0 * ((span / 6.0).tan() / aspect).atan().to_degrees()
    });
    c.fov_tight = tight.clamp(18.0, 40.0);
    c.fov_wide = c.fov_wide.max(c.fov_tight + 10.0);
    c.fov_default = (c.fov_tight + c.fov_wide) * 0.5;
    c
}

/// Facts about the AI setup, for the export log and diagnostics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiDiagnostics {
    /// Model file.
    pub model: String,
    /// Model size (bytes).
    pub model_bytes: u64,
    /// SHA-256 of the model.
    pub model_sha256: String,
    /// Execution providers that initialised, best first.
    pub providers: Vec<String>,
    /// Errors from providers that failed.
    pub provider_errors: Vec<String>,
    /// ONNX Runtime library in use (load-dynamic builds).
    pub ort_library: Option<String>,
}

impl AiDiagnostics {
    /// True when detection runs on the graphics card.
    pub fn gpu(&self) -> bool {
        self.providers.iter().any(|p| p != "CPU")
    }
}

/// Collect [`AiDiagnostics`] for a model.
pub fn ai_diagnostics(model: &Path) -> AiDiagnostics {
    use sha2::Digest;
    let bytes = std::fs::read(model).unwrap_or_default();
    let sha = format!("{:x}", sha2::Sha256::digest(&bytes));
    #[cfg(feature = "ort")]
    #[allow(unused_mut)]
    let (mut providers, mut provider_errors) = {
        let p = reco_detect::probe_execution_providers();
        (p.providers, p.errors)
    };
    // Apple-chip Macs: Core ML must give the same detections as the CPU on a
    // test input; otherwise (or on any error) Broadcast falls back to the CPU.
    #[cfg(all(feature = "ort", target_os = "macos"))]
    if providers.iter().any(|p| p == "CoreML") {
        static CHECK: std::sync::OnceLock<Result<CoremlCheck, String>> = std::sync::OnceLock::new();
        let r = CHECK.get_or_init(|| compare_coreml_cpu(model, &[synthetic_input]).map_err(|e| format!("{e:#}")));
        match r {
            Ok(c) if c.ok => log::info!(
                "AI: Core ML check passed ({} vs {} detections, max box diff {:.2} px, conf diff {:.3}; Core ML {:.1} ms, CPU {:.1} ms)",
                c.dets_accel, c.dets_cpu, c.max_box_px, c.max_conf, c.accel_ms, c.cpu_ms
            ),
            other => {
                let why = match other {
                    Ok(c) => format!("results differ from the CPU (box {:.2} px, conf {:.3})", c.max_box_px, c.max_conf),
                    Err(e) => e.clone(),
                };
                log::warn!("AI: Core ML check failed ({why}); Broadcast uses the CPU");
                // SAFETY: set once, before Broadcast sessions are created.
                unsafe { std::env::set_var("RECO_DISABLE_COREML", "1") };
                providers.retain(|p| p != "CoreML");
                provider_errors.push(format!("CoreML: {why}"));
            }
        }
    }
    #[cfg(not(feature = "ort"))]
    let (providers, provider_errors): (Vec<String>, Vec<String>) = (Vec::new(), vec!["built without ONNX Runtime".into()]);
    AiDiagnostics {
        model: model.display().to_string(),
        model_bytes: bytes.len() as u64,
        model_sha256: sha,
        providers,
        provider_errors,
        ort_library: std::env::var("ORT_DYLIB_PATH").ok(),
    }
}

/// The provider Broadcast's AI runs on ("CoreML", "DirectML", ... or "CPU").
pub fn ai_provider(d: &AiDiagnostics) -> &str {
    d.providers.iter().find(|p| *p != "CPU").map(String::as_str).unwrap_or("CPU")
}

/// Core ML (or the platform accelerator) vs the CPU on the same inputs.
#[derive(Debug, Clone, Serialize)]
pub struct CoremlCheck {
    /// Same detections (confidence > 0.25) within tolerance.
    pub ok: bool,
    pub dets_accel: usize,
    pub dets_cpu: usize,
    /// Largest box-corner difference between matched detections (model pixels).
    pub max_box_px: f32,
    /// Largest confidence difference between matched detections.
    pub max_conf: f32,
    /// Mean time per inference (after the first, which may compile the model).
    pub accel_ms: f64,
    pub cpu_ms: f64,
    pub input_size: u32,
}

/// Deterministic test input (gradients + blobs), CHW 0..1, for `size` x `size`.
pub fn synthetic_input(size: u32) -> Vec<f32> {
    let s = size as usize;
    let mut v = vec![0f32; 3 * s * s];
    for y in 0..s {
        for x in 0..s {
            let (fx, fy) = (x as f32 / s as f32, y as f32 / s as f32);
            let blob = |cx: f32, cy: f32, r: f32| (((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() < r) as u8 as f32;
            let g = 0.35 + 0.25 * fy + 0.6 * blob(0.3, 0.6, 0.02) + 0.5 * blob(0.7, 0.4, 0.05);
            v[y * s + x] = (0.2 + 0.3 * fx).min(1.0) * g.min(1.0);
            v[s * s + y * s + x] = g.min(1.0);
            v[2 * s * s + y * s + x] = (0.15 + 0.2 * (1.0 - fx)) * g.min(1.0);
        }
    }
    v
}

/// Run the model with the platform's accelerated session (Core ML on Apple-chip
/// Macs, via reco's session builder) and with a plain CPU session on the same
/// inputs (`make_input(size)` per input), and compare the detections.
#[cfg(feature = "ort")]
pub fn compare_coreml_cpu(model: &Path, inputs: &[fn(u32) -> Vec<f32>]) -> anyhow::Result<CoremlCheck> {
    compare_inputs(model, |size| inputs.iter().map(|f| f(size)).collect())
}

/// Like [`compare_coreml_cpu`], with prepared inputs (CHW 0..1 per frame).
#[cfg(feature = "ort")]
pub fn compare_inputs(model: &Path, make: impl Fn(u32) -> Vec<Vec<f32>>) -> anyhow::Result<CoremlCheck> {
    // Same session setup as Broadcast (split backbone on Core ML + CPU head on Apple-chip Macs).
    let (mut accel, mut head, size, _) =
        reco_detect::ort_session::create_ort_session_split(model, Vec::new()).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut cpu = ort::session::Session::builder()
        .and_then(|b| b.with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level3).map_err(Into::into))
        .and_then(|mut b| b.commit_from_file(model).map_err(Into::into))
        .map_err(|e: ort::Error| anyhow::anyhow!("CPU session: {e}"))?;
    let frames = make(size);
    let s = size as usize;
    let run = |sess: &mut ort::session::Session, head: Option<&mut ort::session::Session>, data: &[f32]| -> anyhow::Result<(Vec<f32>, usize)> {
        let t = ort::value::TensorRef::from_array_view(([1, 3, s, s], data)).map_err(|e| anyhow::anyhow!("tensor: {e}"))?;
        let (_, shape, out) = reco_detect::ort_session::run_yolo(sess, head, t).map_err(|e| anyhow::anyhow!("run: {e}"))?;
        let cols = *shape.last().context("empty output shape")? as usize;
        if out.iter().any(|v| !v.is_finite()) {
            anyhow::bail!("output has NaN/inf");
        }
        Ok((out, cols))
    };
    let (mut t_acc, mut t_cpu, mut n_t) = (0.0, 0.0, 0usize);
    let mut c = CoremlCheck { ok: true, dets_accel: 0, dets_cpu: 0, max_box_px: 0.0, max_conf: 0.0, accel_ms: 0.0, cpu_ms: 0.0, input_size: size };
    // First run per session warms up (Core ML compiles the model).
    if let Some(f) = frames.first() {
        run(&mut accel, head.as_mut(), f)?;
        run(&mut cpu, None, f)?;
    }
    for f in &frames {
        let t0 = std::time::Instant::now();
        let (a, cols) = run(&mut accel, head.as_mut(), f)?;
        let t1 = std::time::Instant::now();
        let (b, cols_b) = run(&mut cpu, None, f)?;
        t_acc += (t1 - t0).as_secs_f64();
        t_cpu += t1.elapsed().as_secs_f64();
        n_t += 1;
        if cols != cols_b || a.len() != b.len() {
            anyhow::bail!("output shapes differ");
        }
        if cols != 6 {
            // Not the end-to-end [1,N,6] layout: compare raw outputs.
            let scale = b.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
            let d = a.iter().zip(&b).fold(0f32, |m, (x, y)| m.max((x - y).abs())) / scale;
            c.max_conf = c.max_conf.max(d);
            c.ok &= d < 0.05;
            continue;
        }
        let dets = |v: &[f32]| v.chunks_exact(6).filter(|r| r[4] > 0.25).map(|r| r.to_vec()).collect::<Vec<_>>();
        let (da, db) = (dets(&a), dets(&b));
        c.dets_accel += da.len();
        c.dets_cpu += db.len();
        // Every CPU detection must have a Core ML match (same class, IoU >= 0.8), allowing
        // borderline ones (conf near the threshold) to be missing on either side.
        let iou = |p: &[f32], q: &[f32]| {
            let ix = (p[2].min(q[2]) - p[0].max(q[0])).max(0.0);
            let iy = (p[3].min(q[3]) - p[1].max(q[1])).max(0.0);
            let inter = ix * iy;
            let area = |r: &[f32]| (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0);
            inter / (area(p) + area(q) - inter).max(1e-6)
        };
        for (x, y) in [(&db, &da), (&da, &db)] {
            for p in x.iter() {
                match y.iter().filter(|q| q[5] == p[5]).max_by(|q, r| iou(p, q).total_cmp(&iou(p, r))) {
                    Some(q) if iou(p, q) >= 0.8 => {
                        let box_d = (0..4).map(|i| (p[i] - q[i]).abs()).fold(0f32, f32::max);
                        c.max_box_px = c.max_box_px.max(box_d);
                        c.max_conf = c.max_conf.max((p[4] - q[4]).abs());
                    }
                    _ if p[4] < 0.35 => {} // borderline
                    _ => c.ok = false,
                }
            }
        }
        c.ok &= c.max_conf <= 0.1;
    }
    if n_t > 0 {
        c.accel_ms = t_acc / n_t as f64 * 1000.0;
        c.cpu_ms = t_cpu / n_t as f64 * 1000.0;
    }
    Ok(c)
}

/// Ball class in the COCO-trained YOLO model reco ships.
const BALL: u64 = 32;

/// Summary of a broadcast export.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BroadcastStats {
    /// Frames with a presented pose.
    pub frames: u64,
    /// Frames where a target existed (ball or players tracked).
    pub target_frames: u64,
    /// ... of which the target was inside the output frame.
    pub target_in_frame: u64,
    /// `target_in_frame / target_frames` in percent.
    pub in_frame_pct: f64,
    /// Frames with a tracked ball.
    pub ball_frames: u64,
    /// Ball inside the output frame (of `ball_frames`).
    pub ball_in_frame: u64,
    /// Frames on which detection ran.
    pub detect_frames: u64,
    /// Mean raw detections per detection frame.
    pub mean_detections: f64,
    /// Mean tracked players per frame.
    pub mean_players: f64,
    /// Yaw range covered by the camera (degrees).
    pub yaw_span_deg: f64,
    /// Mean / max camera speed (degrees per second of video).
    pub mean_speed_deg_s: f64,
    /// See `mean_speed_deg_s`.
    pub max_speed_deg_s: f64,
    /// Field-of-view range used (degrees).
    pub fov_min: f64,
    /// See `fov_min`.
    pub fov_max: f64,
}

#[derive(Default, Clone)]
struct FrameRec {
    pose: Option<(f32, f32, f32)>,
    ball: Option<(f32, f32)>,
    players: Vec<(f32, f32)>,
    target: Option<(f32, f32)>,
    raw: Vec<(f32, f32, u64)>,
}

fn f(v: &Value, k: &str) -> Option<f32> {
    v.get(k).and_then(|x| x.as_f64()).map(|x| x as f32)
}

fn read_events(path: &Path, default_fov: f32) -> Result<Vec<FrameRec>> {
    let file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut frames: Vec<FrameRec> = Vec::new();
    for line in std::io::BufReader::new(file).lines() {
        let Ok(v) = serde_json::from_str::<Value>(&line?) else { continue };
        let Some(i) = v.get("frame_index").and_then(|x| x.as_u64()) else { continue };
        let i = i as usize;
        if frames.len() <= i {
            frames.resize(i + 1, FrameRec::default());
        }
        let r = &mut frames[i];
        match v.get("kind").and_then(|k| k.as_str()) {
            Some("pose_presented") => {
                if let Some(p) = v.get("pose") {
                    r.pose = Some((
                        f(p, "yaw").unwrap_or(0.0),
                        f(p, "pitch").unwrap_or(0.0),
                        f(p, "fov_degrees").unwrap_or(default_fov),
                    ));
                }
            }
            Some("world_state") => {
                r.ball = v.get("ball").filter(|b| !b.is_null()).map(|b| (f(b, "yaw").unwrap_or(0.0), f(b, "pitch").unwrap_or(0.0)));
                r.players = v
                    .get("players")
                    .and_then(|p| p.as_array())
                    .map(|a| a.iter().map(|p| (f(p, "yaw").unwrap_or(0.0), f(p, "pitch").unwrap_or(0.0))).collect())
                    .unwrap_or_default();
            }
            Some("panner_debug") => {
                if let (Some(y), Some(p)) = (f(&v, "target_yaw"), f(&v, "target_pitch")) {
                    r.target = Some((y, p));
                }
            }
            Some("detections_raw") => {
                r.raw = v
                    .get("detections")
                    .and_then(|d| d.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|d| {
                                let pos = d.get("position")?;
                                Some((f(pos, "yaw")?, f(pos, "pitch")?, d.get("class_id")?.as_u64()?))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
            }
            _ => {}
        }
    }
    Ok(frames)
}

/// Is (yaw, pitch) inside a perspective view with this pose and aspect?
pub fn in_view(pose: (f32, f32, f32), p: (f32, f32), aspect: f32) -> bool {
    let half_v = (pose.2.to_radians() * 0.5).tan();
    let half_h = (aspect * half_v).atan();
    let dy = p.0 - pose.0;
    let dp = p.1 - pose.1;
    dy.abs() <= half_h && dp.tan().abs() <= half_v
}

/// Statistics for a broadcast export from its event log.
pub fn analyse(events: &Path, aspect: f32, fps: f64, default_fov: f32) -> Result<BroadcastStats> {
    let frames = read_events(events, default_fov)?;
    let mut s = BroadcastStats {
        fov_min: f64::MAX,
        ..Default::default()
    };
    let (mut ymin, mut ymax) = (f32::MAX, f32::MIN);
    let mut prev: Option<f32> = None;
    let (mut speed_sum, mut speed_n) = (0f64, 0u64);
    let (mut det_sum, mut players_sum) = (0f64, 0f64);
    for r in &frames {
        let Some(pose) = r.pose else { continue };
        s.frames += 1;
        players_sum += r.players.len() as f64;
        if !r.raw.is_empty() {
            s.detect_frames += 1;
            det_sum += r.raw.len() as f64;
        }
        let target = r.ball.or_else(|| {
            (!r.players.is_empty()).then(|| {
                let n = r.players.len() as f32;
                (
                    r.players.iter().map(|p| p.0).sum::<f32>() / n,
                    r.players.iter().map(|p| p.1).sum::<f32>() / n,
                )
            })
        });
        if let Some(t) = target {
            s.target_frames += 1;
            if in_view(pose, t, aspect) {
                s.target_in_frame += 1;
            }
        }
        if let Some(b) = r.ball {
            s.ball_frames += 1;
            if in_view(pose, b, aspect) {
                s.ball_in_frame += 1;
            }
        }
        ymin = ymin.min(pose.0);
        ymax = ymax.max(pose.0);
        s.fov_min = s.fov_min.min(pose.2 as f64);
        s.fov_max = s.fov_max.max(pose.2 as f64);
        if let Some(py) = prev {
            let sp = ((pose.0 - py).abs() as f64).to_degrees() * fps;
            speed_sum += sp;
            speed_n += 1;
            s.max_speed_deg_s = s.max_speed_deg_s.max(sp);
        }
        prev = Some(pose.0);
    }
    if s.frames == 0 {
        return Err(anyhow!("no camera poses in the event log - the AI camera did not run"));
    }
    s.in_frame_pct = if s.target_frames > 0 { 100.0 * s.target_in_frame as f64 / s.target_frames as f64 } else { 0.0 };
    s.mean_detections = if s.detect_frames > 0 { det_sum / s.detect_frames as f64 } else { 0.0 };
    s.mean_players = players_sum / s.frames as f64;
    s.yaw_span_deg = ((ymax - ymin) as f64).to_degrees();
    s.mean_speed_deg_s = if speed_n > 0 { speed_sum / speed_n as f64 } else { 0.0 };
    if s.fov_min == f64::MAX {
        s.fov_min = 0.0;
    }
    Ok(s)
}

// ---------------------------------------------------------------- overlay

struct Canvas {
    w: u32,
    h: u32,
    px: Vec<u8>, // RGB
}

impl Canvas {
    fn put(&mut self, x: i64, y: i64, c: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h {
            let i = ((y as u32 * self.w + x as u32) * 3) as usize;
            self.px[i..i + 3].copy_from_slice(&c);
        }
    }
    fn dot(&mut self, x: f32, y: f32, r: i64, c: [u8; 3]) {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    self.put(x as i64 + dx, y as i64 + dy, c);
                }
            }
        }
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), c: [u8; 3]) {
        let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()) as usize).max(1);
        for k in 0..=n {
            let t = k as f32 / n as f32;
            let (x, y) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            self.put(x as i64, y as i64, c);
            self.put(x as i64 + 1, y as i64, c);
            self.put(x as i64, y as i64 + 1, c);
        }
    }
}

/// Map a panorama direction to pixel coordinates of a curved full view.
fn to_px(v: &FullPitchView, w: u32, h: u32, yaw: f32, pitch: f32) -> (f32, f32) {
    let tan_v = (v.fov.to_radians() * 0.5).tan();
    let half_h = v.aspect * tan_v;
    // reco: positive yaw turns left.
    let x = w as f32 * 0.5 * (1.0 - (yaw - v.yaw) / half_h);
    let y = h as f32 * 0.5 * (1.0 - (pitch.tan() - v.pitch.tan()) / tan_v);
    (x, y)
}

/// Render a debug overlay clip: top = full curved panorama with tracked
/// players (white), ball (yellow), raw detections (grey), panner target (red)
/// and the virtual camera (green); bottom = the broadcast output.
#[allow(clippy::too_many_arguments)]
pub fn render_overlay(
    events: &Path,
    left: &Path,
    right: &Path,
    cal: &MatchCalibration,
    tl: &Timeline,
    full: &FullPitchView,
    segment_start: f64,
    secs: f64,
    broadcast: &Path,
    broadcast_aspect: f32,
    out: &Path,
) -> Result<()> {
    let frames = read_events(events, 40.0)?;
    let (tw, th) = (1920u32, ((1920.0 / full.aspect).round() as u32) & !1);
    let (bw, bh) = (960u32, 540u32);
    let (cw, ch) = (tw, th + bh);
    let mut sess = PreviewSession::open(left, right, *tl, Some(cal), tw, th)?;
    sess.seek(segment_start)?;
    let mut bd = VideoDecoder::open(broadcast).map_err(|e| anyhow!("{e}"))?;
    let fps = tl.fps;
    let n = (secs * fps).round() as usize;
    let mut ff = crate::media::command("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s"])
        .arg(format!("{cw}x{ch}"))
        .args(["-r", &format!("{fps:.3}"), "-i", "-", "-c:v", "libx264", "-preset", "veryfast", "-crf", "22", "-pix_fmt", "yuv420p"])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .context("start ffmpeg for the overlay")?;
    let mut stdin = ff.stdin.take().expect("stdin");
    let pose = Pose::from_view(full);
    for k in 0..n {
        if k > 0 && sess.advance(1.0 / fps).is_err() {
            break;
        }
        let (rgba, _, _) = sess.stitched_rgba(pose)?;
        let mut c = Canvas {
            w: cw,
            h: ch,
            px: vec![0; (cw * ch * 3) as usize],
        };
        for (i, p) in rgba.chunks_exact(4).enumerate() {
            c.px[i * 3..i * 3 + 3].copy_from_slice(&p[..3]);
        }
        if let Some(r) = frames.get(k) {
            for &(y, p, cls) in &r.raw {
                let (x, yy) = to_px(full, tw, th, y, p);
                c.dot(x, yy, 2, if cls == BALL { [255, 160, 0] } else { [150, 150, 150] });
            }
            for &(y, p) in &r.players {
                let (x, yy) = to_px(full, tw, th, y, p);
                c.dot(x, yy, 3, [255, 255, 255]);
            }
            if let Some((y, p)) = r.ball {
                let (x, yy) = to_px(full, tw, th, y, p);
                c.dot(x, yy, 6, [255, 230, 0]);
            }
            if let Some((y, p)) = r.target {
                let (x, yy) = to_px(full, tw, th, y, p);
                c.line((x - 10.0, yy), (x + 10.0, yy), [255, 40, 40]);
                c.line((x, yy - 10.0), (x, yy + 10.0), [255, 40, 40]);
            }
            if let Some((y, p, fv)) = r.pose {
                let half_v = (fv.to_radians() * 0.5).tan();
                let half_h = (broadcast_aspect * half_v).atan();
                let half_p = half_v.atan();
                let corners = [
                    to_px(full, tw, th, y - half_h, p + half_p),
                    to_px(full, tw, th, y + half_h, p + half_p),
                    to_px(full, tw, th, y + half_h, p - half_p),
                    to_px(full, tw, th, y - half_h, p - half_p),
                ];
                for i in 0..4 {
                    c.line(corners[i], corners[(i + 1) % 4], [34, 230, 94]);
                }
            }
        }
        if let Some(bf) = bd.next_frame().map_err(|e| anyhow!("{e}"))? {
            let ox = (cw - bw) / 2;
            for y in 0..bh {
                let sy = y * bf.height / bh;
                for x in 0..bw {
                    let sx = x * bf.width / bw;
                    let yy = (bf.y[(sy * bf.width + sx) as usize] as f32 - 16.0) / 219.0;
                    let ci = ((sy / 2) * bf.width.div_ceil(2) + sx / 2) as usize;
                    let u = (bf.u[ci] as f32 - 128.0) / 224.0;
                    let v = (bf.v[ci] as f32 - 128.0) / 224.0;
                    let rgb = [
                        ((yy + 1.5748 * v) * 255.0).clamp(0.0, 255.0) as u8,
                        ((yy - 0.1873 * u - 0.4681 * v) * 255.0).clamp(0.0, 255.0) as u8,
                        ((yy + 1.8556 * u) * 255.0).clamp(0.0, 255.0) as u8,
                    ];
                    c.put((ox + x) as i64, (th + y) as i64, rgb);
                }
            }
        }
        stdin.write_all(&c.px)?;
    }
    drop(stdin);
    ff.wait()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_containment() {
        let pose = (0.0, 0.0, 40.0);
        assert!(in_view(pose, (0.0, 0.0), 16.0 / 9.0));
        assert!(in_view(pose, (0.5, 0.1), 16.0 / 9.0));
        assert!(!in_view(pose, (0.8, 0.0), 16.0 / 9.0));
        assert!(!in_view(pose, (0.0, 0.5), 16.0 / 9.0));
    }
}
