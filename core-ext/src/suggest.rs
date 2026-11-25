//! Suggest where the match starts and ends (never trims by itself).
//!
//! Works on a tiny proxy: key frames only, 1 frame/second, 96x54 grey, for
//! each camera on the match timeline. Two signals per second:
//!
//! * **Camera motion**: median over a 4x4 grid of block differences between
//!   consecutive frames. When the phone is picked up / re-aimed every block
//!   changes; players running only change a few blocks.
//! * **Play activity**: mean absolute difference over the lower 3/4 of the
//!   frame (where the pitch is), with camera-motion seconds removed.
//!
//! "Stable" starts when both cameras have had low camera motion for >=10 s.
//! The match is the longest stretch of sustained activity (30 s smoothing)
//! after that; a long quiet gap inside it is reported as half-time.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::media;
use crate::sync::Timeline;

const PW: u32 = 96;
const PH: u32 = 54;

/// Per-second signals for one camera.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Signals {
    /// Camera-motion score per second.
    pub camera_motion: Vec<f32>,
    /// Play-activity score per second.
    pub activity: Vec<f32>,
}

/// Suggestion returned to the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    /// First second where both cameras are steady (timeline seconds).
    pub stable_from: f64,
    /// Suggested start (timeline seconds).
    pub start: f64,
    /// Suggested end (timeline seconds).
    pub end: f64,
    /// Possible half-time break (start, end) inside the match, if any.
    pub half_time: Option<(f64, f64)>,
    /// 0..1 confidence.
    pub confidence: f64,
    /// Short explanation for the UI.
    pub explanation: String,
    /// Smoothed activity per second (for drawing on the timeline).
    pub activity: Vec<f32>,
}

/// Compute per-second signals for one video between `start` and `start+dur`.
pub fn signals(video: &Path, start: f64, dur: f64, cancel: &AtomicBool) -> Result<Signals> {
    let mut prev: Option<Vec<u8>> = None;
    let mut s = Signals::default();
    media::decode_gray_proxy(video, start, Some(dur), 1.0, PW, PH, true, cancel, |_, px| {
        if let Some(p) = &prev {
            let (cm, act) = frame_scores(p, px);
            s.camera_motion.push(cm);
            s.activity.push(act);
        } else {
            s.camera_motion.push(0.0);
            s.activity.push(0.0);
        }
        prev = Some(px.to_vec());
    })?;
    Ok(s)
}

fn frame_scores(a: &[u8], b: &[u8]) -> (f32, f32) {
    // 4x4 block mean differences (on block means: robust to noise).
    let (bw, bh) = (PW / 4, PH / 4);
    let mut blocks = Vec::with_capacity(16);
    for by in 0..4 {
        for bx in 0..4 {
            let mut sum = 0f32;
            for y in by * bh..(by + 1) * bh {
                for x in bx * bw..(bx + 1) * bw {
                    let i = (y * PW + x) as usize;
                    sum += (a[i] as f32 - b[i] as f32).abs();
                }
            }
            blocks.push(sum / (bw * bh) as f32);
        }
    }
    blocks.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let camera_motion = 0.5 * (blocks[7] + blocks[8]);
    // Activity on the lower 3/4 of the frame.
    let mut sum = 0f32;
    let mut n = 0f32;
    for y in PH / 4..PH {
        for x in 0..PW {
            let i = (y * PW + x) as usize;
            sum += (a[i] as f32 - b[i] as f32).abs();
            n += 1.0;
        }
    }
    (camera_motion, sum / n)
}

fn smooth(v: &[f32], half: usize) -> Vec<f32> {
    let n = v.len();
    let mut pre = vec![0f64; n + 1];
    for i in 0..n {
        pre[i + 1] = pre[i] + v[i] as f64;
    }
    (0..n)
        .map(|i| {
            let a = i.saturating_sub(half);
            let b = (i + half + 1).min(n);
            ((pre[b] - pre[a]) / (b - a) as f64) as f32
        })
        .collect()
}

