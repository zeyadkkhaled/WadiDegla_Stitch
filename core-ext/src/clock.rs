//! Match clock / score bug burned into exported videos.
//!
//! The clock is anchored to the match timeline: "at timeline second `t` the
//! clock reads `r`". Kick-off detection gives `t` with `r = 0`; the user can
//! also type "at this frame the clock reads 12:34". The second half has its
//! own anchor (default reading = one half length). Over time the clock stops
//! at the half length and shows added time as "45:00 +2".
//!
//! Drawing happens on the CPU on the final NV12 frame (engine patch 5), so it
//! costs one small blend per frame and no extra encode pass.

use std::collections::HashMap;

use fontdue::{Font, FontSettings};
use serde::{Deserialize, Serialize};

/// Where the score bug sits.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    /// Top left (default, like TV).
    #[default]
    TopLeft,
    /// Top right.
    TopRight,
    /// Bottom left.
    BottomLeft,
    /// Bottom right.
    BottomRight,
}

/// Clock anchor: at timeline second `t` the clock reads `reading` seconds.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Anchor {
    /// Match timeline second.
    pub t: f64,
    /// Clock reading there (seconds).
    pub reading: f64,
}

/// Everything about the overlay (stored with the match).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ClockOptions {
    /// Burn the clock into exports.
    pub enabled: bool,
    /// First-half anchor (kick-off).
    pub first: Option<Anchor>,
    /// Second-half anchor (second-half kick-off); None = the clock keeps
    /// running from the first anchor.
    pub second: Option<Anchor>,
    /// Length of one half in minutes (45 by default; youth games are shorter).
    pub half_minutes: u32,
    /// Short team names.
    pub home: String,
    /// Short team names.
    pub away: String,
    /// Score.
    pub home_score: u32,
    /// Score.
    pub away_score: u32,
    /// Show the team names / score box (otherwise only the clock).
    pub show_score: bool,
    /// Position.
    pub corner: Corner,
    /// Size relative to the default (0.5-2).
    pub scale: f32,
    /// Opacity 0-1.
    pub opacity: f32,
}

impl Default for ClockOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            first: None,
            second: None,
            half_minutes: 45,
            home: "WAD".into(),
            away: "AWY".into(),
            home_score: 0,
            away_score: 0,
            show_score: true,
            corner: Corner::TopLeft,
            scale: 1.0,
            opacity: 0.92,
        }
    }
}

/// The clock text at a timeline second, e.g. "12:34", "45:00 +2", "67:10".
pub fn clock_text(o: &ClockOptions, t: f64) -> String {
    let half = o.half_minutes.max(1) as f64 * 60.0;
    let (anchor, start, cap) = match (o.first, o.second) {
        (_, Some(s)) if t >= s.t => (s, half, 2.0 * half),
        (Some(f), _) => (f, 0.0, half),
        (None, _) => return "00:00".into(),
    };
    let secs = (t - anchor.t + anchor.reading).max(start);
    if secs >= cap {
        let extra = ((secs - cap) / 60.0).floor() as u64 + 1;
        format!("{} +{extra}", mmss(cap))
    } else {
        mmss(secs)
    }
}

fn mmss(s: f64) -> String {
    let s = s.max(0.0).floor() as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Wadi Degla crest colours (same as the app theme): yellow #FAD900, near-black #100F08.
const YELLOW: [u8; 3] = [0xFA, 0xD9, 0x00];
const BLACK: [u8; 3] = [0x10, 0x0F, 0x08];
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];

static FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/DejaVuSans.ttf");

/// An RGBA image (straight alpha).
#[derive(Clone)]
pub struct Rgba {
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
    /// Pixels.
    pub px: Vec<u8>,
}

