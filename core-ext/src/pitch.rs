//! Automatic pitch detection: a suggested field outline per camera from the
//! green area of a few frames. The user confirms or redraws it.
//!
//! Per frame (downscaled to 320 px wide) a pixel is "pitch" when it is
//! green-ish (hue 55-175°, some saturation, not too dark / bright). Votes
//! over several frames remove moving players, a closing step fills the
//! lines, the largest connected region is kept, and its convex hull
//! (simplified to <= 12 points) is the outline.

use std::path::Path;

use anyhow::{Result, anyhow};
use reco_core::calibration::FieldRoi;
use reco_core::source::YuvFrame;
use reco_io::ffmpeg::decoder::VideoDecoder;

use crate::sync::Timeline;

const W: usize = 320;

fn to_rgb(f: &YuvFrame, x: usize, y: usize) -> (f32, f32, f32) {
    let w = f.width as usize;
    let cw = w.div_ceil(2);
    let yy = (f.y[y * w + x] as f32 - 16.0) / 219.0;
    let ci = (y / 2) * cw + x / 2;
    let u = (f.u[ci] as f32 - 128.0) / 224.0;
    let v = (f.v[ci] as f32 - 128.0) / 224.0;
    (
        (yy + 1.5748 * v).clamp(0.0, 1.0),
        (yy - 0.1873 * u - 0.4681 * v).clamp(0.0, 1.0),
        (yy + 1.8556 * u).clamp(0.0, 1.0),
    )
}

/// Is this colour artificial / natural turf?
pub fn is_pitch_colour(r: f32, g: f32, b: f32) -> bool {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    if max < 0.08 || max > 0.9 || max != g {
        return false;
    }
    let sat = (max - min) / max;
    if sat < 0.12 {
        return false;
    }
    // Hue in degrees (green dominant).
    let hue = 60.0 * ((b - r) / (max - min)) + 120.0;
    (55.0..=175.0).contains(&hue)
}

/// Green mask (h rows of W) for one frame.
fn mask(f: &YuvFrame) -> (Vec<bool>, usize) {
    let h = (f.height as usize * W / f.width as usize).max(1);
    let mut m = vec![false; W * h];
    for y in 0..h {
        let sy = y * f.height as usize / h;
        for x in 0..W {
            let sx = x * f.width as usize / W;
            let (r, g, b) = to_rgb(f, sx, sy);
            m[y * W + x] = is_pitch_colour(r, g, b);
        }
    }
    (m, h)
}

fn dilate(m: &[bool], h: usize, r: i32, val: bool) -> Vec<bool> {
    let mut out = vec![!val; m.len()];
    for y in 0..h as i32 {
        for x in 0..W as i32 {
            let mut hit = false;
            'n: for dy in -r..=r {
                for dx in -r..=r {
                    let (xx, yy) = (x + dx, y + dy);
                    if xx >= 0 && yy >= 0 && xx < W as i32 && yy < h as i32 && m[yy as usize * W + xx as usize] == val {
                        hit = true;
                        break 'n;
                    }
                }
            }
            out[y as usize * W + x as usize] = if hit { val } else { !val };
        }
    }
    out
}

fn largest_component(m: &[bool], h: usize) -> Vec<(usize, usize)> {
    let mut seen = vec![false; m.len()];
    let mut best: Vec<(usize, usize)> = Vec::new();
    for start in 0..m.len() {
        if !m[start] || seen[start] {
            continue;
        }
        let mut comp = Vec::new();
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % W, i / W);
            comp.push((x, y));
            let mut push = |j: usize| {
                if m[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                push(i - 1);
            }
            if x + 1 < W {
                push(i + 1);
            }
            if y > 0 {
                push(i - W);
            }
            if y + 1 < h {
                push(i + W);
            }
        }
        if comp.len() > best.len() {
            best = comp;
        }
    }
    best
}

