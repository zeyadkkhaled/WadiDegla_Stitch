//! Asymmetric (lens-shift) framing, projections and per-camera adjustments.
//!
//! A full-pitch view is a projection centred on the halfway line (the camera
//! seam) plus a visible *window* in projection coordinates. The window can be
//! off-centre, so the far-away corner on one side no longer forces the near
//! side to zoom out: geometry stays the same across the seam (no kink, no size
//! jump), only the visible rectangle moves.
//!
//! Projection coordinates for a direction with longitude `lon` (radians,
//! positive = right of the centre) and latitude `lat`:
//! - Curved (cylindrical): x = lon, y = tan(lat)
//! - Panini with strength d (d = 0 is flat / rectilinear):
//!   S = (d + 1) / (d + cos lon), x = S sin lon, y = S tan(lat)
//!
//! The same formulas run in the vertex shader (engine patch 6).

use anyhow::{Result, anyhow};
use reco_core::calibration::{FieldRoi, MatchCalibration};
use reco_core::detect::detector::CameraId;
use reco_core::projection::camera_to_panorama;
use reco_core::render::scene::SceneGeometry;
use serde::{Deserialize, Serialize};

/// How the wide picture is projected.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    /// Rectilinear: straight lines straight, edges stretch at wide angles.
    Flat,
    /// Cylindrical: no edge stretching, horizontal lines bend.
    Curved,
    /// Panini (Vedutismo): verticals straight, much less edge stretching.
    #[default]
    Panini,
}

impl Projection {
    /// Engine kind: 0 flat, 1 cylindrical, 2 Panini.
    pub fn engine_kind(self) -> u8 {
        match self {
            Projection::Flat => 0,
            Projection::Curved => 1,
            Projection::Panini => 2,
        }
    }
}

/// Project a direction (radians) to projection coordinates.
/// `d` is the Panini strength for Panini and the straightening `k` for Curved
/// (k = 0: plain cylinder x = lon, y = tan(lat); k -> 1: towards Flat;
/// x = tan(k lon) / k, y = tan(lat) / cos(k lon)).
pub fn project(p: Projection, d: f32, lon: f32, lat: f32) -> Option<(f32, f32)> {
    let t = lat.tan();
    match p {
        Projection::Curved if d < 1e-4 => Some((lon, t)),
        Projection::Curved => {
            let a = d * lon;
            if a.abs() >= 1.5 {
                return None;
            }
            Some((a.tan() / d, t / a.cos()))
        }
        _ => {
            let d = if p == Projection::Flat { 0.0 } else { d };
            let den = d + lon.cos();
            if den <= 0.02 {
                return None;
            }
            let s = (d + 1.0) / den;
            Some((s * lon.sin(), s * t))
        }
    }
}

/// Inverse of [`project`] (longitude, latitude in radians).
pub fn unproject(p: Projection, d: f32, x: f32, y: f32) -> (f32, f32) {
    match p {
        Projection::Curved if d < 1e-4 => (x, y.atan()),
        Projection::Curved => {
            let lon = (d * x).atan() / d;
            (lon, (y * (d * lon).cos()).atan())
        }
        _ => {
            let d = if p == Projection::Flat { 0.0 } else { d };
            // x(lon) is monotonic on (-lon_max, lon_max): bisection.
            let lim = if d <= 0.0 { 1.55 } else { (-d + 0.02).acos().min(3.1) };
            let (mut lo, mut hi) = (-lim, lim);
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if project(p, d, mid, 0.0).map_or(mid > 0.0, |q| q.0 > x) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            let lon = 0.5 * (lo + hi);
            let s = (d + 1.0) / (d + lon.cos()).max(0.02);
            (lon, (y / s).atan())
        }
    }
}

