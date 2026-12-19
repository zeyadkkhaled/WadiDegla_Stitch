import type { Frame, Projection } from "./frame";
// Typed wrappers around the Rust commands.
import { invoke } from "@tauri-apps/api/core";

export type VideoInfo = {
  path: string;
  width: number;
  height: number;
  fps_num: number;
  fps_den: number;
  duration: number;
  codec: string;
  rotation: number;
  creation_time: string | null;
  model: string | null;
  audio_codec: string | null;
  size_bytes: number;
};

export type SyncReport = {
  offset_secs: number;
  offset_frames: number;
  fps: number;
  confidence: number;
  verdict: string;
  drift_ms_per_min: number | null;
  estimates?: { left_secs: number; offset_secs: number; score: number }[];
};

export type Suggestion = {
  stable_from: number;
  stable_until: number;
  start: number;
  end: number;
  half_time: [number, number] | null;
  confidence: number;
  explanation: string;
  activity: number[];
  /** Camera bumps / re-aims: [start, end, isReaim] (timeline s). */
  events?: [number, number, boolean][];
};

/** Preview start: first steady moment at/after `from` that fits `len` s clear of bumps (as the Rust steady_point). */
export function steadyPoint(sug: Suggestion | null | undefined, from: number, len: number, lo = 0, hi = Infinity): number {
  if (!sug) return Math.max(lo, from);
  const sLo = Math.max(lo, Math.min(sug.stable_from, hi));
  const sHi = sug.stable_until > sLo ? Math.min(hi, sug.stable_until) : hi;
  const ev = (sug.events ?? []).map((e) => [e[0] - 1, e[1] + 1]).sort((a, b) => a[0] - b[0]);
  const gaps: [number, number][] = [];
  let cur = sLo;
  for (const [a, b] of ev) {
    if (a > cur) gaps.push([cur, Math.min(a, sHi)]);
    cur = Math.max(cur, b);
    if (cur >= sHi) break;
  }
  if (cur < sHi) gaps.push([cur, sHi]);
  const ok = gaps.filter((g) => g[1] > g[0]);
  const f = Math.max(from, sLo);
  const fit = ok.find((g) => g[1] - Math.max(f, g[0]) >= len);
  if (fit) return Math.max(f, fit[0]);
  const best = ok.sort((a, b) => b[1] - b[0] - (a[1] - a[0]))[0];
  return best ? best[0] : Math.min(Math.max(from, lo), hi);
}

export type Segment = { start: number; end: number };

export type PreparedSide = { path: string; info: VideoInfo; sources: string[]; joined: boolean; reencoded: boolean };
export type PreparedPair = {
  left: PreparedSide;
  right: PreparedSide;
  target: { width: number; height: number; fps_num: number; fps_den: number };
  notes: string[];
};

export type ExportRecord = {
  path: string;
  mode: string;
  width: number;
  height: number;
  finished: string;
  elapsed_secs: number;
  size_bytes?: number;
};

export type MatchProject = {
  id: string;
  name: string;
  date: string;
  home: string;
  away: string;
  left_files: string[];
  right_files: string[];
  prepared: PreparedPair | null;
  sync: SyncReport | null;
  sync_override: number | null;
  venue_id: string | null;
  suggestion: Suggestion | null;
  segments: Segment[];
  main_parts: number | null;
  clock: ClockOptions | null;
  /** Set by the backend: working videos were cleaned up. */
  work_missing?: boolean;
  exports: ExportRecord[];
  thumbnail: string | null;
  created: string;
  updated: string;
};

