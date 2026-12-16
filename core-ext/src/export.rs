//! Export: run reco's `StitchJob` for the full-pitch or broadcast view, over
//! one or more time segments (e.g. first half + second half), and join the
//! segments into one MP4.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use reco_core::calibration::MatchCalibration;
use reco_core::detect::director::ViewportPosition;
use reco_core::detect::panner::{PanContext, Panner};
use reco_core::detect::tracker::WorldState;
use reco_io::StitchJob;
use reco_io::output::{AudioMode, Codec, Quality};
use serde::{Deserialize, Serialize};

use crate::media;
use crate::view::{BLEND_WIDTH, FullPitchView};

/// Which picture to produce.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    /// Fixed wide view of the whole pitch with no empty areas.
    FullPitch,
    /// AI virtual camera following play (reco `--tracking field`).
    Broadcast,
}

/// Output quality presets (mapped to reco's encoder quality).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum QualityPreset {
    /// Smaller files, faster.
    Draft,
    /// Default.
    Standard,
    /// Best picture, bigger files.
    High,
    /// Near-lossless master copy.
    Archive,
}

impl QualityPreset {
    /// reco encoder preset and 0-100 quality value (CQ = 40 - 0.28 q).
    /// Calibrated on our footage, see docs/PROGRESS.md (Part 4).
    pub fn reco(self) -> (Quality, u8) {
        match self {
            QualityPreset::Draft => (Quality::Fast, 26),
            QualityPreset::Standard => (Quality::Fast, 36),
            QualityPreset::High => (Quality::Balanced, 50),
            QualityPreset::Archive => (Quality::High, 75),
        }
    }
}

/// Map a 0-100 quality value to reco's encoder preset tier.
pub fn tier_for(q: u8) -> Quality {
    if q >= 75 {
        Quality::High
    } else if q >= 40 {
        Quality::Balanced
    } else {
        Quality::Fast
    }
}

/// Output video codec.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum OutCodec {
    /// H.264: plays everywhere, ~40 % bigger.
    H264,
    /// H.265 / HEVC: default.
    #[default]
    Hevc,
    /// AV1: smallest, needs a recent graphics card.
    Av1,
}

impl OutCodec {
    fn reco(self) -> Codec {
        match self {
            OutCodec::H264 => Codec::H264,
            OutCodec::Hevc => Codec::HEVC,
            OutCodec::Av1 => Codec::AV1,
        }
    }
    /// ffmpeg codec prefix.
    pub fn prefix(self) -> &'static str {
        match self {
            OutCodec::H264 => "h264",
            OutCodec::Hevc => "hevc",
            OutCodec::Av1 => "av1",
        }
    }
}

/// Turn a configured encoder (e.g. "h264_nvenc") into the same family for
/// `codec` ("hevc_nvenc"); None = let reco pick.
pub fn encoder_for(codec: OutCodec, configured: Option<&str>) -> Option<String> {
    let c = configured?;
    let fam = c.split_once('_').map(|(_, f)| f)?;
    let cand = format!("{}_{fam}", codec.prefix());
    media::encoder_works(&cand).then_some(cand)
}

/// A time range on the match timeline (seconds).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Segment {
    /// Start (s).
    pub start: f64,
    /// End (s).
    pub end: f64,
}