/// Points along the field outline of each camera as panorama (yaw, pitch).
/// Points on the camera picture border are skipped: there the outline only
/// follows the picture edge, not the pitch.
pub fn outline_directions(cal: &MatchCalibration, roi: &FieldRoi) -> Vec<(f32, f32)> {
    let aspect = cal.left.width as f32 / cal.left.height.max(1) as f32;
    let scene = SceneGeometry::from_layout_with_aspect(&cal.layout, aspect);
    let mut out = Vec::new();
    for (cam, poly) in [(CameraId::Left, &roi.left), (CameraId::Right, &roi.right)] {
        let n = poly.len();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            for k in 0..24 {
                let t = k as f64 / 24.0;
                let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                let border = !(0.006..=0.994).contains(&x) || !(0.006..=0.994).contains(&y);
                if border {
                    continue;
                }
                if let Some(p) = camera_to_panorama(cam, x as f32, y as f32, cal, &scene) {
                    out.push((p.yaw, p.pitch));
                }
            }
        }
    }
    out
}

/// Projection centre: halfway between the two cameras' optical centres (the
/// seam, normally the halfway line).
pub fn centre_yaw(cal: &MatchCalibration) -> f32 {
    let aspect = cal.left.width as f32 / cal.left.height.max(1) as f32;
    let scene = SceneGeometry::from_layout_with_aspect(&cal.layout, aspect);
    let l = camera_to_panorama(CameraId::Left, 0.5, 0.5, cal, &scene).map(|p| p.yaw);
    let r = camera_to_panorama(CameraId::Right, 0.5, 0.5, cal, &scene).map(|p| p.yaw);
    match (l, r) {
        (Some(a), Some(b)) => 0.5 * (a + b),
        _ => 0.0,
    }
}

/// Longitude of a panorama yaw relative to the centre (positive = right).
/// reco's yaw is positive to the left.
pub fn lon_of(yaw: f32, centre: f32) -> f32 {
    centre - yaw
}

/// A framing: projection + centre + window.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Frame {
    /// Projection.
    pub projection: Projection,
    /// Panini strength (ignored for flat / curved).
    pub panini: f32,
    /// Projection centre yaw (radians, reco convention).
    pub yaw: f32,
    /// Visible window [x_left, x_right, y_bottom, y_top].
    pub window: [f32; 4],
    /// Curved only: straightening k (0 = full cylinder, up to 0.6).
    #[serde(default)]
    pub curve: f32,
}

impl Frame {
    /// Build a frame; `param` is the Panini strength or the Curved k.
    pub fn new(projection: Projection, param: f32, yaw: f32, window: [f32; 4]) -> Frame {
        let (panini, curve) = match projection {
            Projection::Curved => (1.0, param),
            Projection::Panini => (param, 0.0),
            Projection::Flat => (1.0, 0.0),
        };
        Frame { projection, panini, yaw, window, curve }
    }

    /// The projection parameter for [`project`] (Panini strength / Curved k).
    pub fn param(&self) -> f32 {
        if self.projection == Projection::Curved { self.curve } else { self.panini }
    }

    /// Equivalent vertical FOV (degrees) at the centre column.
    pub fn vfov_deg(&self) -> f32 {
        (self.window[3].atan() - self.window[2].atan()).to_degrees()
    }

    /// Angles of the edges in degrees: (left, right, bottom, top). Left /
    /// right are longitudes (left negative), bottom / top latitudes at the
    /// centre column.
    pub fn edges_deg(&self) -> [f32; 4] {
        let (l, _) = unproject(self.projection, self.param(), self.window[0], 0.0);
        let (r, _) = unproject(self.projection, self.param(), self.window[1], 0.0);
        [l.to_degrees(), r.to_degrees(), self.window[2].atan().to_degrees(), self.window[3].atan().to_degrees()]
    }

    /// Build a frame from edge angles (degrees, see [`Frame::edges_deg`]):
    /// left / right set the width (zoom); the height follows from the aspect,
    /// centred on `mid_lat` (degrees) - i.e. top / bottom move the frame up or
    /// down without stretching.
    pub fn from_edges(projection: Projection, panini: f32, yaw: f32, left: f32, right: f32, mid_lat: f32, aspect: f32) -> Option<Frame> {
        let xl = project(projection, panini, left.to_radians(), 0.0)?.0;
        let xr = project(projection, panini, right.to_radians(), 0.0)?.0;
        if xr <= xl {
            return None;
        }
        let h = (xr - xl) / aspect;
        let ym = mid_lat.to_radians().tan();
        Some(Frame::new(projection, panini, yaw, [xl, xr, ym - h / 2.0, ym + h / 2.0]))
    }