export type LensCandidate = { camera: string; lens: string; width: number; height: number };
export type CameraParams = { width: number; height: number; fx: number; fy: number; cx: number; cy: number; d: number[] };
export type LensEntry = { brand: string; model: string; kind: "main" | "ultra" | "tele" | "other"; candidate: LensCandidate };
export type LensChoice = { candidate: LensCandidate | null; params: CameraParams };
export type FieldRoi = { left: [number, number][]; right: [number, number][] };
export type Framing = "fit_pitch" | "no_empty" | "manual";
export type FullPitchView = {
  yaw: number;
  pitch: number;
  fov: number;
  max_fov: number;
  aspect: number;
  framing?: Framing;
  fill?: boolean;
  cylindrical?: boolean;
  frame?: Frame | null;
};
export type Pose = {
  yaw: number;
  pitch: number;
  fov: number;
  cylindrical?: boolean;
  fill?: boolean;
  color?: number[][] | null;
  frame?: Frame | null;
  seam?: number;
};
export interface CameraAdjust {
  roll_deg: number;
  exposure: number;
  brightness: number;
  contrast: number;
  saturation: number;
  temperature: number;
  tint: number;
}
export const NO_ADJUST: CameraAdjust = { roll_deg: 0, exposure: 0, brightness: 0, contrast: 0, saturation: 0, temperature: 0, tint: 0 };
export interface ProjectionWarning {
  /** "cut" | "stretch" | "fill" | "bend" | "worse" */
  kind: string;
  value: number;
  /** How far past the limit (1 = at the limit); used to show it again when worse. */
  severity: number;
}
export interface ProjectionOption {
  frame: Frame;
  view: FullPitchView | null;
  edge_growth: number;
  empty: number;
  /** Share of the pitch outline outside the picture (0-1). */
  outside: number;
  /** Far-touchline bend as a share of the picture height. */
  bend: number;
  score: number;
  recommended: boolean;
  warning: ProjectionWarning | null;
}
export interface FramingGeometry {
  centre_yaw: number;
  outline: [[number, number][], [number, number][]];
  corner_warnings: string[];
  outline_outside: number;
}

export type Venue = {
  id: string;
  name: string;
  left_lens: LensChoice | null;
  right_lens: LensChoice | null;
  calibration: unknown | null;
  field_roi: FieldRoi | null;
  full_pitch_views: [string, FullPitchView][];
  video_size: [number, number] | null;
  framing: Framing;
  cylindrical: boolean;
  manual: [number, number, number] | null;
  framing_confirmed: boolean;
  updated: string;
  lens_info?: [LensInfo, LensInfo] | null;
  projection?: Projection | null;
  panini?: number;
  manual_frame?: Frame | null;
  adjust?: [CameraAdjust, CameraAdjust];
  seam_offset?: number;
  blend?: number | null;
  fill_style?: FillStyle;
  fill_color?: [number, number, number] | null;
  curve?: number;
  flat_aspect?: number | null;
  alert_dismissed?: [Projection, number] | null;
  lens_reset?: boolean;
};
export type FillStyle = "smart" | "blur" | "solid" | "crop";

export type JobInfo = {
  id: number;
  match_id: string;
  kind: string;
  title: string;
  status: "queued" | "running" | "done" | "failed" | "cancelled";
  progress: number;
  stage: string;
  fps: number | null;
  eta_secs: number | null;
  error: string | null;
  details: string | null;
  outputs: string[];
  steps?: JobStep[];
  why?: string | null;
  elapsed_secs?: number | null;
};
export type JobStep = { label: string; state: "todo" | "now" | "done" | "skipped"; progress: number; eta_secs: number | null };
export type OpenTarget = { kind: "match"; id: string; step: number };

export type Settings = {
  output_dir: string;
  library_dir: string;
  default_quality: string;
  encoder: string;
  update_channel: string;
  check_updates: boolean;
  language: string;
  last_dirs: Record<string, string>;
  last_venue: string | null;
  last_lens_query: string | null;
  model_path: string | null;
  keep_intermediates: boolean;
  tips_seen: boolean;
  theme: "dark" | "light";
  design?: "floodlight" | "matchday" | "pitchside";
  tours_seen?: string[];
  notify_done?: boolean;
  notify_sound?: boolean;
  notify_asked?: boolean;
  recent_lenses?: string[];
};