/// Everything needed for one export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportRequest {
    /// Prepared left video.
    pub left: PathBuf,
    /// Prepared right video.
    pub right: PathBuf,
    /// Calibration (with sync offset).
    pub calibration: MatchCalibration,
    /// Override the calibration's sync offset (frames).
    pub sync_offset: Option<i64>,
    /// View mode.
    pub mode: ViewMode,
    /// Output width.
    pub width: u32,
    /// Output height.
    pub height: u32,
    /// Quality preset.
    pub quality: QualityPreset,
    /// Force an encoder (e.g. "h264_nvenc"); None = reco picks.
    pub encoder: Option<String>,
    /// Time segments; empty = whole overlap.
    pub segments: Vec<Segment>,
    /// Output file.
    pub output: PathBuf,
    /// Full-pitch pose (required for FullPitch).
    pub full_pitch: Option<FullPitchView>,
    /// YOLO model (required for Broadcast).
    pub model: Option<PathBuf>,
    /// Hard frame cap (testing).
    pub max_frames: Option<u64>,
    /// Letterbox: pad the rendered picture to this size (e.g. 1920x1080
    /// around a 1920x540 full-pitch view). The bars are intentional.
    #[serde(default)]
    pub pad_to: Option<(u32, u32)>,
    /// Match colour / exposure between the cameras (measured on the overlap).
    #[serde(default = "default_true")]
    pub match_colors: bool,
    /// Broadcast tuning.
    #[serde(default)]
    pub broadcast: crate::broadcast::BroadcastOptions,
    /// Write reco's per-frame pipeline events (detections, poses) here.
    #[serde(default)]
    pub events: Option<PathBuf>,
    /// Output codec.
    #[serde(default)]
    pub codec: OutCodec,
    /// Advanced: 0-100 quality value instead of the preset's.
    #[serde(default)]
    pub quality_value: Option<u8>,
    /// Output frame rate; None = same as the recording.
    #[serde(default)]
    pub fps_out: Option<f64>,
    /// Keep the sound (from the left phone).
    #[serde(default = "default_true")]
    pub audio: bool,
    /// Burn in a match clock / score bug.
    #[serde(default)]
    pub clock: Option<crate::clock::ClockOptions>,
    /// Per-camera adjustments (roll, exposure, colour) from the venue.
    #[serde(default)]
    pub adjust: [crate::frame::CameraAdjust; 2],
    /// Seam position (fraction into the right camera's picture).
    #[serde(default)]
    pub seam_offset: f32,
    /// Seam blend width override.
    #[serde(default)]
    pub blend: Option<f32>,
}

fn default_true() -> bool {
    true
}

/// Progress report.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExportProgress {
    /// Frames finished across all segments.
    pub frames_done: u64,
    /// Expected total frames.
    pub frames_total: u64,
    /// Current processing speed (frames/s).
    pub fps: f64,
    /// Estimated seconds remaining.
    pub eta_secs: f64,
    /// Current stage text.
    pub stage: String,
}

/// Final statistics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportResult {
    /// Output file.
    pub output: PathBuf,
    /// Frames written.
    pub frames: u64,
    /// Wall time (s).
    pub elapsed_secs: f64,
    /// Average fps.
    pub fps: f64,
    /// GPU used.
    pub gpu: String,
    /// Video encoder used.
    pub encoder: String,
    /// Decode path ("zero-copy", "cpu", ...).
    pub decode_mode: String,
    /// Output size in bytes.
    pub size_bytes: u64,
}

/// A panner that always returns the same pose: the full-pitch camera.
struct FixedPanner {
    pose: ViewportPosition,
}

impl Panner for FixedPanner {
    fn decide(&mut self, _world: &WorldState, _ctx: &PanContext<'_>) -> ViewportPosition {
        self.pose
    }
}

/// reco's field panner with every pose clamped to the measured coverage
/// envelope, so the broadcast camera never shows empty canvas.
struct SafePanner {
    inner: Box<dyn Panner>,
    table: crate::view::CoverageTable,
    default_fov: f32,
}

impl SafePanner {
    fn fix(&self, p: ViewportPosition) -> ViewportPosition {
        let (yaw, pitch, fov) = self.table.clamp(p.yaw, p.pitch, p.fov_degrees.unwrap_or(self.default_fov));
        ViewportPosition {
            yaw,
            pitch,
            fov_degrees: Some(fov),
        }
    }
}

impl Panner for SafePanner {
    fn decide(&mut self, world: &WorldState, ctx: &PanContext<'_>) -> ViewportPosition {
        let p = self.inner.decide(world, ctx);
        self.fix(p)
    }

    fn decide_with_lookahead(&mut self, world: &WorldState, future: &[WorldState], ctx: &PanContext<'_>) -> ViewportPosition {
        let p = self.inner.decide_with_lookahead(world, future, ctx);
        self.fix(p)
    }

    fn debug_event(&self, frame_index: u64) -> Option<reco_core::detect::pipeline_event::PipelineEvent> {
        self.inner.debug_event(frame_index)
    }
}