    /// Size growth of objects at the frame's left / right edge compared with
    /// the centre (horizontal scale), e.g. 1.0 = none, 3.0 = three times wider.
    pub fn edge_growth(&self) -> f32 {
        let [l, r, _, _] = self.edges_deg();
        let lon = l.abs().max(r.abs()).to_radians();
        let dx = |a: f32| {
            let e = 1e-3;
            match (project(self.projection, self.param(), a + e, 0.0), project(self.projection, self.param(), a - e, 0.0)) {
                (Some(p), Some(q)) => (p.0 - q.0) / (2.0 * e),
                _ => 50.0,
            }
        };
        dx(lon) / dx(0.0).max(1e-6)
    }
}

/// Fit the outline with an off-centre window: the bounding box of the
/// outline in projection space, plus `margin` (fraction of the width), grown
/// to the output aspect. Extra height goes mostly to the top (sky is easier
/// to fill than railing).
pub fn fit_frame(cal: &MatchCalibration, roi: &FieldRoi, projection: Projection, panini: f32, aspect: f32, margin: f32) -> Result<Frame> {
    let dirs = outline_directions(cal, roi);
    if dirs.len() < 6 {
        return Err(anyhow!("the field outline is too small or only follows the picture edges"));
    }
    let yaw = centre_yaw(cal);
    let pts: Vec<(f32, f32)> = dirs.iter().filter_map(|&(y, p)| project(projection, panini, lon_of(y, yaw), p)).collect();
    if pts.len() < dirs.len() / 2 {
        return Err(anyhow!("this projection can't show the whole outline"));
    }
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for &(x, y) in &pts {
        x0 = x0.min(x);
        x1 = x1.max(x);
        y0 = y0.min(y);
        y1 = y1.max(y);
    }
    let m = margin * (x1 - x0);
    let (mut x0, mut x1, mut y0, mut y1) = (x0 - m, x1 + m, y0 - m, y1 + m);
    let (w, h) = (x1 - x0, y1 - y0);
    if w / h < aspect {
        let extra = h * aspect - w;
        x0 -= extra / 2.0;
        x1 += extra / 2.0;
    } else {
        let extra = w / aspect - h;
        y1 += extra * 0.65;
        y0 -= extra * 0.35;
    }
    Ok(Frame::new(projection, panini, yaw, [x0, x1, y0, y1]))
}

/// Outline of each camera as (longitude, latitude) degrees relative to the
/// projection centre (for drawing on the overview). Border points included
/// so the shape stays closed.
pub fn outline_lonlat(cal: &MatchCalibration, roi: &FieldRoi, centre: f32) -> [Vec<[f32; 2]>; 2] {
    let aspect = cal.left.width as f32 / cal.left.height.max(1) as f32;
    let scene = SceneGeometry::from_layout_with_aspect(&cal.layout, aspect);
    let mut out: [Vec<[f32; 2]>; 2] = [Vec::new(), Vec::new()];
    for (k, (cam, poly)) in [(CameraId::Left, &roi.left), (CameraId::Right, &roi.right)].into_iter().enumerate() {
        let n = poly.len();
        for i in 0..n {
            let a = poly[i];
            let b = poly[(i + 1) % n];
            for s in 0..12 {
                let t = s as f64 / 12.0;
                let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                if let Some(p) = camera_to_panorama(cam, x.clamp(0.0, 1.0) as f32, y.clamp(0.0, 1.0) as f32, cal, &scene) {
                    out[k].push([lon_of(p.yaw, centre).to_degrees(), p.pitch.to_degrees()]);
                }
            }
        }
    }
    out
}

/// Framing warnings: an outline that runs into the edge of a camera
/// picture means the pitch beyond it wasn't filmed (typically a near
/// corner hidden by the railing or outside the picture).
pub fn corner_warnings(roi: &FieldRoi) -> Vec<String> {
    let mut w = Vec::new();
    let near = |p: &[[f64; 2]], side_left: bool| {
        p.iter().any(|q| q[1] > 0.985 || if side_left { q[0] < 0.015 } else { q[0] > 0.985 })
    };
    if near(&roi.left, true) {
        w.push("left".into());
    }
    if near(&roi.right, false) {
        w.push("right".into());
    }
    w
}