export type CheckItem = { name: string; ok: boolean; level: "ok" | "warn" | "error"; detail: string; advice: string | null };
export type AppInfo = { version: string; engine_version: string; lens_profiles: number; log_dir: string; library_dir: string; source_url: string };
export type PreviewFrame = { image: string; t: number; duration: number };
export type UpdateInfo = { available: boolean; version: string | null; notes: string | null; date: string | null };

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  rememberDir: (key: string, dir: string) => invoke<void>("remember_dir", { key, dir }),
  appInfo: () => invoke<AppInfo>("app_info"),
  selfCheck: () => invoke<CheckItem[]>("self_check"),
  listMatches: () => invoke<MatchProject[]>("list_matches"),
  getMatch: (id: string) => invoke<MatchProject>("get_match", { id }),
  createMatch: (m: { name: string; date: string; home: string; away: string; left_files: string[]; right_files: string[] }) =>
    invoke<string>("create_match", { m }),
  deleteMatch: (id: string, deleteExports: boolean) => invoke<void>("delete_match", { id, deleteExports }),
  probeFiles: (files: string[]) => invoke<VideoInfo[]>("probe_files", { files }),
  startAnalysis: (id: string) => invoke<number>("start_analysis", { id }),
  setSyncOverride: (id: string, frames: number | null) => invoke<MatchProject>("set_sync_override", { id, frames }),
  cameraFrames: (id: string, t: number, width: number) =>
    invoke<{ left: string; right: string; duration: number }>("camera_frames", { id, t, width }),
  stitchedFrame: (req: {
    id: string;
    t?: number | null;
    step?: number | null;
    view: "full" | "wide";
    width: number;
    venue?: Venue | null;
    pose?: Pose | null;
    outline?: boolean;
    clock?: ClockOptions | null;
    aspect?: number | null;
  }) => invoke<PreviewFrame>("stitched_frame", { req }),
  footageWarnings: (left: VideoInfo[], right: VideoInfo[], id: string | null) =>
    invoke<FootageWarning[]>("footage_warnings", { left, right, id }),
  diskStatus: () => invoke<DiskStatus>("disk_status"),
  saveClock: (id: string, clock: ClockOptions) => invoke<MatchProject>("save_clock", { id, clock }),
  detectPitch: (id: string) => invoke<FieldRoi>("detect_pitch", { id }),
  setVenueFraming: (req: {
    venue_id: string;
    framing: Framing;
    cylindrical: boolean;
    manual: [number, number, number] | null;
    confirmed: boolean;
    projection?: "auto" | Projection;
    panini?: number;
    manual_frame?: Frame | null;
    adjust?: [CameraAdjust, CameraAdjust];
    seam_offset?: number;
    blend?: number | null;
    reset?: boolean;
    fill_style?: FillStyle;
    fill_color?: [number, number, number] | null;
    curve?: number;
    flat_aspect?: number; // 0 = the export's shape
    dismiss_alert?: number;
  }) => invoke<Venue>("set_venue_framing", { req }),
  framingGeometry: (venueId: string) => invoke<FramingGeometry>("framing_geometry", { venueId }),
  projectionOptions: (venueId: string) => invoke<ProjectionOption[]>("projection_options", { venueId }),
  lensSearch: (query: string, width: number, height: number) => invoke<LensCandidate[]>("lens_search", { query, width, height }),
  lensDefault: (model: string | null, width: number, height: number) => invoke<LensChoice | null>("lens_default", { model, width, height }),
  lensChoose: (candidate: LensCandidate, width: number, height: number) => invoke<LensChoice>("lens_choose", { candidate, width, height }),
  lensCatalog: (width: number, height: number) => invoke<LensEntry[]>("lens_catalog", { width, height }),
  listVenues: () => invoke<Venue[]>("list_venues"),
  getVenue: (id: string) => invoke<Venue>("get_venue", { id }),
  useVenue: (id: string, venueId: string) => invoke<MatchProject>("use_venue", { id, venueId }),
  startCalibration: (req: {
    id: string;
    venue_name: string;
    venue_id: string | null;
    left_lens: LensChoice | null;
    right_lens: LensChoice | null;
    field_roi: FieldRoi | null;
  }) => invoke<number>("start_calibration", { req }),
  saveVenueRoi: (venueId: string, fieldRoi: FieldRoi | null) => invoke<Venue>("save_venue_roi", { venueId, fieldRoi }),
  timelineThumbnails: (id: string, count: number) => invoke<PreviewFrame[]>("timeline_thumbnails", { id, count }),
  setSegments: (id: string, segments: Segment[], mainParts: number | null = null) =>
    invoke<MatchProject>("set_segments", { id, segments, mainParts }),
  startExport: (opts: ExportOpts) => invoke<number[]>("start_export", { opts }),
  estimateExport: (opts: ExportOpts) => invoke<ExportEstimate>("estimate_export", { opts }),
  outputCodecs: () => invoke<[string, string, boolean][]>("output_codecs"),
  matchSpace: (id: string) => invoke<{ work_bytes: number; export_bytes: number }>("match_space", { id }),
  cleanMatch: (id: string) => invoke<number>("clean_match", { id }),
  startReprepare: (id: string, force = false) => invoke<number>("start_reprepare", { id, force }),
  aiStatus: () => invoke<AiDiagnostics | null>("ai_status"),
  cameraIds: (id: string) => invoke<CameraIds>("camera_ids", { id }),
  pitchEdges: (id: string) => invoke<[[number, number][], [number, number][]]>("pitch_edges", { id }),
  listJobs: () => invoke<JobInfo[]>("list_jobs"),
  takePendingOpen: () => invoke<OpenTarget | null>("take_pending_open"),
  sideFrame: (id: string, side: "left" | "right", t: number, width: number) =>
    invoke<{ image: string; duration: number }>("side_frame", { id, side, t, width }),
  audioPeaks: (id: string, side: "left" | "right", start: number, secs: number, n: number) =>
    invoke<number[]>("audio_peaks", { id, side, start, secs, n }),
  cancelJob: (id: number) => invoke<void>("cancel_job", { id }),
  clearFinishedJobs: () => invoke<void>("clear_finished_jobs"),
  exportDiagnostics: (dest: string) => invoke<string>("export_diagnostics", { dest }),
  checkUpdate: (force = false) => invoke<UpdateInfo>("check_update", { force }),
  installLocation: () => invoke<{ needs_move: boolean; reason: string | null; app_path: string | null }>("install_location"),
  moveToApplications: () => invoke<void>("move_to_applications"),
  installUpdate: () => invoke<void>("install_update"),
};