impl Rgba {
    fn new(w: u32, h: u32) -> Self {
        Self { w, h, px: vec![0; (w * h * 4) as usize] }
    }
    fn fill(&mut self, x0: i32, y0: i32, w: i32, h: i32, c: [u8; 3], a: u8) {
        for y in y0.max(0)..(y0 + h).min(self.h as i32) {
            for x in x0.max(0)..(x0 + w).min(self.w as i32) {
                let i = ((y as u32 * self.w + x as u32) * 4) as usize;
                self.px[i..i + 3].copy_from_slice(&c);
                self.px[i + 3] = a;
            }
        }
    }
}

/// Renders score bugs; caches one image per distinct text.
pub struct BugRenderer {
    font: Font,
    cache: HashMap<String, Rgba>,
}

impl BugRenderer {
    /// Load the bundled font.
    pub fn new() -> Self {
        let font = Font::from_bytes(FONT_BYTES, FontSettings::default()).expect("bundled font");
        Self { font, cache: HashMap::new() }
    }

    fn text_width(&self, s: &str, px: f32) -> f32 {
        s.chars().map(|c| self.font.metrics(c, px).advance_width).sum()
    }

    fn draw_text(&self, img: &mut Rgba, s: &str, px: f32, x: f32, baseline: f32, c: [u8; 3], bold: bool) {
        let mut pen = x;
        for ch in s.chars() {
            let (m, bmp) = self.font.rasterize(ch, px);
            let gx = pen.round() as i32 + m.xmin;
            let gy = baseline.round() as i32 - m.height as i32 - m.ymin;
            for dx in 0..if bold { 2 } else { 1 } {
                for yy in 0..m.height {
                    for xx in 0..m.width {
                        let cov = bmp[yy * m.width + xx];
                        if cov == 0 {
                            continue;
                        }
                        let (px_x, px_y) = (gx + xx as i32 + dx, gy + yy as i32);
                        if px_x < 0 || px_y < 0 || px_x >= img.w as i32 || px_y >= img.h as i32 {
                            continue;
                        }
                        let i = ((px_y as u32 * img.w + px_x as u32) * 4) as usize;
                        let a = cov as f32 / 255.0;
                        for k in 0..3 {
                            img.px[i + k] = (img.px[i + k] as f32 * (1.0 - a) + c[k] as f32 * a).round() as u8;
                        }
                        img.px[i + 3] = img.px[i + 3].max(cov);
                    }
                }
            }
            pen += m.advance_width;
        }
    }

    /// The score bug for one clock text at a given frame height.
    pub fn bug(&mut self, o: &ClockOptions, clock: &str, frame_h: u32) -> &Rgba {
        let key = format!("{clock}|{}|{}|{}|{}|{}|{}|{frame_h}", o.home, o.away, o.home_score, o.away_score, o.show_score, o.scale);
        if !self.cache.contains_key(&key) {
            let img = self.render(o, clock, frame_h);
            if self.cache.len() > 64 {
                self.cache.clear();
            }
            self.cache.insert(key.clone(), img);
        }
        &self.cache[&key]
    }