/// Fraction of outline points (projected) that fall outside a frame.
pub fn outline_outside(cal: &MatchCalibration, roi: &FieldRoi, f: &Frame) -> f32 {
    outside_where(cal, roi, |y, p| match project(f.projection, f.param(), lon_of(y, f.yaw), p) {
        Some((x, yy)) => x < f.window[0] || x > f.window[1] || yy < f.window[2] || yy > f.window[3],
        None => true,
    })
}

/// Share of outline points outside a classic (symmetric, tilted) flat view.
pub fn outline_outside_flat(cal: &MatchCalibration, roi: &FieldRoi, yaw: f32, pitch: f32, vfov_deg: f32, aspect: f32) -> f32 {
    let tv = (vfov_deg.to_radians() / 2.0).tan();
    let th = aspect * tv;
    outside_where(cal, roi, |y, p| {
        let lon = lon_of(y, yaw);
        let (x, yy, z) = (p.cos() * lon.sin(), p.sin(), p.cos() * lon.cos());
        // Rotate the camera up by `pitch`.
        let (y2, z2) = (yy * pitch.cos() - z * pitch.sin(), yy * pitch.sin() + z * pitch.cos());
        z2 <= 1e-3 || (x / z2).abs() > th || (y2 / z2).abs() > tv
    })
}

/// Directions of a grid of points *inside* the outline of each camera (area
/// samples; the overlap counts twice, which is fine for a share).
pub fn outline_area_directions(cal: &MatchCalibration, roi: &FieldRoi) -> Vec<(f32, f32)> {
    let aspect = cal.left.width as f32 / cal.left.height.max(1) as f32;
    let scene = SceneGeometry::from_layout_with_aspect(&cal.layout, aspect);
    let inside = |poly: &[[f64; 2]], x: f64, y: f64| {
        let mut c = false;
        let n = poly.len();
        let mut j = n - 1;
        for i in 0..n {
            let (xi, yi, xj, yj) = (poly[i][0], poly[i][1], poly[j][0], poly[j][1]);
            if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                c = !c;
            }
            j = i;
        }
        c
    };
    let mut out = Vec::new();
    for (cam, poly) in [(CameraId::Left, &roi.left), (CameraId::Right, &roi.right)] {
        if poly.len() < 3 {
            continue;
        }
        for gy in 0..27 {
            for gx in 0..48 {
                let (x, y) = ((gx as f64 + 0.5) / 48.0, (gy as f64 + 0.5) / 27.0);
                if inside(poly, x, y)
                    && let Some(p) = camera_to_panorama(cam, x as f32, y as f32, cal, &scene)
                {
                    out.push((p.yaw, p.pitch));
                }
            }
        }
    }
    out
}

fn outside_where(cal: &MatchCalibration, roi: &FieldRoi, out: impl Fn(f32, f32) -> bool) -> f32 {
    // Share of the pitch *area* (grid inside the outline) that is outside.
    let dirs = outline_area_directions(cal, roi);
    if dirs.is_empty() {
        return 0.0;
    }
    dirs.iter().filter(|&&(y, p)| out(y, p)).count() as f32 / dirs.len() as f32
}

