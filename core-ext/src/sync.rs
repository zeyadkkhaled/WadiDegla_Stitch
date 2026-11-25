//! Audio-based sync between the two cameras, with a confidence score.
//!
//! reco's calibrate step extracts only the first 60 s of audio, which fails
//! when the two phones were started minutes apart (common at real matches).
//! Here we correlate several 30 s templates taken across the left recording
//! against the whole right recording (8 kHz mono, so a 90-minute match is
//! ~43M samples) using reco's FFT correlator, then check the estimates agree.
//!
//! Convention (same as reco): `offset_secs > 0` means the right camera started
//! earlier, i.e. right time = left time + offset.

use std::path::Path;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::media;

/// Sample rate used for sync analysis.
pub const SYNC_SAMPLE_RATE: u32 = 8000;

/// One template's estimate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncEstimate {
    /// Template centre in the left recording (seconds).
    pub left_secs: f64,
    /// Estimated offset (seconds).
    pub offset_secs: f64,
    /// Correlation peak divided by the template length (0..~1).
    pub score: f64,
}

/// Result of the sync analysis.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncReport {
    /// Best offset in seconds (median of agreeing estimates).
    pub offset_secs: f64,
    /// Offset in whole frames at `fps`.
    pub offset_frames: i64,
    /// Frame rate used for `offset_frames`.
    pub fps: f64,
    /// 0..1: how much the estimates agree and how strong the peaks are.
    pub confidence: f64,
    /// Plain-language assessment.
    pub verdict: String,
    /// Individual estimates.
    pub estimates: Vec<SyncEstimate>,
    /// Estimated clock drift (ms of offset change per minute), when measurable.
    pub drift_ms_per_min: Option<f64>,
}

/// Analyse sync between two prepared videos.
pub fn analyse(left: &Path, right: &Path, fps: f64) -> Result<SyncReport> {
    let l = media::extract_audio_pcm(left, SYNC_SAMPLE_RATE, 0.0, None)?;
    let r = media::extract_audio_pcm(right, SYNC_SAMPLE_RATE, 0.0, None)?;
    analyse_samples(&l, &r, SYNC_SAMPLE_RATE, fps)
}

/// Core of [`analyse`] on raw PCM (unit-testable).
pub fn analyse_samples(left: &[i16], right: &[i16], sr: u32, fps: f64) -> Result<SyncReport> {
    let srf = sr as f64;
    let left_secs = left.len() as f64 / srf;
    if left_secs < 5.0 || right.len() < (5 * sr) as usize {
        bail!("recordings are too short to sync by sound (need at least 5 seconds of audio)");
    }
    // Template length: 30 s, or a third of the shorter clip for short clips.
    let shorter = left_secs.min(right.len() as f64 / srf);
    let chunk = (30.0f64).min(shorter / 3.0).max(3.0);
    // Template centres spread over the left clip.
    let positions: Vec<f64> = if left_secs > 6.0 * chunk {
        vec![0.2, 0.35, 0.5, 0.65, 0.8]
    } else {
        vec![0.3, 0.5, 0.7]
    };
    // Coarse pass on a decimated copy keeps the FFT small for 90-minute
    // matches (a full-rate FFT of the whole match needs gigabytes).
    let dec = (sr / 1000).max(1) as usize;
    let (lc, rc) = (decimate(left, dec), decimate(right, dec));
    let src = sr / dec as u32;
    let mut estimates = Vec::new();
    for pos in positions {
        // reco's correlate() takes the template from the middle of the
        // "left" slice it is given, so hand it a slice centred on `pos`.
        let centre = (pos * left.len() as f64) as usize;
        let half = (chunk * srf) as usize / 2;
        let start = centre.saturating_sub(half);
        let end = (centre + half).min(left.len());
        if end <= start + sr as usize {
            continue;
        }
        let (cs, ce) = (start / dec, (end / dec).min(lc.len()));
        let coarse = match reco_calibrate::audio_sync::correlate(&lc[cs..ce], &rc, src, chunk) {
            Ok(res) => res.offset_secs - cs as f64 / src as f64,
            Err(e) => {
                log::warn!("sync template at {pos:.2} failed: {e}");
                continue;
            }
        };
        // Fine pass at full rate in a +-2 s window around the coarse answer.
        let slice = &left[start..end];
        let margin = 2.0;
        let ws_f = start as f64 / srf + coarse - margin;
        let ws = (ws_f.max(0.0) * srf) as usize;
        let we = (((start as f64 / srf + coarse + chunk + margin) * srf) as usize).min(right.len());
        if we <= ws + slice.len() / 2 {
            continue;
        }
        match reco_calibrate::audio_sync::correlate(slice, &right[ws..we], sr, chunk) {
            Ok(res) => {
                let offset = res.offset_secs + ws as f64 / srf - start as f64 / srf;
                let score = res.confidence / slice.len() as f64;
                estimates.push(SyncEstimate {
                    left_secs: (start + end) as f64 / 2.0 / srf,
                    offset_secs: offset,
                    score,
                });
            }
            Err(e) => log::warn!("sync refine at {pos:.2} failed: {e}"),
        }
    }
    if estimates.is_empty() {
        bail!("could not compare the two soundtracks");
    }
    Ok(summarise(estimates, fps))
}

