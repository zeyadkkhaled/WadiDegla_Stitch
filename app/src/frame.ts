// Projection maths shared with core-ext/src/frame.rs and the shader
// (engine patch 6). Longitude is positive to the right of the projection
// centre; all angles in radians unless noted.

export type Projection = "flat" | "curved" | "panini";

export interface Frame {
  projection: Projection;
  panini: number;
  /** Projection centre (reco yaw, radians). */
  yaw: number;
  /** [x_left, x_right, y_bottom, y_top] in projection coordinates. */
  window: [number, number, number, number];
  /** Curved: straightening k (0 = full cylinder, up to 0.6). */
  curve?: number;
}

/** The projection parameter: straightening for Curved, Panini d otherwise. */
export const param = (f: Frame) => (f.projection === "curved" ? (f.curve ?? 0) : f.panini);

/** `d` is the Panini distance, or for Curved the straightening k
 *  (x = tan(k lon) / k, y = tan(lat) / cos(k lon); k = 0 is a plain cylinder). */
export function project(p: Projection, d: number, lon: number, lat: number): [number, number] | null {
  const t = Math.tan(lat);
  if (p === "curved") {
    if (d < 1e-4) return [lon, t];
    const a = d * lon;
    if (Math.abs(a) >= 1.5) return null;
    return [Math.tan(a) / d, t / Math.cos(a)];
  }
  const dd = p === "flat" ? 0 : d;
  const den = dd + Math.cos(lon);
  if (den <= 0.02) return null;
  const s = (dd + 1) / den;
  return [s * Math.sin(lon), s * t];
}

export function unproject(p: Projection, d: number, x: number, y: number): [number, number] {
  if (p === "curved") {
    if (d < 1e-4) return [x, Math.atan(y)];
    const lon = Math.atan(d * x) / d;
    return [lon, Math.atan(y * Math.cos(d * lon))];
  }
  const dd = p === "flat" ? 0 : d;
  const lim = dd <= 0 ? 1.55 : Math.min(Math.acos(-dd + 0.02), 3.1);
  let lo = -lim;
  let hi = lim;
  for (let i = 0; i < 50; i++) {
    const mid = (lo + hi) / 2;
    const q = project(p, dd, mid, 0);
    if (q ? q[0] > x : mid > 0) hi = mid;
    else lo = mid;
  }
  const lon = (lo + hi) / 2;
  const s = (dd + 1) / Math.max(dd + Math.cos(lon), 0.02);
  return [lon, Math.atan(y / s)];
}

const deg = (r: number) => (r * 180) / Math.PI;
const rad = (d: number) => (d * Math.PI) / 180;

/** Edge angles in degrees: [left lon, right lon, bottom lat, top lat]. */
export function edges(f: Frame): [number, number, number, number] {
  const [l] = unproject(f.projection, param(f), f.window[0], 0);
  const [r] = unproject(f.projection, param(f), f.window[1], 0);
  return [deg(l), deg(r), deg(Math.atan(f.window[2])), deg(Math.atan(f.window[3]))];
}

/** Frame from left / right edges (deg) and the latitude of its centre (deg). */
export function fromEdges(p: Projection, d: number, yaw: number, left: number, right: number, midLat: number, aspect: number): Frame | null {
  const a = project(p, d, rad(left), 0);
  const b = project(p, d, rad(right), 0);
  if (!a || !b || b[0] <= a[0]) return null;
  const h = (b[0] - a[0]) / aspect;
  const ym = Math.tan(rad(midLat));
  const window: Frame["window"] = [a[0], b[0], ym - h / 2, ym + h / 2];
  return p === "curved" ? { projection: p, panini: 1, curve: d, yaw, window } : { projection: p, panini: d, yaw, window };
}

/** Centre latitude (deg) of a frame. */
export function midLat(f: Frame): number {
  return deg(Math.atan((f.window[2] + f.window[3]) / 2));
}

/** Frame boundary as [lon, lat] degree points (for drawing on the overview). */
export function boundary(f: Frame, n = 24): [number, number][] {
  const [x0, x1, y0, y1] = f.window;
  const pts: [number, number][] = [];
  const push = (x: number, y: number) => {
    const [lo, la] = unproject(f.projection, param(f), x, y);
    pts.push([deg(lo), deg(la)]);
  };
  for (let i = 0; i <= n; i++) push(x0 + ((x1 - x0) * i) / n, y1);
  for (let i = 0; i <= n; i++) push(x1, y1 + ((y0 - y1) * i) / n);
  for (let i = 0; i <= n; i++) push(x1 + ((x0 - x1) * i) / n, y0);
  for (let i = 0; i <= n; i++) push(x0, y0 + ((y1 - y0) * i) / n);
  return pts;
}

/** The overview: a wide curved view of the whole panorama. */
export const OVERVIEW = { lonMin: -100, lonMax: 100, latMin: -45, latMax: 25 };

export function overviewFrame(yaw: number): Frame {
  return {
    projection: "curved",
    panini: 1,
    yaw,
    window: [rad(OVERVIEW.lonMin), rad(OVERVIEW.lonMax), Math.tan(rad(OVERVIEW.latMin)), Math.tan(rad(OVERVIEW.latMax))],
  };
}

export const overviewAspect = () => (rad(OVERVIEW.lonMax) - rad(OVERVIEW.lonMin)) / (Math.tan(rad(OVERVIEW.latMax)) - Math.tan(rad(OVERVIEW.latMin)));

/** [lon, lat] deg -> overview fraction [0..1, 0..1]. */
export function toOverview(lon: number, lat: number): [number, number] {
  const x = (lon - OVERVIEW.lonMin) / (OVERVIEW.lonMax - OVERVIEW.lonMin);
  const t = Math.tan(rad(lat));
  const y = (Math.tan(rad(OVERVIEW.latMax)) - t) / (Math.tan(rad(OVERVIEW.latMax)) - Math.tan(rad(OVERVIEW.latMin)));
  return [x, y];
}

export function fromOverview(fx: number, fy: number): [number, number] {
  const lon = OVERVIEW.lonMin + fx * (OVERVIEW.lonMax - OVERVIEW.lonMin);
  const t = Math.tan(rad(OVERVIEW.latMax)) - fy * (Math.tan(rad(OVERVIEW.latMax)) - Math.tan(rad(OVERVIEW.latMin)));
  return [lon, deg(Math.atan(t))];
}