/// Run an export (blocking). `cancel` stops it; progress is reported often.
pub fn run_export(
    req: &ExportRequest,
    cancel: Arc<AtomicBool>,
    mut on_progress: impl FnMut(&ExportProgress) + Send + 'static,
) -> Result<ExportResult> {
    reco_io::init();
    let t0 = Instant::now();
    if req.width % 4 != 0 || req.height % 2 != 0 {
        bail!("output size must have a width divisible by 4 and an even height");
    }
    if req.mode == ViewMode::FullPitch && req.full_pitch.is_none() {
        bail!("full-pitch view not computed yet - run venue setup first");
    }
    if req.mode == ViewMode::Broadcast {
        let m = req.model.as_ref().ok_or_else(|| anyhow!("broadcast view needs the AI model file"))?;
        reco_autocam::validate_model_path(m).map_err(|e| anyhow!("AI model: {e}"))?;
        let diag = crate::broadcast::ai_diagnostics(m);
        if diag.providers.is_empty() {
            bail!(
                "The AI camera cannot run: no AI engine is available ({}). The Broadcast view would not move.",
                diag.provider_errors.join("; ")
            );
        }
        if !diag.gpu() {
            on_progress(&ExportProgress {
                stage: "AI camera running on the processor (no graphics-card acceleration) - this export will be slow".into(),
                ..Default::default()
            });
        }
    }
    let fps = media::probe(&req.left)?.fps();
    let segs: Vec<Segment> = if req.segments.is_empty() {
        vec![Segment {
            start: 0.0,
            end: f64::INFINITY,
        }]
    } else {
        req.segments.clone()
    };
    let tl = crate::sync::Timeline {
        offset_frames: req.sync_offset.unwrap_or(req.calibration.sync_offset),
        fps,
        left_duration: media::probe(&req.left)?.duration,
        right_duration: media::probe(&req.right)?.duration,
    };
    let total_frames: u64 = {
        let total_secs: f64 = segs
            .iter()
            .map(|s| s.end.min(tl.duration()) - s.start.max(0.0))
            .filter(|d| *d > 0.0)
            .sum();
        let mut n = (total_secs * fps).round() as u64;
        if let Some(m) = req.max_frames {
            n = n.min(m * segs.len() as u64);
        }
        n.max(1)
    };

    if let Some(dir) = req.output.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Colour / exposure matching, measured once over the exported range.
    let color = if req.match_colors {
        on_progress(&ExportProgress {
            frames_total: total_frames,
            stage: "Matching the cameras' colours".into(),
            ..Default::default()
        });
        let a = segs.first().map(|s| s.start).unwrap_or(0.0);
        let b = segs.last().map(|s| s.end).unwrap_or(f64::INFINITY).min(tl.duration());
        match crate::color::compute(&req.calibration, &req.left, &req.right, &tl, a, b) {
            Ok(c) => {
                log::info!(
                    "colour match: left {:?} right {:?} -> {:?} ({} samples)",
                    c.left_mean, c.right_mean, c.transfer, c.samples
                );
                c.transfer
            }
            Err(e) => {
                log::warn!("colour match skipped: {e}");
                crate::color::IDENTITY
            }
        }
    } else {
        crate::color::IDENTITY
    };
    // With letterboxing, render to a temporary file first.
    let final_output = req.output.clone();
    let post_pass = req.pad_to.is_some() || req.fps_out.is_some_and(|f| (f - fps).abs() > 0.05);
    let render_output = if post_pass {
        req.output.with_extension("render.mp4")
    } else {
        req.output.clone()
    };
    let mut parts: Vec<PathBuf> = Vec::new();
    let mut done_before = 0u64;
    let mut last: Option<reco_io::StitchResult> = None;
    let (tx, rx) = std::sync::mpsc::channel::<ExportProgress>();

    // Forward progress from the encoder thread to the caller on this thread.
    let mut frames_written = 0u64;
    for (i, seg) in segs.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        let part = if segs.len() == 1 {
            render_output.clone()
        } else {
            render_output.with_extension(format!("part{}.mp4", i + 1))
        };
        let stage = if segs.len() > 1 {
            format!("Rendering part {} of {}", i + 1, segs.len())
        } else {
            "Rendering".to_string()
        };
        let job = build_job(req, seg, &part, color, fps)?;
        let tx2 = tx.clone();
        let stage2 = stage.clone();
        let seg_start = Instant::now();
        let base = done_before;
        // Speed is measured from the first rendered frame: reaching a late
        // start point is done by decoding, which would skew fps / ETA.
        let mut first: Option<(Instant, u64)> = None;
        let job = job.on_progress(move |p| {
            let (t0, f0) = *first.get_or_insert((Instant::now(), p.frames_completed));
            let el = t0.elapsed().as_secs_f64();
            let fps_now = if el > 0.5 {
                (p.frames_completed - f0) as f64 / el
            } else {
                p.frames_completed as f64 / seg_start.elapsed().as_secs_f64().max(1e-3)
            };
            let done = base + p.frames_completed;
            let remaining = total_frames.saturating_sub(done) as f64;
            let _ = tx2.send(ExportProgress {
                frames_done: done,
                frames_total: total_frames,
                fps: fps_now,
                eta_secs: if fps_now > 0.0 { remaining / fps_now } else { 0.0 },
                stage: stage2.clone(),
            });
        });
        if seg.start > 1.0 {
            on_progress(&ExportProgress {
                frames_done: done_before,
                frames_total: total_frames,
                stage: format!("{stage}: finding the start point"),
                ..Default::default()
            });
        }
        // Run the job on a worker so we can relay progress here.
        let cancel2 = cancel.clone();
        let handle = std::thread::Builder::new()
            .name("pano-export".into())
            .spawn(move || job.run(&cancel2))
            .context("start export thread")?;
        loop {
            match rx.recv_timeout(std::time::Duration::from_millis(250)) {
                Ok(p) => on_progress(&p),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if handle.is_finished() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        while let Ok(p) = rx.try_recv() {
            on_progress(&p);
        }
        let res = handle
            .join()
            .map_err(|_| anyhow!("export thread crashed"))?
            .map_err(|e| anyhow!("{e}"))?;
        if cancel.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&part);
            bail!("cancelled");
        }
        done_before += res.frames_processed;
        frames_written += res.frames_processed;
        last = Some(res);
        parts.push(part);
    }

    if frames_written == 0 {
        for p in &parts {
            let _ = std::fs::remove_file(p);
        }
        // macOS: VideoToolbox decode can attach but deliver no frames (seen on
        // virtual Macs). Retry once with software decode before giving up.
        #[cfg(target_os = "macos")]
        if std::env::var_os("RECO_NO_HWACCEL").is_none() {
            log::warn!("no frames with hardware decode; retrying with software decode");
            // SAFETY: export runs before any other thread reads this variable.
            unsafe { std::env::set_var("RECO_NO_HWACCEL", "1") };
            return run_export(req, cancel, on_progress);
        }
        bail!("Nothing to export: the chosen part is outside the time both phones recorded.");
    }
    if parts.len() > 1 {
        on_progress(&ExportProgress {
            frames_done: frames_written,
            frames_total: total_frames,
            stage: "Joining parts".into(),
            ..Default::default()
        });
        concat_copy(&parts, &render_output, &cancel)?;
        for p in &parts {
            let _ = std::fs::remove_file(p);
        }
    }
    if post_pass {
        let mut filters = Vec::new();
        if let Some((pw, ph)) = req.pad_to {
            filters.push(format!("pad={pw}:{ph}:(ow-iw)/2:(oh-ih)/2:color=black"));
        }
        if let Some(f) = req.fps_out.filter(|f| (f - fps).abs() > 0.05) {
            filters.push(format!("fps={f}"));
        }
        on_progress(&ExportProgress {
            frames_done: frames_written,
            frames_total: total_frames,
            stage: if req.pad_to.is_some() { "Adding letterbox bars".into() } else { "Changing the frame rate".into() },
            ..Default::default()
        });
        let qv = req.quality_value.unwrap_or(req.quality.reco().1);
        let mut args: Vec<OsString> = vec!["-i".into(), render_output.clone().into_os_string()];
        args.push("-vf".into());
        args.push(filters.join(",").into());
        for a in media::output_encoder_args(req.codec.prefix(), qv) {
            args.push(a.into());
        }
        args.extend(["-c:a", "copy", "-movflags", "+faststart"].map(OsString::from));
        args.push(final_output.clone().into_os_string());
        let secs = frames_written as f64 / fps.max(1.0);
        media::run_ffmpeg(&args, secs, &cancel, |_| {})?;
        let _ = std::fs::remove_file(&render_output);
    }
    let res = last.ok_or_else(|| anyhow!("nothing was exported"))?;
    let elapsed = t0.elapsed().as_secs_f64();
    Ok(ExportResult {
        output: final_output.clone(),
        frames: frames_written,
        elapsed_secs: elapsed,
        fps: frames_written as f64 / elapsed.max(1e-3),
        gpu: res.gpu_name,
        encoder: res.encoder_name,
        decode_mode: res.decode_mode,
        size_bytes: std::fs::metadata(&final_output).map(|m| m.len()).unwrap_or(0),
    })
}

