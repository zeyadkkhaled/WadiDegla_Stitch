//! Suggest where the match starts and ends (never trims by itself).
//!
//! Works on a small proxy: key frames only, 1 frame/second, 192x108 grey,
//! for each camera on the match timeline. Signals per second:
//!
//! * **Camera motion**: median over a 4x4 grid of block differences between
//!   consecutive frames. When a phone is picked up or re-aimed every block
//!   changes; players running only change a few blocks.
//! * **Play activity**: mean absolute difference over the lower 3/4 of the
//!   frame (where the pitch is).
//!
//! Decision:
//! 1. Camera-motion *events* are found. An event is a **re-aim** when the
//!    picture before and after differs (the framing changed) and a **bump**
//!    when it returns to the same framing (someone walked past, a knock).
//! 2. Re-aims split the recording; the longest steady stretch is where both
//!    cameras are usable ("stable from").
//! 3. Inside it, quiet lead-in / tail (activity below 40 % of the stretch's
//!    median for >= 2 min, e.g. before kick-off or after the whistle) is
//!    trimmed, and a quiet gap of >= 8 min is offered as half-time.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::media;
use crate::sync::Timeline;

const PW: u32 = 192;
const PH: u32 = 108;
/// Thumbnail grid kept per second for before/after comparisons.
const TW: u32 = 48;
const TH: u32 = 27;

/// Per-second signals for one camera.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Signals {
    /// Camera-motion score per second.
    pub camera_motion: Vec<f32>,
    /// Play-activity score per second.
    pub activity: Vec<f32>,
    /// 48x27 grey thumbnails per second (not serialised).
    #[serde(skip)]
    pub thumbs: Vec<Vec<u8>>,
}

/// Suggestion returned to the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    /// First second where both cameras are steady (timeline seconds).
    pub stable_from: f64,
    /// Last steady second (timeline seconds).
    #[serde(default)]
    pub stable_until: f64,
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
    /// Camera-motion events (start, end, is_reaim) in timeline seconds.
    #[serde(default)]
    pub events: Vec<(f64, f64, bool)>,
}

/// Compute per-second signals for one video between `start` and `start+dur`.
pub fn signals(video: &Path, start: f64, dur: f64, cancel: &AtomicBool) -> Result<Signals> {
    let mut prev: Option<Vec<u8>> = None;
    let mut s = Signals::default();
    media::decode_gray_proxy(video, start, Some(dur), 1.0, PW, PH, true, cancel, |_, px| {
        if let Some(p) = &prev {
            let (cm, act) = frame_scores(p, px, PW, PH);
            s.camera_motion.push(cm);
            s.activity.push(act);
        } else {
            s.camera_motion.push(0.0);
            s.activity.push(0.0);
        }
        s.thumbs.push(shrink(px, PW, PH, TW, TH));
        prev = Some(px.to_vec());
    })?;
    Ok(s)
}

fn shrink(px: &[u8], w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
    let (fx, fy) = (w / tw, h / th);
    let mut out = Vec::with_capacity((tw * th) as usize);
    for ty in 0..th {
        for tx in 0..tw {
            let mut s = 0u32;
            for y in ty * fy..(ty + 1) * fy {
                for x in tx * fx..(tx + 1) * fx {
                    s += px[(y * w + x) as usize] as u32;
                }
            }
            out.push((s / (fx * fy)) as u8);
        }
    }
    out
}