/// How much a straight far touchline bends in a frame: sag of the line's
/// middle against the straight line between its ends, as a share of the
/// frame height. The ends are the left- and right-most points of the far
/// (upper) half of the outline; their mid direction stands in for the middle
/// of the touchline.
pub fn line_bend(cal: &MatchCalibration, roi: &FieldRoi, f: &Frame) -> f32 {
    let dirs = outline_directions(cal, roi);
    if dirs.len() < 6 {
        return 0.0;
    }
    let mut lats: Vec<f32> = dirs.iter().map(|d| d.1).collect();
    lats.sort_by(|a, b| a.total_cmp(b));
    let med = lats[lats.len() / 2];
    let far: Vec<(f32, f32)> = dirs.iter().copied().filter(|d| d.1 >= med).collect();
    let lo = far.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)); // most left (yaw positive left)
    let hi = far.iter().copied().min_by(|a, b| a.0.total_cmp(&b.0));
    let (Some(a), Some(b)) = (lo, hi) else { return 0.0 };
    let vec = |(y, p): (f32, f32)| {
        let lon = lon_of(y, f.yaw);
        [p.cos() * lon.sin(), p.sin(), p.cos() * lon.cos()]
    };
    let (va, vb) = (vec(a), vec(b));
    let m = [va[0] + vb[0], va[1] + vb[1], va[2] + vb[2]];
    let h = (m[0] * m[0] + m[2] * m[2]).sqrt();
    let (mlon, mlat) = (m[0].atan2(m[2]), m[1].atan2(h));
    let pr = |lon: f32, lat: f32| project(f.projection, f.param(), lon, lat);
    match (pr(lon_of(a.0, f.yaw), a.1), pr(lon_of(b.0, f.yaw), b.1), pr(mlon, mlat)) {
        (Some(pa), Some(pb), Some(pm)) => {
            let t = ((pm.0 - pa.0) / (pb.0 - pa.0)).clamp(0.0, 1.0);
            let ylin = pa.1 + t * (pb.1 - pa.1);
            (pm.1 - ylin).abs() / (f.window[3] - f.window[2]).abs().max(1e-6)
        }
        _ => 0.0,
    }
}

/// One projection option for the comparison strip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectionOption {
    /// The view to render (Flat cropped has no frame: classic symmetric view).
    #[serde(default)]
    pub view: Option<crate::view::FullPitchView>,
    /// Share of the pitch outline outside the picture.
    #[serde(default)]
    pub outside: f32,
    /// Far-touchline bend (share of the picture height).
    #[serde(default)]
    pub bend: f32,
    /// Lowest score of the three (shown as "Recommended").
    #[serde(default)]
    pub recommended: bool,
    /// Why this choice is poor for this footage, if it is.
    #[serde(default)]
    pub warning: Option<ProjectionWarning>,
    /// The fitted frame.
    pub frame: Frame,
    /// Object size growth at the frame edges (1 = none).
    pub edge_growth: f32,
    /// Fraction of the frame no camera saw (filled).
    pub empty: f32,
    /// Lower is better.
    pub score: f32,
}

/// Score: stretching (log of edge growth), unfilled area, and a penalty for
/// curved lines in the cylindrical projection. (Unchanged since v0.3.0: Auto's
/// choice between Panini and Curved must stay the same.)
pub fn score(edge_growth: f32, empty: f32, projection: Projection) -> f32 {
    edge_growth.max(1.0).ln() + 3.0 * empty + if projection == Projection::Curved { 0.6 } else { 0.0 }
}

/// Score used to compare all three looks for "Recommended": the v0.3 score
/// plus 4 x the share of the pitch that is cut off (Flat cropped).
pub fn score_all(edge_growth: f32, empty: f32, outside: f32, projection: Projection) -> f32 {
    score(edge_growth, empty, projection) + 4.0 * outside
}

/// A projection that is a poor choice for this footage.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProjectionWarning {
    /// "cut" | "stretch" | "fill" | "bend" | "worse".
    pub kind: String,
    /// The measured value behind it (share 0-1, or growth factor for "stretch").
    pub value: f32,
    /// How far past the threshold (1 = at the threshold); grows when worse.
    pub severity: f32,
}

/// Thresholds for the Flat / Curved alerts (see PROGRESS.md v0.3.2).
pub const WARN_FLAT_CUT: f32 = 0.10;
/// See [`WARN_FLAT_CUT`].
pub const WARN_FLAT_STRETCH: f32 = 3.0;
/// See [`WARN_FLAT_CUT`].
pub const WARN_FLAT_FILL: f32 = 0.15;
/// Far touchline sag as a share of the picture height.
pub const WARN_CURVED_BEND: f32 = 0.04;
/// Curved score worse than Panini's by more than this.
pub const WARN_CURVED_WORSE: f32 = 0.5;