    fn render(&self, o: &ClockOptions, clock: &str, frame_h: u32) -> Rgba {
        let h = ((frame_h as f32 * 0.05 * o.scale.clamp(0.5, 2.0)).round() as i32).max(18);
        let px = h as f32 * 0.62;
        let pad = (h as f32 * 0.35).round() as i32;
        let baseline = h as f32 * 0.72;
        // Use a fixed-width clock box ("88:88 +8") so the bug doesn't jump.
        let clock_w = self.text_width("88:88 +8", px).max(self.text_width(clock, px)).ceil() as i32 + 2 * pad;
        let (home, away) = (o.home.to_uppercase(), o.away.to_uppercase());
        let score = format!("{}-{}", o.home_score, o.away_score);
        let team_w = |s: &str| self.text_width(s, px).ceil() as i32 + 2 * pad;
        let (hw, sw, aw) = if o.show_score { (team_w(&home), team_w(&score), team_w(&away)) } else { (0, 0, 0) };
        let stripe = (h / 10).max(2);
        let w = hw + sw + aw + clock_w;
        let mut img = Rgba::new(w as u32, (h + stripe) as u32);
        let mut x = 0;
        if o.show_score {
            img.fill(0, 0, hw, h, BLACK, 255);
            self.draw_text(&mut img, &home, px, (x + pad) as f32, baseline, WHITE, true);
            x += hw;
            img.fill(x, 0, sw, h, YELLOW, 255);
            self.draw_text(&mut img, &score, px, (x + pad) as f32, baseline, BLACK, true);
            x += sw;
            img.fill(x, 0, aw, h, BLACK, 255);
            self.draw_text(&mut img, &away, px, (x + pad) as f32, baseline, WHITE, true);
            x += aw;
        }
        img.fill(x, 0, clock_w, h, [0x22, 0x22, 0x22], 255);
        let cw = self.text_width(clock, px);
        self.draw_text(&mut img, clock, px, x as f32 + (clock_w as f32 - cw) / 2.0, baseline, WHITE, false);
        // Club-yellow underline.
        img.fill(0, h, w, stripe, YELLOW, 255);
        img
    }
}

impl Default for BugRenderer {
    fn default() -> Self {
        Self::new()
    }
}

/// Top-left pixel of the bug inside a `w` x `h` frame (`content` = the
/// picture area when letterboxed later, so the bug stays on the picture).
pub fn bug_position(o: &ClockOptions, frame_w: u32, frame_h: u32, bug_w: u32, bug_h: u32) -> (u32, u32) {
    let m = (frame_h as f32 * 0.04).round() as u32;
    let right = frame_w.saturating_sub(bug_w + m);
    let bottom = frame_h.saturating_sub(bug_h + m);
    match o.corner {
        Corner::TopLeft => (m, m),
        Corner::TopRight => (right, m),
        Corner::BottomLeft => (m, bottom),
        Corner::BottomRight => (right, bottom),
    }
}

/// BT.709 limited-range YUV of an sRGB colour.
fn rgb_to_yuv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let u = (b - y) / 1.8556;
    let v = (r - y) / 1.5748;
    (16.0 + 219.0 * y, 128.0 + 224.0 * u, 128.0 + 224.0 * v)
}

/// Alpha-blend an RGBA image into an NV12 frame at (x0, y0).
pub fn blend_nv12(nv12: &mut [u8], w: u32, h: u32, img: &Rgba, x0: u32, y0: u32, opacity: f32) {
    let (w, h) = (w as usize, h as usize);
    let (x0, y0) = (x0 as usize & !1, y0 as usize & !1);
    let uv_base = w * h;
    let iw = img.w as usize;
    let ih = img.h as usize;
    for yy in 0..ih {
        let fy = y0 + yy;
        if fy >= h {
            break;
        }
        for xx in 0..iw {
            let fx = x0 + xx;
            if fx >= w {
                break;
            }
            let i = (yy * iw + xx) * 4;
            let a = img.px[i + 3] as f32 / 255.0 * opacity;
            if a <= 0.0 {
                continue;
            }
            let (y, _, _) = rgb_to_yuv(img.px[i], img.px[i + 1], img.px[i + 2]);
            let d = &mut nv12[fy * w + fx];
            *d = (*d as f32 * (1.0 - a) + y * a).round() as u8;
        }
    }
    // Chroma at half resolution: average the 2x2 block.
    for cy in 0..ih.div_ceil(2) {
        let fy = y0 / 2 + cy;
        if fy >= h / 2 {
            break;
        }
        for cx in 0..iw.div_ceil(2) {
            let fx = x0 / 2 + cx;
            if fx >= w / 2 {
                break;
            }
            let (mut su, mut sv, mut sa, mut n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let (iy, ix) = (cy * 2 + dy, cx * 2 + dx);
                if iy >= ih || ix >= iw {
                    continue;
                }
                let i = (iy * iw + ix) * 4;
                let a = img.px[i + 3] as f32 / 255.0 * opacity;
                let (_, u, v) = rgb_to_yuv(img.px[i], img.px[i + 1], img.px[i + 2]);
                su += u * a;
                sv += v * a;
                sa += a;
                n += 1.0;
            }
            if sa <= 0.0 {
                continue;
            }
            let a = sa / n;
            let (u, v) = (su / sa, sv / sa);
            let o = uv_base + fy * w + fx * 2;
            nv12[o] = (nv12[o] as f32 * (1.0 - a) + u * a).round() as u8;
            nv12[o + 1] = (nv12[o + 1] as f32 * (1.0 - a) + v * a).round() as u8;
        }
    }
}