fn build_job(req: &ExportRequest, seg: &Segment, out: &Path, color: [[f32; 6]; 2], fps: f64) -> Result<StitchJob> {
    let mut cal = crate::frame::calibration_with(&req.calibration, &req.adjust);
    let blend = req.blend.unwrap_or(BLEND_WIDTH).clamp(0.01, 0.5);
    cal.blend_width = blend;
    let color = crate::frame::compose_pair(color, &req.adjust);
    let seam = req.seam_offset;
    let (mut quality, mut qv) = req.quality.reco();
    if let Some(q) = req.quality_value {
        qv = q.min(100);
        quality = tier_for(qv);
    }
    let mut job = StitchJob::with_calibration(req.left.clone(), req.right.clone(), cal.clone(), out)
        .resolution(req.width, req.height)
        .codec(req.codec.reco())
        .quality(quality)
        .quality_value(qv)
        .blend_width(blend)
        .audio(if req.audio { AudioMode::CopyFrom(0) } else { AudioMode::Disabled });
    if let Some(off) = req.sync_offset {
        job = job.sync_offset(off);
    }
    if let Some(enc) = &req.encoder {
        job = job.encoder_name(enc);
    }
    if seg.start > 0.0 {
        job = job.start_time(seg.start);
    }
    if seg.end.is_finite() {
        job = job.end_time(seg.end);
    }
    if let Some(m) = req.max_frames {
        job = job.max_frames(m);
    }
    if color != crate::color::IDENTITY {
        job = job.on_session(move |session, _source| session.pipeline_mut().set_color_transfer(color));
    }
    if let Some(ev) = &req.events {
        job = job.events(ev);
    }
    if let Some(clock) = req.clock.clone().filter(|c| c.enabled) {
        // Output frame i of this part shows timeline second start + i / fps.
        let start = seg.start.max(0.0);
        job = job.on_session(move |session, _source| {
            let clock = clock.clone();
            let mut bugs = crate::clock::BugRenderer::new();
            session.set_nv12_overlay(Some(Box::new(move |i, buf, w, h| {
                let t = start + i as f64 / fps.max(1.0);
                let text = crate::clock::clock_text(&clock, t);
                let bug = bugs.bug(&clock, &text, h);
                let (x, y) = crate::clock::bug_position(&clock, w, h, bug.w, bug.h);
                crate::clock::blend_nv12(buf, w, h, bug, x, y, clock.opacity);
            })));
        });
    }
    match req.mode {
        ViewMode::FullPitch => {
            let v = req.full_pitch.expect("checked above");
            job = job.on_session(move |session, _source| {
                crate::view::apply_view(session.pipeline_mut(), &v);
                session.pipeline_mut().set_seam_offset(seam);
                // fov_degrees None: the session keeps our pipeline FOV and only
                // clamps yaw/pitch, which are already inside the covered area.
                let (yaw, pitch) = v.pose();
                session.set_panner(Box::new(FixedPanner {
                    pose: ViewportPosition {
                        yaw,
                        pitch,
                        fov_degrees: None,
                    },
                }));
            });
        }
        ViewMode::Broadcast => {
            let model = req.model.clone().expect("checked above");
            let roi = cal.field_roi.clone();
            let cal_for_table = cal.clone();
            let aspect = req.width as f32 / req.height as f32;
            let bopts = req.broadcast;
            let diag = crate::broadcast::ai_diagnostics(&model);
            log::info!(
                "broadcast diagnostics: model {} ({} bytes, sha256 {}), providers {:?}, errors {:?}, ORT library {:?}",
                diag.model, diag.model_bytes, diag.model_sha256, diag.providers, diag.provider_errors, diag.ort_library
            );
            log::info!("broadcast: AI runs on {}", crate::broadcast::ai_provider(&diag));
            job = job.lookahead(1.5).on_session(move |session, source| {
                let info = source.info();
                let is_10bit = source.gpu_pixel_format()
                    == reco_core::render::renderer::GpuPixelFormat::P010;
                let mut cfg = reco_autocam::AutocamConfig::new(&model)
                    .with_tracking_mode(reco_autocam::TrackingMode::Field)
                    .with_detection_interval(15)
                    .with_10bit(is_10bit);
                if let Some(r) = roi {
                    cfg = cfg.with_field_roi(r);
                }
                let mut setup = reco_autocam::setup_autocam(session, &cfg, info.fps as f32, source.is_gpu_resident());
                // Apple-chip Macs: if the detector couldn't start with Core ML, try once more on the CPU.
                #[cfg(target_os = "macos")]
                if !matches!(setup, Ok(true)) && std::env::var_os("RECO_DISABLE_COREML").is_none() {
                    log::warn!("broadcast: AI setup failed with Core ML ({setup:?}); retrying on the CPU");
                    // SAFETY: set before the retry creates its ONNX session.
                    unsafe { std::env::set_var("RECO_DISABLE_COREML", "1") };
                    setup = reco_autocam::setup_autocam(session, &cfg, info.fps as f32, source.is_gpu_resident());
                    log::info!("broadcast: AI runs on CPU (Core ML fallback)");
                }
                match setup {
                    Ok(true) => {
                        log::info!("broadcast: AI tracking enabled");
                        // The same field panner reco attaches, wrapped so its
                        // poses stay inside the measured picture coverage.
                        match crate::view::CoverageTable::build(&cal_for_table, info.width, info.height, aspect) {
                            Ok(table) => {
                                let span = session.panorama_extent().map(|e| e.yaw_span());
                                let fp = reco_autocam::panners::FieldPanner::with_config(
                                    info.fps as f32,
                                    crate::broadcast::panner_config(&bopts, span, aspect),
                                );
                                let default_fov = session.pipeline().fov();
                                session.set_panner(Box::new(SafePanner {
                                    inner: Box::new(fp),
                                    table,
                                    default_fov,
                                }));
                                log::info!("broadcast: coverage-safe panner attached");
                            }
                            Err(e) => log::warn!("broadcast: coverage table failed ({e}); using the engine clamp only"),
                        }
                    }
                    Ok(false) => log::warn!("broadcast: detection unavailable in this decode mode"),
                    Err(e) => log::error!("broadcast: tracking setup failed: {e}"),
                }
            });
        }
    }
    Ok(job)
}