/// Average-and-decimate (a crude low-pass, plenty for sync).
fn decimate(x: &[i16], k: usize) -> Vec<i16> {
    if k <= 1 {
        return x.to_vec();
    }
    x.chunks(k)
        .map(|c| (c.iter().map(|&v| v as i32).sum::<i32>() / c.len() as i32) as i16)
        .collect()
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

fn summarise(estimates: Vec<SyncEstimate>, fps: f64) -> SyncReport {
    let mut offs: Vec<f64> = estimates.iter().map(|e| e.offset_secs).collect();
    let med = median(&mut offs);
    let tol = 2.0 / fps.max(1.0); // two frames
    let agreeing: Vec<&SyncEstimate> = estimates
        .iter()
        .filter(|e| (e.offset_secs - med).abs() <= tol)
        .collect();
    let mut a: Vec<f64> = agreeing.iter().map(|e| e.offset_secs).collect();
    let offset_secs = if a.is_empty() { med } else { median(&mut a) };
    let agree_frac = agreeing.len() as f64 / estimates.len() as f64;
    let mut scores: Vec<f64> = agreeing.iter().map(|e| e.score).collect();
    let score = if scores.is_empty() { 0.0 } else { median(&mut scores) };
    // A clean match of the same sound gives a normalised peak around 0.3-0.9;
    // unrelated audio stays below ~0.05.
    let strength = ((score - 0.03) / 0.25).clamp(0.0, 1.0);
    let confidence = (agree_frac * (0.4 + 0.6 * strength)).clamp(0.0, 1.0);

    let drift = if agreeing.len() >= 3 {
        let first = agreeing.first().unwrap();
        let last = agreeing.last().unwrap();
        let dt_min = (last.left_secs - first.left_secs) / 60.0;
        (dt_min > 1.0).then(|| (last.offset_secs - first.offset_secs) * 1000.0 / dt_min)
    } else {
        None
    };

    let verdict = if confidence >= 0.75 {
        "Strong match - the cameras are in sync.".to_string()
    } else if confidence >= 0.45 {
        "Probable match - check the preview and nudge if players jump at the seam.".to_string()
    } else {
        "Weak match - the soundtracks did not line up clearly. Check the preview and set the offset by hand."
            .to_string()
    };

    SyncReport {
        offset_secs,
        offset_frames: (offset_secs * fps).round() as i64,
        fps,
        confidence,
        verdict,
        estimates,
        drift_ms_per_min: drift,
    }
}

/// Timeline helpers. The "match timeline" starts when both cameras are
/// recording: t=0 is the later of the two starts.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Timeline {
    /// Sync offset in frames (reco convention).
    pub offset_frames: i64,
    /// Frames per second.
    pub fps: f64,
    /// Left duration (s).
    pub left_duration: f64,
    /// Right duration (s).
    pub right_duration: f64,
}

impl Timeline {
    /// Seconds skipped at the start of the left video.
    pub fn left_skip(&self) -> f64 {
        (-self.offset_frames).max(0) as f64 / self.fps
    }
    /// Seconds skipped at the start of the right video.
    pub fn right_skip(&self) -> f64 {
        self.offset_frames.max(0) as f64 / self.fps
    }
    /// Timeline time -> left video time.
    pub fn to_left(&self, t: f64) -> f64 {
        t + self.left_skip()
    }
    /// Timeline time -> right video time.
    pub fn to_right(&self, t: f64) -> f64 {
        t + self.right_skip()
    }
    /// Length of the overlap where both cameras recorded.
    pub fn duration(&self) -> f64 {
        (self.left_duration - self.left_skip())
            .min(self.right_duration - self.right_skip())
            .max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic pseudo-noise with bursts, like crowd noise + whistles.
    fn noise(n: usize, seed: u64) -> Vec<i16> {
        let mut x = seed;
        (0..n)
            .map(|i| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let burst = if (i / 4000) % 7 == 0 { 3.0 } else { 1.0 };
                (((x % 2000) as f64 - 1000.0) * burst) as i16
            })
            .collect()
    }

    #[test]
    fn finds_large_offset_right_started_first() {
        let sr = 8000;
        let base = noise(sr * 400, 42); // 400 s of "match"
        // Right started 95.5 s before left.
        let off = (95.5 * sr as f64) as usize;
        let right = base.clone();
        let left = base[off..].to_vec();
        let rep = analyse_samples(&left, &right, sr as u32, 30.0).unwrap();
        assert!((rep.offset_secs - 95.5).abs() < 0.01, "{rep:?}");
        assert_eq!(rep.offset_frames, (95.5f64 * 30.0).round() as i64);
        assert!(rep.confidence > 0.7, "{rep:?}");
    }

    #[test]
    fn finds_negative_offset_left_started_first() {
        let sr = 8000;
        let base = noise(sr * 300, 7);
        let off = 12 * sr;
        let left = base.clone();
        let right = base[off..].to_vec();
        let rep = analyse_samples(&left, &right, sr as u32, 30.0).unwrap();
        assert!((rep.offset_secs + 12.0).abs() < 0.01, "{rep:?}");
    }

    #[test]
    fn unrelated_audio_is_low_confidence() {
        let sr = 8000;
        let left = noise(sr * 200, 1);
        let right = noise(sr * 200, 999);
        let rep = analyse_samples(&left, &right, sr as u32, 30.0).unwrap();
        assert!(rep.confidence < 0.45, "{rep:?}");
    }

    #[test]
    fn timeline_maps_both_ways() {
        let t = Timeline {
            offset_frames: 30,
            fps: 30.0,
            left_duration: 100.0,
            right_duration: 100.0,
        };
        assert_eq!(t.right_skip(), 1.0);
        assert_eq!(t.left_skip(), 0.0);
        assert_eq!(t.to_right(10.0), 11.0);
        assert_eq!(t.duration(), 99.0);
    }
}