/// (camera motion, activity) between two frames of size w x h.
fn frame_scores(a: &[u8], b: &[u8], w: u32, h: u32) -> (f32, f32) {
    let (bw, bh) = (w / 4, h / 4);
    let mut blocks = Vec::with_capacity(16);
    for by in 0..4 {
        for bx in 0..4 {
            let mut sum = 0f32;
            for y in by * bh..(by + 1) * bh {
                for x in bx * bw..(bx + 1) * bw {
                    let i = (y * w + x) as usize;
                    sum += (a[i] as f32 - b[i] as f32).abs();
                }
            }
            blocks.push(sum / (bw * bh) as f32);
        }
    }
    blocks.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let camera_motion = 0.5 * (blocks[7] + blocks[8]);
    let mut sum = 0f32;
    let mut n = 0f32;
    for y in h / 4..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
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

/// Runs of `true` as half-open ranges.
fn runs(flags: &[bool]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < flags.len() {
        if flags[i] {
            let s = i;
            while i < flags.len() && flags[i] {
                i += 1;
            }
            out.push((s, i));
        } else {
            i += 1;
        }
    }
    out
}

/// Block-median difference between two thumbnails.
fn thumb_diff(a: &[u8], b: &[u8]) -> f32 {
    frame_scores(a, b, TW, TH).0
}

/// Pure decision logic (unit-tested).
pub fn suggest_from_signals(l: &Signals, r: &Signals) -> Suggestion {
    let n = l.activity.len().min(r.activity.len());
    if n < 30 {
        return Suggestion {
            stable_from: 0.0,
            stable_until: n as f64,
            start: 0.0,
            end: n as f64,
            half_time: None,
            confidence: 0.0,
            explanation: "Recording too short to analyse; using the whole overlap.".into(),
            activity: vec![0.0; n],
            events: Vec::new(),
        };
    }

    // --- 1. camera-motion events -------------------------------------
    let thr_for = |cm: &[f32]| (percentile(&cm[..n], 0.5) * 4.0).max(3.0);
    let (lt, rt) = (thr_for(&l.camera_motion), thr_for(&r.camera_motion));
    let moving: Vec<bool> = (0..n)
        .map(|i| l.camera_motion[i] > lt || r.camera_motion[i] > rt)
        .collect();
    // Merge motion seconds closer than 5 s into one event.
    let mut events: Vec<(usize, usize)> = Vec::new();
    for (s, e) in runs(&moving) {
        match events.last_mut() {
            Some(last) if s - last.1 < 5 => last.1 = e,
            _ => events.push((s, e)),
        }
    }
    // Re-aim or bump? Compare the picture 3 s before and 3 s after.
    let reaim = |s: usize, e: usize| -> bool {
        let b = s.saturating_sub(3);
        let a = (e + 3).min(n - 1);
        let cam = |sig: &Signals, thr: f32| -> bool {
            match (sig.thumbs.get(b), sig.thumbs.get(a)) {
                (Some(x), Some(y)) => thumb_diff(x, y) > thr * 0.5,
                _ => true, // no pictures: be safe, treat as re-aim
            }
        };
        // At the very start / end of the recording there is nothing to
        // return to: handling there always ends / starts usable footage.
        s < 3 || e + 3 >= n || cam(l, lt) || cam(r, rt)
    };
    let classified: Vec<(usize, usize, bool)> = events.iter().map(|&(s, e)| (s, e, reaim(s, e))).collect();

    // --- 2. longest steady stretch between re-aims --------------------
    let mut cuts: Vec<(usize, usize)> = classified.iter().filter(|e| e.2).map(|e| (e.0, e.1)).collect();
    cuts.sort();
    let mut stretches: Vec<(usize, usize)> = Vec::new();
    let mut cursor = 0usize;
    for (s, e) in &cuts {
        if *s > cursor {
            stretches.push((cursor, *s));
        }
        cursor = cursor.max(*e);
    }
    if cursor < n {
        stretches.push((cursor, n));
    }
    let (a, b) = stretches.iter().copied().max_by_key(|(s, e)| e - s).unwrap_or((0, n));

    // --- 3. activity: quiet lead-in / tail / half-time ----------------
    // Bump seconds are replaced by the neighbourhood median so a knock does
    // not look like play.
    let raw: Vec<f32> = (0..n).map(|i| 0.5 * (l.activity[i] + r.activity[i])).collect();
    let med_all = percentile(&raw[a..b], 0.5);
    let act: Vec<f32> = (0..n).map(|i| if moving[i] { med_all } else { raw[i] }).collect();
    // Smooth only inside the steady stretch so handling never leaks in.
    let mut sm = vec![0f32; n];
    sm[a..b].copy_from_slice(&smooth(&act[a..b], 30));
    let med = percentile(&sm[a..b], 0.5).max(1e-3);
    let quiet: Vec<bool> = (0..n).map(|i| i < a || i >= b || sm[i] < 0.4 * med).collect();
    let quiet_runs: Vec<(usize, usize)> = runs(&quiet[a..b]).into_iter().map(|(s, e)| (s + a, e + a)).collect();

    let mut start = a;
    let mut end = b;
    if let Some(&(s, e)) = quiet_runs.first()
        && s == a
        && e - s >= 120
        && e < b
    {
        start = e;
    }
    if let Some(&(s, e)) = quiet_runs.last()
        && e == b
        && e - s >= 120
        && s > start
    {
        end = s;
    }
    let half_time = quiet_runs
        .iter()
        .copied()
        .filter(|&(s, e)| s > start && e < end && e - s >= 480)
        .max_by_key(|(s, e)| e - s);

    // Small margins so the whistle is not clipped.
    let start = start.saturating_sub(if start > a { 10 } else { 0 }).max(a);
    let end = (end + if end < b { 10 } else { 0 }).min(b);

    // Confidence: long steady coverage, clear transitions.
    let coverage = (b - a) as f64 / n as f64;
    let quiet_contrast = {
        let q: Vec<f32> = (a..b).filter(|&i| quiet[i]).map(|i| sm[i]).collect();
        if q.is_empty() {
            0.6 // no quiet parts at all: play throughout, likely fine
        } else {
            (1.0 - (percentile(&q, 0.5) / med) as f64).clamp(0.0, 1.0)
        }
    };
    let confidence = (0.35 + 0.4 * coverage + 0.25 * quiet_contrast).clamp(0.0, 1.0);

    let reaims = classified.iter().filter(|e| e.2).count();
    let bumps = classified.len() - reaims;
    let mut explanation = format!(
        "Both cameras steady {} - {}; suggested match {} - {}",
        fmt_t(a as f64),
        fmt_t(b as f64),
        fmt_t(start as f64),
        fmt_t(end as f64)
    );
    if let Some((x, y)) = half_time {
        explanation.push_str(&format!("; possible half-time {} - {}", fmt_t(x as f64), fmt_t(y as f64)));
    }
    explanation.push_str(&format!(
        ". {} camera re-aim(s), {} brief bump(s) detected.",
        reaims, bumps
    ));
    if start == a && end == b {
        explanation.push_str(" Play seems to run through the whole steady part.");
    }

    Suggestion {
        stable_from: a as f64,
        stable_until: b as f64,
        start: start as f64,
        end: end as f64,
        half_time: half_time.map(|(x, y)| (x as f64, y as f64)),
        confidence,
        explanation,
        activity: sm,
        events: classified.iter().map(|&(s, e, r)| (s as f64, e as f64, r)).collect(),
    }
}

/// Where a preview of `len` seconds should start: the first time at or after `from`
/// inside `lo..hi` that lies in the steady part and clear of bumps / re-aims (1 s
/// margin); if there is none, the start of the longest clear stretch.
pub fn steady_point(sug: &Suggestion, from: f64, len: f64, lo: f64, hi: f64) -> f64 {
    let s_lo = lo.max(sug.stable_from.min(hi));
    let s_hi = if sug.stable_until > s_lo { hi.min(sug.stable_until) } else { hi };
    // Clear stretches between camera-motion events.
    let mut ev: Vec<(f64, f64)> = sug.events.iter().map(|e| (e.0 - 1.0, e.1 + 1.0)).collect();
    ev.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut gaps = Vec::new();
    let mut cur = s_lo;
    for (a, b) in ev {
        if a > cur {
            gaps.push((cur, a.min(s_hi)));
        }
        cur = cur.max(b);
        if cur >= s_hi {
            break;
        }
    }
    if cur < s_hi {
        gaps.push((cur, s_hi));
    }
    gaps.retain(|g| g.1 > g.0);
    let from = from.max(s_lo);
    if let Some(g) = gaps.iter().find(|g| g.1 - from.max(g.0) >= len) {
        return from.max(g.0);
    }
    gaps.iter()
        .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))
        .map(|g| g.0)
        .unwrap_or(from.clamp(lo, hi))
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
mod steady_tests {
    use super::*;
    fn sug(events: Vec<(f64, f64, bool)>) -> Suggestion {
        Suggestion { stable_from: 20.0, stable_until: 5000.0, start: 25.0, end: 5000.0, half_time: None, confidence: 1.0, explanation: String::new(), activity: vec![], events }
    }
    #[test]
    fn skips_unstable_start_and_bumps() {
        // Unstable until 20 s: never start at 0.
        assert_eq!(steady_point(&sug(vec![]), 0.0, 60.0, 0.0, 5000.0), 20.0);
        // Bump at 30-33 s: a 60 s preview from 25 s starts after it (+1 s margin).
        assert_eq!(steady_point(&sug(vec![(30.0, 33.0, false)]), 25.0, 60.0, 0.0, 5000.0), 34.0);
        // A short gap before a re-aim is skipped too.
        assert_eq!(steady_point(&sug(vec![(50.0, 52.0, true), (100.0, 101.0, false)]), 25.0, 60.0, 0.0, 5000.0), 102.0);
        // Nothing long enough: the longest clear stretch.
        assert_eq!(steady_point(&sug(vec![(40.0, 41.0, false)]), 25.0, 60.0, 0.0, 90.0), 42.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Synthetic camera: `play` = high activity range, `handling` = camera
    /// motion range; `reaim_at` changes the framing (thumbnail) from then on.
    fn synth(n: usize, play: (usize, usize), handling: &[(usize, usize)], reaim_at: Option<usize>, seed: u32) -> Signals {
        let mut s = Signals::default();
        let mut x = seed;
        for i in 0..n {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let jitter = (x >> 24) as f32 / 255.0;
            let moving = handling.iter().any(|&(a, b)| i >= a && i < b);
            let cm = if moving { 25.0 } else { 0.3 + 0.2 * jitter };
            let act = if i >= play.0 && i < play.1 { 6.0 + 2.0 * jitter } else { 1.0 + jitter };
            s.camera_motion.push(cm);
            s.activity.push(act);
            let framing = if reaim_at.is_some_and(|r| i >= r) { 200u8 } else { 60u8 };
            let pic = if moving { 128 } else { framing };
            s.thumbs.push(vec![pic; (TW * TH) as usize]);
        }
        s
    }

    #[test]
    fn finds_match_after_setup() {
        // 10 min pre-match with 40 s of phone handling, 45 min half, 5 min after.
        let n = 3600;
        let l = synth(n, (600, 3300), &[(0, 40)], Some(40), 1);
        let r = synth(n, (600, 3300), &[(0, 50)], Some(50), 2);
        let s = suggest_from_signals(&l, &r);
        assert!(s.stable_from >= 50.0 && s.stable_from < 70.0, "{s:?}");
        assert!((s.start - 600.0).abs() <= 30.0, "start {}", s.start);
        assert!((s.end - 3300.0).abs() <= 30.0, "end {}", s.end);
        assert!(s.half_time.is_none());
    }

    #[test]
    fn detects_half_time_gap() {
        let n = 6600;
        let mut l = synth(n, (300, 3000), &[], None, 3);
        let mut r = synth(n, (300, 3000), &[], None, 4);
        for i in 3900..6300 {
            l.activity[i] = 7.0;
            r.activity[i] = 7.0;
        }
        let s = suggest_from_signals(&l, &r);
        let (a, b) = s.half_time.expect("half time");
        assert!((a - 3000.0).abs() < 60.0 && (b - 3900.0).abs() < 60.0, "{s:?}");
        assert!((s.end - 6300.0).abs() <= 30.0, "{s:?}");
    }

    #[test]
    fn play_throughout_with_reaim_bump_and_pickup() {
        // Match already running. Left placed (0-60 s), right re-aimed at
        // 150-160 s, someone bumps the left phone at 250 s (framing returns),
        // right phone picked up at 2200 s.
        let n = 2210;
        let l = synth(n, (0, n), &[(0, 60), (250, 256)], Some(60), 5);
        let r = synth(n, (0, n), &[(150, 160), (2200, 2210)], Some(160), 6);
        let s = suggest_from_signals(&l, &r);
        assert!((s.start - 160.0).abs() <= 30.0, "{s:?}");
        assert!((s.end - 2200.0).abs() <= 30.0, "{s:?}");
        assert!(s.half_time.is_none(), "{s:?}");
        assert_eq!(s.events.iter().filter(|e| !e.2).count(), 1, "bump not a re-aim: {:?}", s.events);
    }

    #[test]
    fn time_format() {
        assert_eq!(fmt_t(65.0), "1:05");
        assert_eq!(fmt_t(3725.0), "1:02:05");
    }
}