/// Convex hull (monotone chain), counter-clockwise.
pub fn convex_hull(mut pts: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut lower: Vec<(f64, f64)> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(f64, f64)> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Reduce a closed polygon to at most `n` points by repeatedly removing the
/// vertex whose removal changes the area least.
pub fn simplify(mut poly: Vec<(f64, f64)>, n: usize) -> Vec<(f64, f64)> {
    while poly.len() > n {
        let k = poly.len();
        let (mut best, mut best_a) = (0, f64::MAX);
        for i in 0..k {
            let a = poly[(i + k - 1) % k];
            let b = poly[i];
            let c = poly[(i + 1) % k];
            let area = ((b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)).abs();
            if area < best_a {
                best_a = area;
                best = i;
            }
        }
        poly.remove(best);
    }
    poly
}

/// Closed pitch mask (votes over frames, gaps closed) at analysis width.
fn pitch_mask(frames: &[YuvFrame]) -> Option<(Vec<bool>, usize)> {
    let first = frames.first()?;
    let h = (first.height as usize * W / first.width as usize).max(1);
    let mut votes = vec![0u32; W * h];
    for f in frames {
        let (m, mh) = mask(f);
        if mh != h {
            continue;
        }
        for (v, b) in votes.iter_mut().zip(m) {
            *v += b as u32;
        }
    }
    let need = (frames.len() as u32).div_ceil(2);
    let m: Vec<bool> = votes.iter().map(|&v| v >= need).collect();
    Some((dilate(&dilate(&m, h, 3, true), h, 3, false), h))
}

/// Boundary pixels of the pitch area (normalised 0..1), for snapping outline
/// points in the editor (every 2nd boundary pixel).
pub fn edges(frames: &[YuvFrame]) -> Vec<[f64; 2]> {
    let Some((m, h)) = pitch_mask(frames) else { return Vec::new() };
    let comp = largest_component(&m, h);
    let mut inside = vec![false; m.len()];
    for &(x, y) in &comp {
        inside[y * W + x] = true;
    }
    let mut out = Vec::new();
    for (k, &(x, y)) in comp.iter().enumerate() {
        let edge = x == 0
            || y == 0
            || x + 1 == W
            || y + 1 == h
            || !inside[y * W + x - 1]
            || !inside[y * W + x + 1]
            || !inside[(y - 1) * W + x]
            || !inside[(y + 1) * W + x];
        if edge && k % 2 == 0 {
            out.push([(x as f64 + 0.5) / W as f64, (y as f64 + 0.5) / h as f64]);
        }
    }
    out
}

/// Outline of the green area across `frames` (normalised coordinates), or
/// `None` when no convincing pitch was found.
pub fn outline(frames: &[YuvFrame]) -> Option<Vec<[f64; 2]>> {
    let (closed, h) = pitch_mask(frames)?;
    let comp = largest_component(&closed, h);
    if comp.len() < W * h / 20 {
        return None; // less than 5 % of the picture: not a pitch
    }
    let hull = convex_hull(comp.iter().map(|&(x, y)| (x as f64 / W as f64, y as f64 / h as f64)).collect());
    let poly = simplify(hull, 12);
    (poly.len() >= 3).then(|| poly.into_iter().map(|(x, y)| [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]).collect())
}

/// Detect the pitch outline on both cameras (3 frames spread over the match).
pub fn detect(left: &Path, right: &Path, tl: &Timeline, start: f64, end: f64) -> Result<FieldRoi> {
    detect_with_edges(left, right, tl, start, end).map(|(r, _)| r)
}

/// [`detect`] plus the pitch boundary of each camera (for snapping).
pub fn detect_with_edges(left: &Path, right: &Path, tl: &Timeline, start: f64, end: f64) -> Result<(FieldRoi, [Vec<[f64; 2]>; 2])> {
    reco_io::init();
    let mut grab = |path: &Path, map: &dyn Fn(f64) -> f64| -> Result<Vec<YuvFrame>> {
        let mut d = VideoDecoder::open(path).map_err(|e| anyhow!("{e}"))?;
        let fps = d.fps();
        let mut out = Vec::new();
        for i in 0..3 {
            let t = map(start + (end - start) * (i as f64 + 0.5) / 3.0);
            d.seek_to_secs(t.max(0.0)).map_err(|e| anyhow!("{e}"))?;
            while let Some(f) = d.next_frame().map_err(|e| anyhow!("{e}"))? {
                if f.timestamp_us as f64 / 1e6 >= t - 0.5 / fps {
                    out.push(f);
                    break;
                }
            }
        }
        Ok(out)
    };
    let lf = grab(left, &|t| tl.to_left(t))?;
    let rf = grab(right, &|t| tl.to_right(t))?;
    let l = outline(&lf).ok_or_else(|| anyhow!("no pitch found in the left camera"))?;
    let r = outline(&rf).ok_or_else(|| anyhow!("no pitch found in the right camera"))?;
    Ok((FieldRoi { left: l, right: r }, [edges(&lf), edges(&rf)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turf_colours() {
        assert!(is_pitch_colour(0.20, 0.35, 0.18)); // artificial turf
        assert!(is_pitch_colour(0.25, 0.45, 0.20)); // grass in sun
        assert!(!is_pitch_colour(0.4, 0.6, 0.9)); // sky
        assert!(!is_pitch_colour(0.8, 0.7, 0.5)); // sand / buildings
        assert!(!is_pitch_colour(0.5, 0.5, 0.5)); // grey railing
    }

    #[test]
    fn hull_and_simplify() {
        let pts = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.5, 0.5), (0.5, 0.0)];
        let h = convex_hull(pts);
        assert_eq!(h.len(), 4);
        let s = simplify(vec![(0.0, 0.0), (0.5, 0.001), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)], 4);
        assert_eq!(s.len(), 4);
        assert!(!s.contains(&(0.5, 0.001)));
    }

    fn frame(w: u32, h: u32, f: impl Fn(u32, u32) -> (u8, u8, u8)) -> YuvFrame {
        let mut y = vec![0u8; (w * h) as usize];
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let mut u = vec![128u8; (cw * ch) as usize];
        let mut v = vec![128u8; (cw * ch) as usize];
        for yy in 0..h {
            for xx in 0..w {
                let (a, b, c) = f(xx, yy);
                y[(yy * w + xx) as usize] = a;
                u[((yy / 2) * cw + xx / 2) as usize] = b;
                v[((yy / 2) * cw + xx / 2) as usize] = c;
            }
        }
        YuvFrame { y, u, v, width: w, height: h, timestamp_us: 0 }
    }

    #[test]
    fn finds_green_band() {
        // Green band in the middle third (Y=90, U=110, V=110 -> green), sky above, grey below.
        let f = frame(640, 360, |_, y| if (120..240).contains(&y) { (90, 110, 110) } else if y < 120 { (170, 150, 118) } else { (120, 128, 128) });
        let o = outline(&[f.clone(), f.clone(), f]).expect("outline");
        let ys: Vec<f64> = o.iter().map(|p| p[1]).collect();
        let (mn, mx) = (ys.iter().cloned().fold(1.0, f64::min), ys.iter().cloned().fold(0.0, f64::max));
        assert!((mn - 1.0 / 3.0).abs() < 0.03 && (mx - 2.0 / 3.0).abs() < 0.03, "{o:?}");
    }
}