fn percentile(v: &[f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    s[((s.len() - 1) as f32 * p).round() as usize]
}

/// Analyse both cameras over the timeline and suggest start/end.
pub fn suggest(left: &Path, right: &Path, tl: &Timeline, cancel: &AtomicBool) -> Result<Suggestion> {
    let dur = tl.duration();
    let l = signals(left, tl.left_skip(), dur, cancel)?;
    let r = signals(right, tl.right_skip(), dur, cancel)?;
    Ok(suggest_from_signals(&l, &r))
}

/// Pure decision logic (unit-tested).
pub fn suggest_from_signals(l: &Signals, r: &Signals) -> Suggestion {
    let n = l.activity.len().min(r.activity.len());
    if n < 30 {
        return Suggestion {
            stable_from: 0.0,
            start: 0.0,
            end: n as f64,
            half_time: None,
            confidence: 0.0,
            explanation: "Recording too short to analyse; using the whole overlap.".into(),
            activity: vec![0.0; n],
        };
    }
    // Camera motion: max of the two cameras.
    let cm: Vec<f32> = (0..n).map(|i| l.camera_motion[i].max(r.camera_motion[i])).collect();
    let cm_base = percentile(&cm, 0.5);
    let moving_thr = (cm_base * 3.0).max(4.0);
    let moving: Vec<bool> = cm.iter().map(|&c| c > moving_thr).collect();

    // First run of >=10 s without camera motion.
    let mut stable_from = 0usize;
    let mut run = 0usize;
    for (i, m) in moving.iter().enumerate() {
        if *m {
            run = 0;
        } else {
            run += 1;
            if run >= 10 {
                stable_from = i + 1 - run;
                break;
            }
        }
    }

    // Activity: average of the two cameras, camera-motion seconds removed.
    let mut act: Vec<f32> = (0..n).map(|i| 0.5 * (l.activity[i] + r.activity[i])).collect();
    for i in 0..n {
        if moving[i] || i < stable_from {
            act[i] = 0.0;
        }
    }
    let sm = smooth(&act, 15);
    let after: Vec<f32> = sm[stable_from..].to_vec();
    let lo = percentile(&after, 0.1);
    let hi = percentile(&after, 0.8);
    let thr = lo + 0.4 * (hi - lo);
    let active: Vec<bool> = sm.iter().enumerate().map(|(i, &a)| i >= stable_from && a > thr).collect();

    // Active spans, merging gaps shorter than 2 minutes (stoppages, injuries).
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < n {
        if active[i] {
            let s = i;
            while i < n && active[i] {
                i += 1;
            }
            spans.push((s, i));
        } else {
            i += 1;
        }
    }
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for sp in spans {
        if let Some(last) = merged.last_mut()
            && sp.0 - last.1 < 120
        {
            last.1 = sp.1;
            continue;
        }
        merged.push(sp);
    }
    // The match = from the first long span to the last long span; a long
    // gap (>=5 min) between two long spans is half-time.
    let long: Vec<(usize, usize)> = merged.iter().copied().filter(|(a, b)| b - a >= 300).collect();
    let (start, end, half_time) = match (long.first(), long.last()) {
        (Some(f), Some(l)) => {
            let ht = long
                .windows(2)
                .map(|w| (w[0].1, w[1].0))
                .filter(|(a, b)| b - a >= 300)
                .max_by_key(|(a, b)| b - a);
            (f.0, l.1, ht)
        }
        _ => {
            // No long span: take the longest one we have, else everything.
            match merged.iter().max_by_key(|(a, b)| b - a) {
                Some(&(a, b)) => (a, b, None),
                None => (stable_from, n, None),
            }
        }
    };
    // Smoothing (15 s half window) shifts edges; pull them back a little.
    let start = start.saturating_sub(5).max(stable_from);
    let end = (end + 5).min(n);

    let contrast = if hi > 0.0 { ((hi - lo) / hi).clamp(0.0, 1.0) } else { 0.0 };
    let len_ok = ((end - start) as f64 / 1800.0).min(1.0); // a half is ~45 min
    let confidence = (0.3 + 0.5 * contrast as f64) * (0.5 + 0.5 * len_ok);
    let explanation = format!(
        "Cameras steady from {}; play detected {} - {}{}.",
        fmt_t(stable_from as f64),
        fmt_t(start as f64),
        fmt_t(end as f64),
        half_time
            .map(|(a, b)| format!(" (break {} - {})", fmt_t(a as f64), fmt_t(b as f64)))
            .unwrap_or_default()
    );
    Suggestion {
        stable_from: stable_from as f64,
        start: start as f64,
        end: end as f64,
        half_time: half_time.map(|(a, b)| (a as f64, b as f64)),
        confidence: confidence.clamp(0.0, 1.0),
        explanation,
        activity: sm,
    }
}

/// mm:ss / h:mm:ss.
pub fn fmt_t(t: f64) -> String {
    let s = t.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth(n: usize, play: (usize, usize), handling: (usize, usize), seed: u32) -> Signals {
        let mut s = Signals::default();
        let mut x = seed;
        for i in 0..n {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let jitter = (x >> 24) as f32 / 255.0;
            let cm = if i >= handling.0 && i < handling.1 { 25.0 } else { 1.0 + jitter };
            let act = if i >= play.0 && i < play.1 { 6.0 + 2.0 * jitter } else { 1.0 + jitter };
            s.camera_motion.push(cm);
            s.activity.push(act);
        }
        s
    }

    #[test]
    fn finds_match_after_setup() {
        // 10 min pre-match with 40 s of phone handling, 45 min half, 5 min after.
        let n = 3600;
        let l = synth(n, (600, 3300), (20, 60), 1);
        let r = synth(n, (600, 3300), (30, 70), 2);
        let s = suggest_from_signals(&l, &r);
        assert!(s.stable_from >= 70.0 && s.stable_from < 100.0, "{s:?}");
        assert!((s.start - 600.0).abs() <= 30.0, "start {}", s.start);
        assert!((s.end - 3300.0).abs() <= 30.0, "end {}", s.end);
        assert!(s.half_time.is_none());
    }

    #[test]
    fn detects_half_time_gap() {
        let n = 6600;
        let mut l = synth(n, (300, 3000), (0, 0), 3);
        let r = synth(n, (300, 3000), (0, 0), 4);
        // Second half 3900..6300.
        for i in 3900..6300 {
            l.activity[i] = 7.0;
        }
        let mut r2 = r.clone();
        for i in 3900..6300 {
            r2.activity[i] = 7.0;
        }
        let s = suggest_from_signals(&l, &r2);
        let (a, b) = s.half_time.expect("half time");
        assert!((a - 3000.0).abs() < 60.0 && (b - 3900.0).abs() < 60.0, "{s:?}");
        assert!((s.end - 6300.0).abs() <= 30.0);
    }

    #[test]
    fn time_format() {
        assert_eq!(fmt_t(65.0), "1:05");
        assert_eq!(fmt_t(3725.0), "1:02:05");
    }
}
