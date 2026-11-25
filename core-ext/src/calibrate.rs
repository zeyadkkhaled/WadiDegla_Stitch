//! Calibration: thin wrapper over reco's `CalibrationPipeline` that takes our
//! lens choices and sync result instead of auto-detecting them.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use reco_calibrate::CalibrationConfig;
use reco_calibrate::pipeline::{CalibrationPipeline, VideoInfo as CalVideoInfo};
use reco_calibrate::types::YuvFrame;
use reco_core::calibration::{CameraParams, FieldRoi, MatchCalibration};
use reco_core::gpu::GpuContext;
use reco_io::ffmpeg::calibration_io;
use serde::{Deserialize, Serialize};

/// Calibration inputs.
#[derive(Debug, Clone)]
pub struct CalibrateRequest {
    /// Prepared left video.
    pub left: PathBuf,
    /// Prepared right video.
    pub right: PathBuf,
    /// Left lens (scaled to the video).
    pub left_lens: CameraParams,
    /// Right lens (scaled to the video).
    pub right_lens: CameraParams,
    /// Sync offset in frames (reco convention).
    pub sync_offset_frames: i64,
    /// Frame pairs to sample (4-8 is a good range).
    pub num_frames: usize,
    /// Seconds to skip at the start / end of the overlap (avoid set-up
    /// moments when the phones were still being positioned).
    pub skip_start_secs: f64,
    /// See `skip_start_secs`.
    pub skip_end_secs: f64,
    /// Field outline to store in the calibration (optional).
    pub field_roi: Option<FieldRoi>,
}

/// Calibration outcome.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrateOutcome {
    /// The calibration, ready to save / stitch with.
    pub calibration: MatchCalibration,
    /// reco's confidence score (0..1).
    pub confidence: f64,
    /// Matched point pairs.
    pub total_matches: usize,
    /// Frame pairs that produced matches.
    pub frames_used: usize,
    /// Mean reprojection error (pixels), when available.
    pub mean_error_px: Option<f64>,
    /// Seconds taken.
    pub elapsed_secs: f64,
}

/// Run calibration.
pub fn calibrate(req: &CalibrateRequest) -> Result<CalibrateOutcome> {
    reco_io::init();
    let t0 = std::time::Instant::now();
    let lp = calibration_io::probe_video(&req.left).context("probe left video")?;
    let rp = calibration_io::probe_video(&req.right).context("probe right video")?;
    let left_info = CalVideoInfo {
        path: req.left.clone(),
        width: lp.width,
        height: lp.height,
        fps: lp.fps,
        total_frames: lp.total_frames,
    };
    let right_info = CalVideoInfo {
        path: req.right.clone(),
        width: rp.width,
        height: rp.height,
        fps: rp.fps,
        total_frames: rp.total_frames,
    };
    let config = CalibrationConfig {
        num_frames: req.num_frames.max(1),
        skip_start_secs: req.skip_start_secs.max(0.0),
        skip_end_secs: req.skip_end_secs.max(0.0),
        ..Default::default()
    };
    let mut pipeline = CalibrationPipeline::new(left_info, right_info, config);
    pipeline.set_profiles(req.left_lens.clone(), req.right_lens.clone());
    pipeline.set_sync_offset(req.sync_offset_frames);

    let (li, ri) = pipeline.frame_indices();
    let left_frames = calibration_io::extract_frames(&req.left, &li).context("read left frames")?;
    let right_frames =
        calibration_io::extract_frames(&req.right, &ri).context("read right frames")?;
    let pairs: Vec<(YuvFrame, YuvFrame)> = left_frames.into_iter().zip(right_frames).collect();
    if pairs.is_empty() {
        return Err(anyhow!("could not read any frames for calibration"));
    }
    let gpu = GpuContext::new_blocking().map_err(|e| anyhow!("graphics card init failed: {e}"))?;
    let res = pipeline
        .calibrate(&gpu, &pairs)
        .map_err(|e| anyhow!("calibration failed: {e}"))?;
    let mut calibration = res.calibration;
    calibration.sync_offset = req.sync_offset_frames;
    if req.field_roi.is_some() {
        calibration.field_roi = req.field_roi.clone();
    }
    Ok(CalibrateOutcome {
        calibration,
        confidence: res.confidence,
        total_matches: res.total_matches,
        frames_used: res.frames_used,
        mean_error_px: res.quality.map(|q| q.mean_reprojection_error),
        elapsed_secs: t0.elapsed().as_secs_f64(),
    })
}

/// Save a calibration as reco-compatible JSON.
pub fn save(cal: &MatchCalibration, path: &Path) -> Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(cal)?)
        .with_context(|| format!("write {}", path.display()))
}

/// Load a calibration JSON.
pub fn load(path: &Path) -> Result<MatchCalibration> {
    MatchCalibration::from_file(path).map_err(|e| anyhow!("read calibration {}: {e}", path.display()))
}