/// Join MP4 parts without re-encoding.
pub fn concat_copy(parts: &[PathBuf], out: &Path, cancel: &AtomicBool) -> Result<()> {
    let list = out.with_extension("concat.txt");
    let mut s = String::new();
    for p in parts {
        let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        let mut ps = abs.to_string_lossy().replace('\\', "/");
        if let Some(x) = ps.strip_prefix("//?/") {
            ps = x.to_string();
        }
        s.push_str(&format!("file '{}'\n", ps.replace('\'', "'\\''")));
    }
    std::fs::write(&list, s)?;
    let args: Vec<OsString> = vec![
        "-f".into(),
        "concat".into(),
        "-safe".into(),
        "0".into(),
        "-i".into(),
        list.clone().into_os_string(),
        "-c".into(),
        "copy".into(),
        "-movflags".into(),
        "+faststart".into(),
        out.to_path_buf().into_os_string(),
    ];
    let r = media::run_ffmpeg(&args, 0.0, cancel, |_| {});
    let _ = std::fs::remove_file(&list);
    r
}

/// Count border pixels that look like empty canvas: the pixel and the 4x4
/// block next to it (towards the inside) are all essentially pure black.
/// Rendered empty canvas is exactly RGB 0; real shadows in phone footage
/// stay well above that and carry noise, so they are not counted.
pub fn count_empty_border(img: &image::RgbImage) -> u32 {
    let (w, h) = img.dimensions();
    if w < 8 || h < 8 {
        return 0;
    }
    let dark = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        (p[0] as u32 + p[1] as u32 + p[2] as u32) < 15
    };
    let mut n = 0u32;
    for y in 0..h {
        for x in 0..w {
            if !(x < 2 || y < 2 || x >= w - 2 || y >= h - 2) || !dark(x, y) {
                continue;
            }
            // Block towards the frame centre.
            let bx = if x < w / 2 { x } else { x - 3 };
            let by = if y < h / 2 { y } else { y - 3 };
            let all = (0..4).all(|dy| (0..4).all(|dx| dark(bx + dx, by + dy)));
            if all {
                n += 1;
            }
        }
    }
    n
}

/// Check frames of an output for black borders. Returns, per sampled frame,
/// the number of near-black pixels on the outermost 2-pixel border.
pub fn black_border_check(video: &Path, samples: usize) -> Result<Vec<(f64, u32)>> {
    let info = media::probe(video)?;
    let mut out = Vec::new();
    for i in 0..samples.max(1) {
        let t = info.duration * (i as f64 + 0.5) / samples.max(1) as f64;
        let img = media::grab_frame(video, t, info.width.min(1920))?;
        out.push((t, count_empty_border(&img)));
    }
    Ok(out)
}