/// Render the bug into an RGB still (for the Export preview).
pub fn preview_on_rgb(o: &ClockOptions, img: &mut image::RgbImage, t: f64) {
    let mut r = BugRenderer::new();
    let (w, h) = img.dimensions();
    let bug = r.bug(o, &clock_text(o, t), h).clone();
    let (x0, y0) = bug_position(o, w, h, bug.w, bug.h);
    for y in 0..bug.h {
        for x in 0..bug.w {
            let (fx, fy) = (x0 + x, y0 + y);
            if fx >= w || fy >= h {
                continue;
            }
            let i = ((y * bug.w + x) * 4) as usize;
            let a = bug.px[i + 3] as f32 / 255.0 * o.opacity;
            let p = img.get_pixel_mut(fx, fy);
            for k in 0..3 {
                p.0[k] = (p.0[k] as f32 * (1.0 - a) + bug.px[i + k] as f32 * a).round() as u8;
            }
        }
    }
}

/// Draw the bug on a JPEG (Export preview); returns a new JPEG.
pub fn overlay_jpeg(jpeg: &[u8], o: &ClockOptions, t: f64) -> anyhow::Result<Vec<u8>> {
    let mut img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)?.to_rgb8();
    preview_on_rgb(o, &mut img, t);
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&img)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> ClockOptions {
        ClockOptions {
            enabled: true,
            first: Some(Anchor { t: 100.0, reading: 0.0 }),
            second: Some(Anchor { t: 4000.0, reading: 2700.0 }),
            ..Default::default()
        }
    }

    #[test]
    fn clock_runs_caps_and_restarts() {
        let o = opts();
        assert_eq!(clock_text(&o, 50.0), "00:00");
        assert_eq!(clock_text(&o, 100.0 + 754.0), "12:34");
        assert_eq!(clock_text(&o, 100.0 + 2700.0), "45:00 +1");
        assert_eq!(clock_text(&o, 100.0 + 2700.0 + 61.0), "45:00 +2");
        assert_eq!(clock_text(&o, 4000.0 + 600.0), "55:00");
        assert_eq!(clock_text(&o, 4000.0 + 2700.0 + 5.0), "90:00 +1");
    }

    #[test]
    fn manual_reading_and_custom_half() {
        let o = ClockOptions {
            first: Some(Anchor { t: 1000.0, reading: 754.0 }),
            half_minutes: 35,
            ..Default::default()
        };
        assert_eq!(clock_text(&o, 1000.0), "12:34");
        assert_eq!(clock_text(&o, 1000.0 + 35.0 * 60.0 - 754.0), "35:00 +1");
    }

    #[test]
    fn bug_draws_into_nv12() {
        let o = opts();
        let mut r = BugRenderer::new();
        let bug = r.bug(&o, "12:34", 1080).clone();
        assert!(bug.w > 200 && bug.h > 40);
        let (w, h) = (1920u32, 1080u32);
        let mut f = vec![16u8; (w * h * 3 / 2) as usize];
        f[(w * h) as usize..].fill(128);
        blend_nv12(&mut f, w, h, &bug, 40, 40, 1.0);
        let lit = f[..(w * h) as usize].iter().filter(|&&v| v > 100).count();
        assert!(lit > 500, "{lit}");
    }
}