/// The alert for Flat (cropped) / Curved, or None when the choice is fine.
pub fn warning_for(p: Projection, growth: f32, empty: f32, outside: f32, bend: f32, score_gap_to_panini: f32) -> Option<ProjectionWarning> {
    let mut c: Vec<ProjectionWarning> = Vec::new();
    match p {
        Projection::Flat => {
            if outside > WARN_FLAT_CUT {
                c.push(ProjectionWarning { kind: "cut".into(), value: outside, severity: outside / WARN_FLAT_CUT });
            }
            if growth > WARN_FLAT_STRETCH {
                c.push(ProjectionWarning { kind: "stretch".into(), value: growth, severity: growth / WARN_FLAT_STRETCH });
            }
            if empty > WARN_FLAT_FILL {
                c.push(ProjectionWarning { kind: "fill".into(), value: empty, severity: empty / WARN_FLAT_FILL });
            }
        }
        Projection::Curved => {
            if bend > WARN_CURVED_BEND {
                c.push(ProjectionWarning { kind: "bend".into(), value: bend, severity: bend / WARN_CURVED_BEND });
            }
            if score_gap_to_panini > WARN_CURVED_WORSE {
                c.push(ProjectionWarning { kind: "worse".into(), value: score_gap_to_panini, severity: score_gap_to_panini / WARN_CURVED_WORSE });
            }
        }
        Projection::Panini => {}
    }
    c.into_iter().max_by(|a, b| a.severity.total_cmp(&b.severity))
}

/// How areas no camera saw are filled.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FillStyle {
    /// Sky gradient above the picture, blurred stretch elsewhere, feathered.
    #[default]
    Smart,
    /// Blurred stretch of the nearest picture everywhere.
    Blur,
    /// One solid colour (default: brand near-black).
    Solid,
    /// Frame tightly around the outline (no margin), fill what remains (smart).
    Crop,
}

impl FillStyle {
    /// Engine style number (crop renders like smart).
    pub fn engine(self) -> u8 {
        match self {
            FillStyle::Smart | FillStyle::Crop => 0,
            FillStyle::Blur => 1,
            FillStyle::Solid => 2,
        }
    }
}

/// Brand near-black #100F08.
pub const BRAND_BLACK: [f32; 3] = [16.0 / 255.0, 15.0 / 255.0, 8.0 / 255.0];

/// Per-camera picture adjustments on top of the automatic colour matching.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct CameraAdjust {
    /// Roll (horizon) fine-tune, degrees.
    pub roll_deg: f32,
    /// Exposure, stops (-2..2).
    pub exposure: f32,
    /// Brightness offset (-0.2..0.2).
    pub brightness: f32,
    /// Contrast (-0.5..0.5, 0 = unchanged).
    pub contrast: f32,
    /// Saturation (-1..1, 0 = unchanged).
    pub saturation: f32,
    /// White balance: warm (+) / cool (-), -1..1.
    pub temperature: f32,
    /// White balance: magenta (+) / green (-), -1..1.
    pub tint: f32,
}

impl CameraAdjust {
    /// True when nothing is changed.
    pub fn is_identity(&self) -> bool {
        *self == Self::default()
    }

    /// YUV transfer `[sy, su, sv, oy, ou, ov]` of this adjustment alone.
    pub fn transfer(&self) -> [f32; 6] {
        let c = 1.0 + self.contrast;
        let sy = 2f32.powf(self.exposure) * c;
        let oy = 0.5 * (1.0 - c) + self.brightness;
        let s = (1.0 + self.saturation).max(0.0);
        // Warm = less blue (U down), more red (V up); tint = U and V together.
        let ou = -0.04 * self.temperature + 0.03 * self.tint;
        let ov = 0.04 * self.temperature + 0.03 * self.tint;
        [sy, s, s, oy, ou, ov]
    }
}

/// Apply `adj` after `base` (both `[sy, su, sv, oy, ou, ov]`).
pub fn compose(base: [f32; 6], adj: [f32; 6]) -> [f32; 6] {
    [
        base[0] * adj[0],
        base[1] * adj[1],
        base[2] * adj[2],
        base[3] * adj[0] + adj[3],
        base[4] * adj[1] + adj[4],
        base[5] * adj[2] + adj[5],
    ]
}