export function fmtTime(t: number): string {
  const s = Math.max(0, Math.round(t));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${String(sec).padStart(2, "0")}` : `${m}:${String(sec).padStart(2, "0")}`;
}

export function fmtBytes(b: number): string {
  if (b > 1e9) return `${(b / 1e9).toFixed(1)} GB`;
  if (b > 1e6) return `${(b / 1e6).toFixed(0)} MB`;
  return `${(b / 1e3).toFixed(0)} kB`;
}

export function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

export type Follow = "ball" | "balanced" | "players";
export type Speed = "calm" | "normal" | "fast";
export interface AiDiagnostics {
  model: string;
  model_bytes: number;
  model_sha256: string;
  providers: string[];
  provider_errors: string[];
  ort_library: string | null;
}

export interface ExportEstimate {
  bytes: number;
  secs: number;
  disk_needed: number;
  free: number;
  reprepare_bytes: number;
  measured: boolean;
}

export interface ExportOpts {
  id: string;
  full_pitch: boolean;
  broadcast: boolean;
  full_size: [number, number];
  broadcast_size: [number, number];
  quality: string;
  preview_secs: number | null;
  broadcast_opts?: { follow: Follow; speed: Speed };
  codec?: string;
  quality_value?: number | null;
  fps_out?: number | null;
  audio?: boolean;
  separate_clips?: boolean;
}

export type Corner = "top_left" | "top_right" | "bottom_left" | "bottom_right";
export interface ClockAnchor {
  t: number;
  reading: number;
}
export type ClockMode = "recording" | "kick_off" | "custom";

export interface ClockOptions {
  enabled: boolean;
  /** null (older matches) = custom if the anchor reads something other than 0, else recording. */
  mode?: ClockMode | null;
  /** Filled in by the backend from the sync. */
  recording_offset?: number;
  first: ClockAnchor | null;
  second: ClockAnchor | null;
  half_minutes: number;
  home: string;
  away: string;
  home_score: number;
  away_score: number;
  show_score: boolean;
  corner: Corner;
  scale: number;
  opacity: number;
}

export interface FootageWarning {
  code: string;
  title: string;
  detail: string;
  why: string;
}
export interface DiskStatus {
  library_dir: string;
  library_free: number | null;
  output_dir: string;
  output_free: number | null;
  work_bytes: number;
}

export interface CameraId {
  make: string | null;
  model: string | null;
  software: string | null;
  lens_model: string | null;
  focal_mm: number | null;
  focal_35mm: number | null;
  encoder: string | null;
}
export interface CameraIds {
  left: CameraId;
  right: CameraId;
  left_lens: LensChoice | null;
  right_lens: LensChoice | null;
}
export interface LensInfo {
  summary: string;
  source: "metadata" | "auto" | "manual" | "fallback";
  confidence: number;
  camera_model: string | null;
}