/// Colour transfer for both cameras: automatic match + manual adjustments.
pub fn color_with(base: Option<[[f32; 6]; 2]>, adj: &[CameraAdjust; 2]) -> [[f32; 6]; 2] {
    let b = base.unwrap_or(crate::color::IDENTITY);
    [compose(b[0], adj[0].transfer()), compose(b[1], adj[1].transfer())]
}

/// Compose manual adjustments onto an existing transfer pair.
pub fn compose_pair(base: [[f32; 6]; 2], adj: &[CameraAdjust; 2]) -> [[f32; 6]; 2] {
    [compose(base[0], adj[0].transfer()), compose(base[1], adj[1].transfer())]
}

/// Calibration with the per-camera roll fine-tune applied (rotation of each
/// camera plane about its own axis).
pub fn calibration_with(cal: &MatchCalibration, adj: &[CameraAdjust; 2]) -> MatchCalibration {
    let mut c = cal.clone();
    c.layout.z_rz += adj[0].roll_deg.to_radians() as f64;
    c.layout.x_rz += adj[1].roll_deg.to_radians() as f64;
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_roundtrip() {
        for p in [Projection::Flat, Projection::Curved, Projection::Panini] {
            for lon in [-1.2f32, -0.4, 0.0, 0.3, 1.1] {
                if p == Projection::Flat && lon.abs() > 1.4 {
                    continue;
                }
                let (x, y) = project(p, 1.0, lon, 0.2).unwrap();
                let (l2, a2) = unproject(p, 1.0, x, y);
                assert!((l2 - lon).abs() < 1e-3 && (a2 - 0.2).abs() < 1e-3, "{p:?} {lon} -> {l2} {a2}");
            }
        }
    }

    #[test]
    fn flat_is_rectilinear_and_panini_stretches_less() {
        let (x, y) = project(Projection::Flat, 1.0, 0.5, 0.3).unwrap();
        assert!((x - 0.5f32.tan()).abs() < 1e-5 && (y - 0.3f32.tan() / 0.5f32.cos()).abs() < 1e-5);
        let mk = |p| Frame::from_edges(p, if p == Projection::Curved { 0.0 } else { 1.0 }, 0.0, -75.0, 60.0, -10.0, 32.0 / 9.0).unwrap();
        let (flat, pan, cyl) = (mk(Projection::Flat), mk(Projection::Panini), mk(Projection::Curved));
        assert!(flat.edge_growth() > 10.0, "{}", flat.edge_growth());
        assert!(pan.edge_growth() < 2.0, "{}", pan.edge_growth());
        assert!((cyl.edge_growth() - 1.0).abs() < 1e-2);
        // Edges round-trip.
        let e = pan.edges_deg();
        assert!((e[0] + 75.0).abs() < 0.1 && (e[1] - 60.0).abs() < 0.1, "{e:?}");
        // Straightened curved (k = 0.4) sits between the cylinder and flat, and round-trips.
        let c4 = Frame::from_edges(Projection::Curved, 0.4, 0.0, -75.0, 60.0, -10.0, 32.0 / 9.0).unwrap();
        assert!(c4.edge_growth() > 1.05 && c4.edge_growth() < flat.edge_growth(), "{}", c4.edge_growth());
        let e = c4.edges_deg();
        assert!((e[0] + 75.0).abs() < 0.1 && (e[1] - 60.0).abs() < 0.1, "{e:?}");
        let (lo, la) = unproject(Projection::Curved, 0.4, project(Projection::Curved, 0.4, 0.9, 0.2).unwrap().0, project(Projection::Curved, 0.4, 0.9, 0.2).unwrap().1);
        assert!((lo - 0.9).abs() < 1e-4 && (la - 0.2).abs() < 1e-4);
    }

    #[test]
    fn colour_adjustments_compose() {
        let a = CameraAdjust { exposure: 1.0, ..Default::default() };
        let t = compose([1.0, 1.0, 1.0, 0.0, 0.0, 0.0], a.transfer());
        assert!((t[0] - 2.0).abs() < 1e-6);
        assert!(CameraAdjust::default().transfer() == [1.0, 1.0, 1.0, 0.0, 0.0, 0.0]);
    }
}
