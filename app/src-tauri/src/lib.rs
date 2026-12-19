//! Panorama Studio desktop backend (Tauri v2).
//!
//! All heavy work calls `panorama-core` (and through it reco) as libraries on
//! background threads; the UI only sends commands and listens to events.

mod jobs;
mod notify;
mod preview_worker;
mod settings;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use panorama_core::export::{ExportRequest, QualityPreset, Segment, ViewMode};
use panorama_core::lens::{self, LensCandidate, LensChoice};
use panorama_core::preview::Pose;
use panorama_core::project::{ExportRecord, Library, MatchProject, Venue, now, slug};
use panorama_core::reco_core::calibration::FieldRoi;
use panorama_core::sync::Timeline;
use panorama_core::{calibrate, export, media, prepare, suggest, sync, view};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use jobs::Queue;
use preview_worker::{OpenSpec, PreviewWorker};
use settings::Settings;

/// Shared app state.
pub struct AppState {
    settings: Mutex<Settings>,
    settings_path: PathBuf,
    log_dir: PathBuf,
    queue: Arc<Queue>,
    preview: PreviewWorker,
}

impl AppState {
    fn library(&self) -> anyhow::Result<Library> {
        Library::open(self.settings.lock().unwrap().library_dir.clone())
    }
}

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    format!("{e:#}")
}

/// Turn an engine error into a sentence a non-technical user can act on.
pub fn friendly_error(e: &anyhow::Error) -> String {
    let s = format!("{e:#}").to_lowercase();
    if s.contains("no space") || s.contains("disk full") || s.contains("os error 112") {
        "The disk is full. Free some space or choose another output folder in Settings.".into()
    } else if s.contains("not found") && s.contains("file") {
        "A video file could not be found. Was it moved, renamed or on a disconnected drive?".into()
    } else if s.contains("ffmpeg")
        && (s.contains("could not start") || s.contains("program not found"))
    {
        "The video tools that come with the app are missing. Please reinstall Panorama Studio."
            .into()
    } else if s.contains("graphics card") || s.contains("gpu") || s.contains("adapter") {
        "The graphics card could not be used. Update the graphics driver and try again.".into()
    } else if s.contains("calibration failed") || s.contains("no frames") || s.contains("matches") {
        "The two videos could not be lined up. Check that both cameras see the middle of the pitch, and try another lens profile.".into()
    } else if s.contains("audio") || s.contains("soundtrack") {
        "The cameras could not be synced by sound. Set the offset by hand on the Sync step.".into()
    } else if s.contains("different formats") {
        "Some of the videos for one side come from different cameras or settings. Pick only the files from one phone per side.".into()
    } else if s.contains("model") && s.contains("ai") {
        "The AI model file is missing, so the Broadcast view cannot be made. Reinstall the app or export Full pitch only.".into()
    } else {
        "Something went wrong while processing the video. Use \"Copy details\" and send them to support.".into()
    }
}

// ---------------------------------------------------------------- settings

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn save_settings(state: State<AppState>, settings: Settings) -> CmdResult<()> {
    settings.save(&state.settings_path).map_err(err)?;
    *state.settings.lock().unwrap() = settings;
    Ok(())
}

#[tauri::command]
fn remember_dir(state: State<AppState>, key: String, dir: String) -> CmdResult<()> {
    let mut s = state.settings.lock().unwrap();
    s.last_dirs.insert(key, dir);
    s.save(&state.settings_path).map_err(err)
}

// ---------------------------------------------------------------- info

#[derive(Serialize)]
struct AppInfo {
    version: String,
    engine_version: String,
    lens_profiles: usize,
    log_dir: String,
    library_dir: String,
    source_url: String,
}

#[tauri::command]
fn app_info(app: AppHandle, state: State<AppState>) -> AppInfo {
    AppInfo {
        version: APP_VERSION.into(),
        engine_version: panorama_core::VERSION.into(),
        lens_profiles: lens::database_size(),
        log_dir: state.log_dir.display().to_string(),
        library_dir: state
            .settings
            .lock()
            .unwrap()
            .library_dir
            .display()
            .to_string(),
        source_url: "https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases".into(),
    }
}

#[derive(Serialize)]
struct CheckItem {
    name: String,
    ok: bool,
    level: String,
    detail: String,
    advice: Option<String>,
}

#[tauri::command]
async fn self_check(app: AppHandle, state: State<'_, AppState>) -> CmdResult<Vec<CheckItem>> {
    let (out_dir, lib_dir) = {
        let s = state.settings.lock().unwrap();
        (s.output_dir.clone(), s.library_dir.clone())
    };
    let model = model_path(&app, &state);
    tauri::async_runtime::spawn_blocking(move || {
        let mut v = Vec::new();
        // GPU
        match panorama_core::reco_core::gpu::GpuContext::new_blocking() {
            Ok(g) => v.push(CheckItem {
                name: "Graphics card".into(),
                ok: true,
                level: "ok".into(),
                detail: g.gpu_name().to_string(),
                advice: None,
            }),
            Err(e) => v.push(CheckItem {
                name: "Graphics card".into(),
                ok: false,
                level: "error".into(),
                detail: e.to_string(),
                advice: Some("Install the latest driver from your graphics card maker (NVIDIA, AMD or Intel) and restart.".into()),
            }),
        }
        // FFmpeg + encoders
        let encs = media::available_h264_encoders();
        let hw = encs.iter().any(|e| e != "libx264");
        v.push(CheckItem {
            name: "Video encoder".into(),
            ok: !encs.is_empty(),
            level: if encs.is_empty() {
                "error"
            } else if hw {
                "ok"
            } else {
                "warn"
            }
            .into(),
            detail: if encs.is_empty() {
                format!("ffmpeg not usable ({})", media::tool_path("ffmpeg").display())
            } else {
                encs.join(", ")
            },
            advice: if encs.is_empty() {
                Some("Reinstall Panorama Studio.".into())
            } else if !hw {
                Some("No hardware video encoder found - exports will work but slowly. Update the graphics driver.".into())
            } else {
                None
            },
        });
        // Disk space
        for (label, dir) in [("Output folder", &out_dir), ("Library folder", &lib_dir)] {
            let free = media::free_space_bytes(dir);
            let gb = free.map(|b| b as f64 / 1e9);
            let low = gb.is_some_and(|g| g < 30.0);
            v.push(CheckItem {
                name: format!("Free space ({label})"),
                ok: !low,
                level: if low { "warn" } else { "ok" }.into(),
                detail: match gb {
                    Some(g) => format!("{g:.0} GB free on {}", dir.display()),
                    None => format!("unknown for {}", dir.display()),
                },
                advice: low.then(|| {
                    "A full match needs 30 GB or more while processing. Free space or choose a bigger drive in Settings.".into()
                }),
            });
        }
        // AI model
        let ok = model.as_ref().is_some_and(|m| m.is_file());
        v.push(CheckItem {
            name: "AI model (Broadcast view)".into(),
            ok,
            level: if ok { "ok" } else { "warn" }.into(),
            detail: model.map(|m| m.display().to_string()).unwrap_or_else(|| "not found".into()),
            advice: (!ok).then(|| "Broadcast view is unavailable; Full pitch works. Reinstall to restore the model.".into()),
        });
        Ok(v)
    })
    .await
    .map_err(err)?
}

fn model_path(app: &AppHandle, state: &AppState) -> Option<PathBuf> {
    if let Some(p) = state.settings.lock().unwrap().model_path.clone()
        && p.is_file()
    {
        return Some(p);
    }
    let mut cands = Vec::new();
    if let Ok(r) = app.path().resource_dir() {
        cands.push(r.join("resources").join("yolo26n.onnx"));
        cands.push(r.join("yolo26n.onnx"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(d) = exe.parent()
    {
        cands.push(d.join("yolo26n.onnx"));
        cands.push(d.join("resources").join("yolo26n.onnx"));
    }
    if let Ok(dev) = std::env::var("PANO_MODEL") {
        cands.insert(0, PathBuf::from(dev));
    }
    cands.into_iter().find(|p| p.is_file())
}

// ---------------------------------------------------------------- matches

#[tauri::command]
fn list_matches(state: State<AppState>) -> CmdResult<Vec<MatchProject>> {
    Ok(state.library().map_err(err)?.list_matches())
}

#[tauri::command]
fn get_match(state: State<AppState>, id: String) -> CmdResult<MatchProject> {
    state.library().map_err(err)?.load_match(&id).map_err(err)
}

#[tauri::command]
fn save_match(state: State<AppState>, project: MatchProject) -> CmdResult<()> {
    let mut p = project;
    p.updated = now();
    state.library().map_err(err)?.save_match(&p).map_err(err)
}

#[derive(Deserialize)]
struct NewMatch {
    name: String,
    date: String,
    home: String,
    away: String,
    left_files: Vec<PathBuf>,
    right_files: Vec<PathBuf>,
}

#[tauri::command]
fn create_match(state: State<AppState>, m: NewMatch) -> CmdResult<String> {
    if m.left_files.is_empty() || m.right_files.is_empty() {
        return Err("Add at least one video for each side.".into());
    }
    let lib = state.library().map_err(err)?;
    let name = if m.name.trim().is_empty() {
        format!("{} vs {}", m.home.trim(), m.away.trim())
    } else {
        m.name.trim().to_string()
    };
    let id = lib.new_match_id(&name, &m.date);
    let p = MatchProject {
        id: id.clone(),
        name,
        date: m.date,
        home: m.home,
        away: m.away,
        left_files: m.left_files,
        right_files: m.right_files,
        created: now(),
        updated: now(),
        ..Default::default()
    };
    lib.save_match(&p).map_err(err)?;
    Ok(id)
}

#[tauri::command]
fn delete_match(state: State<AppState>, id: String, delete_exports: bool) -> CmdResult<()> {
    state.preview.close();
    let lib = state.library().map_err(err)?;
    if delete_exports && let Ok(m) = lib.load_match(&id) {
        for e in m.exports {
            let _ = std::fs::remove_file(e.path);
        }
    }
    lib.delete_match(&id).map_err(err)?;
    // Forget finished jobs of the deleted match (a new match may reuse the id).
    state.queue.forget_match(&id);
    Ok(())
}

#[tauri::command]
async fn probe_files(files: Vec<PathBuf>) -> CmdResult<Vec<media::VideoInfo>> {
    tauri::async_runtime::spawn_blocking(move || {
        let ordered = prepare::order_files(&files).map_err(err)?;
        Ok(ordered.into_iter().map(|(_, i)| i).collect())
    })
    .await
    .map_err(err)?
}

/// Plain-language steps of the prepare job with time-left estimates.
/// Keys (translated in strings.ts): read, convert, sound, stability.
struct PrepSteps {
    rep: jobs::Reporter,
    steps: Vec<jobs::JobStep>,
    est: Vec<f64>,
    why: Option<String>,
    cur: usize,
    started: std::time::Instant,
    /// Seconds spent in finished steps / their estimates (speed so far).
    spent: f64,
    spent_est: f64,
    /// Time left as shown, when it was shown, and when it last went up.
    shown: Option<(f64, std::time::Instant)>,
    last_rise: Option<std::time::Instant>,
    /// Step key when a slower step raised the estimate (strings.ts).
    note: Option<String>,
}

impl PrepSteps {
    fn new(rep: &jobs::Reporter, est: Vec<f64>, skip_convert: bool, why: Option<String>) -> Self {
        let steps = ["read", "convert", "sound", "stability"]
            .iter()
            .enumerate()
            .map(|(i, k)| jobs::JobStep {
                label: k.to_string(),
                state: if i == 1 && skip_convert { "skipped" } else { "todo" }.into(),
                progress: 0.0,
                eta_secs: Some(est[i]),
            })
            .collect();
        Self {
            rep: rep.clone(),
            steps,
            est,
            why,
            cur: 0,
            started: std::time::Instant::now(),
            spent: 0.0,
            spent_est: 0.0,
            shown: None,
            last_rise: None,
            note: None,
        }
    }
    fn enter(&mut self, i: usize) {
        for (j, s) in self.steps.iter_mut().enumerate() {
            if j < i && s.state != "skipped" {
                s.state = "done".into();
                s.progress = 1.0;
                s.eta_secs = Some(0.0);
            }
        }
        if i > self.cur && self.steps[self.cur].state == "now" {
            self.spent += self.started.elapsed().as_secs_f64();
            self.spent_est += self.est[self.cur];
        }
        self.steps[i].state = "now".into();
        self.cur = i;
        self.started = std::time::Instant::now();
        self.progress_inner(0.0, "", true);
    }
    /// Progress within the current step; `stage` = the job list text ("" keeps it).
    fn progress(&mut self, f: f64, stage: &str) {
        self.progress_inner(f, stage, false)
    }
    fn progress_inner(&mut self, f: f64, stage: &str, new_step: bool) {
        let i = self.cur;
        let el = self.started.elapsed().as_secs_f64();
        let live = |s: &jobs::JobStep| s.state != "skipped";
        let total: f64 = self.steps.iter().enumerate().filter(|(_, s)| live(s)).map(|(j, _)| self.est[j]).sum();
        let done: f64 = self.steps.iter().enumerate().filter(|(j, s)| live(s) && *j < i).map(|(j, _)| self.est[j]).sum();
        let rest: f64 = self.steps.iter().enumerate().filter(|(j, s)| live(s) && *j > i).map(|(j, _)| self.est[j]).sum();
        // Speed so far vs the estimates, weighted by step size.
        let ratio = ((self.spent + el) / (self.spent_est + self.est[i] * f).max(1.0)).clamp(0.5, 3.0);
        let ratio = if self.spent_est + self.est[i] * f < 5.0 { 1.0 } else { ratio };
        let cur_left = if f > 0.03 { el * (1.0 - f) / f } else { (self.est[i] * ratio - el).max(1.0) };
        let raw = cur_left + rest * ratio;
        let (eta, note) = smooth_eta(self.shown, self.last_rise, raw, new_step);
        if let Some(n) = note {
            self.note = n.then(|| self.steps[i].label.clone());
        }
        if self.shown.is_some_and(|(v, _)| eta > v) {
            self.last_rise = Some(std::time::Instant::now());
        }
        self.shown = Some((eta, std::time::Instant::now()));
        self.steps[i].progress = f;
        self.steps[i].eta_secs = None;
        let overall = (done + self.est[i] * f) / total.max(1.0);
        let stage = if stage.is_empty() { self.rep_stage() } else { stage.to_string() };
        self.rep.update(overall.min(0.99), &stage, None, Some(eta));
        let why = match (&self.why, &self.note) {
            (w, Some(n)) => Some(format!("{}|slower:{n}", w.clone().unwrap_or_default())),
            (w, None) => w.clone(),
        };
        self.rep.set_steps(self.steps.clone(), why);
    }
    fn rep_stage(&self) -> String {
        match self.cur {
            0 => "Reading the videos",
            1 => "Converting videos",
            2 => "Matching the sound",
            _ => "Checking camera stability",
        }
        .into()
    }
}

/// One steady "time left": counts down between updates, moves 20 % of the
/// way to the new raw estimate each update, and rises by at most 10 % at once
/// (and at most every 10 s), unless a new, slower step starts. Returns the
/// value and Some(true) when a slower step raised it (Some(false) clears the
/// note when a new step starts without raising it).
fn smooth_eta(
    shown: Option<(f64, std::time::Instant)>,
    last_rise: Option<std::time::Instant>,
    raw: f64,
    new_step: bool,
) -> (f64, Option<bool>) {
    let Some((v, at)) = shown else { return (raw.max(0.0), None) };
    let ticking = (v - at.elapsed().as_secs_f64()).max(0.0);
    if new_step {
        if raw > ticking * 1.1 + 5.0 {
            return (raw, Some(true));
        }
        return (ticking.min(raw.max(0.0)), Some(false));
    }
    let target = ticking + 0.2 * (raw - ticking);
    if target <= ticking {
        return (target.max(0.0), None);
    }
    let may_rise = last_rise.is_none_or(|t| t.elapsed().as_secs_f64() >= 10.0);
    if may_rise { (target.min(ticking * 1.1), None) } else { (ticking, None) }
}

/// Runs `work` while a ticker moves the current step along its estimate (steps
/// without their own progress).
fn with_ticker<T>(steps: &std::sync::Arc<Mutex<PrepSteps>>, work: impl FnOnce() -> T) -> T {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (s2, stop2) = (steps.clone(), stop.clone());
    let h = std::thread::spawn(move || {
        while !stop2.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(700));
            let mut s = s2.lock().unwrap();
            let f = (s.started.elapsed().as_secs_f64() / s.est[s.cur].max(1.0)).min(0.95);
            s.progress(f, "");
        }
    });
    let r = work();
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = h.join();
    r
}

/// What prepare will do, and why a slow step runs (key for strings.ts):
/// "fps:<left>:<right>", "hdr:<side>", "size", "join:<side>:<n>".
fn prepare_plan(left: &[PathBuf], right: &[PathBuf]) -> (bool, Option<String>, f64) {
    let (Ok(l), Ok(r)) = (prepare::order_files(left), prepare::order_files(right)) else {
        return (true, None, 600.0);
    };
    let (li, ri) = (&l[0].1, &r[0].1);
    let t = prepare::choose_target(li, ri);
    let convert = prepare::needs_reencode(li, &t) || prepare::needs_reencode(ri, &t);
    let dur = |v: &Vec<(PathBuf, media::VideoInfo)>| v.iter().map(|(_, i)| i.duration).sum::<f64>();
    let d = dur(&l).max(dur(&r));
    let why = if (li.fps() - ri.fps()).abs() > 0.5 {
        Some(format!("fps:{:.0}:{:.0}", li.fps(), ri.fps()))
    } else if li.is_hdr() || ri.is_hdr() {
        Some(format!("hdr:{}", if li.is_hdr() && ri.is_hdr() { "both" } else if li.is_hdr() { "left" } else { "right" }))
    } else if convert {
        Some("size".into())
    } else if l.len() > 1 || r.len() > 1 {
        let (side, n) = if l.len() >= r.len() { ("left", l.len()) } else { ("right", r.len()) };
        Some(format!("join:{side}:{n}"))
    } else {
        None
    };
    // Rough speed: HDR conversion ~2x real time, SDR ~4x, joining ~40x (both sides).
    let est = if !convert && l.len() + r.len() == 2 {
        0.0
    } else if !convert {
        2.0 * d / 40.0
    } else if li.is_hdr() || ri.is_hdr() {
        2.0 * d / 2.0
    } else {
        2.0 * d / 4.0
    };
    (!convert && l.len() + r.len() == 2, why, est.max(5.0))
}

/// Prepare + sync + suggestion as one background job.
#[tauri::command]
fn start_analysis(app: AppHandle, state: State<AppState>, id: String) -> CmdResult<u64> {
    let lib = state.library().map_err(err)?;
    let m = lib.load_match(&id).map_err(err)?;
    let encoder = {
        let s = state.settings.lock().unwrap();
        (!s.encoder.is_empty()).then(|| s.encoder.clone())
    };
    let title = format!("Preparing videos - {}", m.name);
    let job_id = state.queue.push(
        &app,
        &id,
        "prepare",
        &title,
        Box::new(move |rep| {
            let mut m = lib.load_match(&m.id)?;
            let work = lib.match_dir(&m.id).join("work");
            rep.update(0.01, "Checking videos", None, None);
            let (skip_convert, why, conv_est) = prepare_plan(&m.left_files, &m.right_files);
            let dur_est = m
                .left_files
                .iter()
                .chain(&m.right_files)
                .filter_map(|p| media::probe(p).ok())
                .map(|i| i.duration)
                .sum::<f64>()
                / 2.0;
            let steps = std::sync::Arc::new(Mutex::new(PrepSteps::new(
                &rep,
                vec![3.0, conv_est, 3.0 + dur_est / 150.0, 3.0 + dur_est / 60.0],
                skip_convert,
                why,
            )));
            steps.lock().unwrap().enter(0);
            if !skip_convert {
                steps.lock().unwrap().enter(1);
            }
            let pair = prepare::prepare_pair(
                &m.left_files,
                &m.right_files,
                &prepare::PrepareOptions {
                    work_dir: work,
                    encoder,
                },
                &rep.cancel,
                |p| {
                    // Left then right: each side is half of this step.
                    let base = if p.stage.contains("right") { 0.5 } else { 0.0 };
                    steps.lock().unwrap().progress(base + 0.5 * p.fraction, &p.stage)
                },
            )?;
            let fps = pair.target.fps();
            m.prepared = Some(pair.clone());
            m.updated = now();
            lib.save_match(&m)?;

            steps.lock().unwrap().enter(2);
            let s = with_ticker(&steps, || sync::analyse(&pair.left.path, &pair.right.path, fps))?;
            m.sync = Some(s.clone());
            m.sync_override = None;
            lib.save_match(&m)?;

            steps.lock().unwrap().enter(3);
            let tl = Timeline {
                offset_frames: s.offset_frames,
                fps,
                left_duration: pair.left.info.duration,
                right_duration: pair.right.info.duration,
            };
            let sug = with_ticker(&steps, || suggest::suggest(&pair.left.path, &pair.right.path, &tl, &rep.cancel))?;
            m.segments = match sug.half_time {
                Some((a, b)) => vec![
                    Segment {
                        start: sug.start,
                        end: a,
                    },
                    Segment {
                        start: b,
                        end: sug.end,
                    },
                ],
                None => vec![Segment {
                    start: sug.start,
                    end: sug.end,
                }],
            };
            m.suggestion = Some(sug);
            // Thumbnail from the left camera, middle of the match.
            let thumb = lib.match_dir(&m.id).join("thumb.jpg");
            let mid = m
                .suggestion
                .as_ref()
                .map(|sg| suggest::steady_point(sg, tl.duration() / 2.0, 1.0, 0.0, tl.duration()))
                .unwrap_or(tl.duration() / 2.0);
            if let Ok(img) = media::grab_frame(&pair.left.path, tl.to_left(mid), 480)
            {
                let _ = img.save(&thumb);
                m.thumbnail = Some(thumb);
            }
            m.updated = now();
            lib.save_match(&m)?;
            Ok(())
        }),
    );
    Ok(job_id)
}

#[tauri::command]
fn set_sync_override(
    state: State<AppState>,
    id: String,
    frames: Option<i64>,
) -> CmdResult<MatchProject> {
    let lib = state.library().map_err(err)?;
    let mut m = lib.load_match(&id).map_err(err)?;
    m.sync_override = frames;
    m.updated = now();
    lib.save_match(&m).map_err(err)?;
    Ok(m)
}

/// Error text when previews need cleaned-up working files.
const WORK_GONE: &str = "The working videos were removed after export to save space. Press \"Re-create working files\" on the match page (takes a few minutes); exports re-create them automatically.";

fn timeline_of(m: &MatchProject) -> anyhow::Result<(Timeline, PathBuf, PathBuf)> {
    let p = m
        .prepared
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("videos are not prepared yet"))?;
    Ok((
        Timeline {
            offset_frames: m.sync_offset(),
            fps: p.target.fps(),
            left_duration: p.left.info.duration,
            right_duration: p.right.info.duration,
        },
        p.left.path.clone(),
        p.right.path.clone(),
    ))
}

#[derive(Serialize)]
struct CameraFrames {
    left: String,
    right: String,
    duration: f64,
}

/// Left and right camera frames at timeline time `t` (sync check, outline drawing).
/// Test copies only: PANO_TEST_DELAY_MS slows the preview commands down so
/// the guided tour's "wait for the preview" can be checked.
async fn test_delay() {
    if let Some(ms) = std::env::var("PANO_TEST_DELAY_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        let _ = tauri::async_runtime::spawn_blocking(move || {
            std::thread::sleep(std::time::Duration::from_millis(ms))
        })
        .await;
    }
}

#[tauri::command]
async fn camera_frames(
    state: State<'_, AppState>,
    id: String,
    t: f64,
    width: u32,
) -> CmdResult<CameraFrames> {
    test_delay().await;
    let m = state.library().map_err(err)?.load_match(&id).map_err(err)?;
    if m.prepared_missing() {
        return Err(WORK_GONE.into());
    }
    let (tl, l, r) = timeline_of(&m).map_err(err)?;
    let spec = OpenSpec {
        key: format!("{id}:raw"),
        left: l,
        right: r,
        timeline: tl,
        calibration: None,
        size: (16, 16),
        outline: None,
    };
    let (left, right) = state
        .preview
        .cameras(spec, t.clamp(0.0, tl.duration()), width)
        .map_err(err)?;
    Ok(CameraFrames {
        left,
        right,
        duration: tl.duration(),
    })
}

/// Prepared video of one side ("left" | "right") and its length.
fn side_video(state: &AppState, id: &str, side: &str) -> anyhow::Result<(PathBuf, f64)> {
    let m = state.library()?.load_match(id)?;
    if m.prepared_missing() {
        anyhow::bail!(WORK_GONE);
    }
    let p = m
        .prepared
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("videos are not prepared yet"))?;
    let s = if side == "right" { &p.right } else { &p.left };
    Ok((s.path.clone(), s.info.duration))
}

#[derive(Serialize)]
struct SideFrame {
    image: String,
    duration: f64,
}

/// One camera's frame at its own video time `t` (manual sync: each side scrubs on its own).
#[tauri::command]
async fn side_frame(state: State<'_, AppState>, id: String, side: String, t: f64, width: u32) -> CmdResult<SideFrame> {
    let (path, duration) = side_video(&state, &id, &side).map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || {
        use base64::Engine;
        let img = media::grab_frame(&path, t.clamp(0.0, (duration - 0.05).max(0.0)), width).map_err(err)?;
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 82)
            .encode_image(&img)
            .map_err(err)?;
        Ok(SideFrame {
            image: format!("data:image/jpeg;base64,{}", base64::engine::general_purpose::STANDARD.encode(jpeg)),
            duration,
        })
    })
    .await
    .map_err(err)?
}

/// Sound loudness around `start .. start + secs` of one side, as `n` peaks (0..1,
/// scaled to the loudest in the window), to spot a clap or a whistle.
#[tauri::command]
async fn audio_peaks(state: State<'_, AppState>, id: String, side: String, start: f64, secs: f64, n: usize) -> CmdResult<Vec<f32>> {
    let (path, _) = side_video(&state, &id, &side).map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || {
        let n = n.clamp(16, 2000);
        let pcm = media::extract_audio_pcm(&path, 8000, start.max(0.0), Some(secs.max(0.1))).map_err(err)?;
        // Window starts before 0: pad so the peaks stay aligned with time.
        let pad = ((-start).max(0.0) * 8000.0) as usize;
        let total = (secs * 8000.0) as usize;
        let per = (total / n).max(1);
        let mut out = vec![0f32; n];
        for (i, v) in out.iter_mut().enumerate() {
            let a = (i * per).saturating_sub(pad);
            let b = ((i + 1) * per).saturating_sub(pad).min(pcm.len());
            if (i + 1) * per > pad && a < b {
                *v = pcm[a..b].iter().map(|x| x.unsigned_abs()).max().unwrap_or(0) as f32;
            }
        }
        let max = out.iter().cloned().fold(1.0, f32::max);
        Ok(out.into_iter().map(|v| v / max).collect())
    })
    .await
    .map_err(err)?
}

#[derive(Deserialize)]
struct PreviewReq {
    id: String,
    t: Option<f64>,
    step: Option<f64>,
    /// "full" (full-pitch view) or "wide" (reco default 16:9 view).
    view: String,
    width: u32,
    /// Venue to use instead of the match's (venue setup step).
    venue: Option<Venue>,
    /// Explicit pose (manual framing preview).
    #[serde(default)]
    pose: Option<Pose>,
    /// Draw the field outline over the picture.
    #[serde(default)]
    outline: bool,
    /// Output aspect for an explicit pose (default 32:9).
    #[serde(default)]
    aspect: Option<f32>,
    /// Draw this match clock / score bug (Export preview).
    #[serde(default)]
    clock: Option<panorama_core::clock::ClockOptions>,
}

/// Burn the score bug into a preview data URL.
fn clock_on_data_url(
    url: &str,
    clock: &panorama_core::clock::ClockOptions,
    t: f64,
) -> anyhow::Result<String> {
    use base64::Engine;
    let b64 = url.split_once(',').map(|(_, b)| b).unwrap_or(url);
    let jpeg = base64::engine::general_purpose::STANDARD.decode(b64)?;
    let out = panorama_core::clock::overlay_jpeg(&jpeg, clock, t)?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(out)
    ))
}

/// Save the match clock / score bug settings.
#[tauri::command]
fn save_clock(
    state: State<AppState>,
    id: String,
    clock: panorama_core::clock::ClockOptions,
) -> CmdResult<MatchProject> {
    let lib = state.library().map_err(err)?;
    let mut m = lib.load_match(&id).map_err(err)?;
    m.clock = Some(clock);
    m.updated = now();
    lib.save_match(&m).map_err(err)?;
    Ok(m)
}

#[derive(Serialize)]
struct PreviewFrame {
    image: String,
    t: f64,
    duration: f64,
}

/// Stitched preview frame (JPEG data URL).
#[tauri::command]
async fn stitched_frame(state: State<'_, AppState>, req: PreviewReq) -> CmdResult<PreviewFrame> {
    test_delay().await;
    let lib = state.library().map_err(err)?;
    let m = lib.load_match(&req.id).map_err(err)?;
    if m.prepared_missing() {
        return Err(WORK_GONE.into());
    }
    let (tl, l, r) = timeline_of(&m).map_err(err)?;
    let venue = match req.venue {
        Some(v) => v,
        None => {
            let vid = m.venue_id.clone().ok_or("Set up the venue first.")?;
            lib.load_venue(&vid).map_err(err)?
        }
    };
    let mut venue = venue;
    let cal = venue
        .effective_calibration()
        .ok_or("The venue is not calibrated yet.")?;
    let color = Some(panorama_core::frame::color_with(
        m.color_match,
        &venue.adjust,
    ));
    let seam = venue.seam_offset;
    let w = req.width.max(320) & !3;
    let (pose, size) = if let Some(mut p) = req.pose {
        // Manual framing preview at the full-pitch aspect.
        p.color = color;
        p.seam = seam;
        p.fill = true;
        p.fill_style = venue.fill_style.engine();
        p.fill_color = venue.fill_color;
        let a = req.aspect.unwrap_or(3840.0 / 1080.0).clamp(0.5, 8.0);
        (p, (w, ((w as f32 / a).round() as u32).max(2) & !1))
    } else if req.view == "full" {
        let v = tauri::async_runtime::spawn_blocking({
            let mut v2 = venue.clone();
            move || v2.resolve_view(3840, 1080).map(|v| (v, v2))
        })
        .await
        .map_err(err)?
        .map_err(err)?;
        let (v, updated) = v;
        if updated.full_pitch_views.len() != venue.full_pitch_views.len()
            || venue.view_for(3840, 1080) != Some(v)
        {
            venue = updated;
            let _ = lib.save_venue(&venue);
        }
        let h = ((w as f32 / v.aspect).round() as u32).max(2) & !1;
        let mut p = Pose::from_view(&v);
        p.color = color;
        p.seam = seam;
        p.fill = true;
        p.fill_style = venue.fill_style.engine();
        p.fill_color = venue.fill_color;
        (p, (w, h))
    } else {
        (
            Pose {
                yaw: 0.0,
                pitch: 0.0,
                fov: 75.0,
                cylindrical: false,
                fill: false,
                color,
                frame: None,
                seam: 0.0,
                fill_style: 0,
                fill_color: None,
            },
            (w, (w * 9 / 16) & !1),
        )
    };
    let spec = OpenSpec {
        key: format!("{}:stitched", req.id),
        left: l,
        right: r,
        timeline: tl,
        calibration: Some(cal),
        size,
        outline: if req.outline {
            venue.field_roi.clone()
        } else {
            None
        },
    };
    let t = req.t.map(|t| t.clamp(0.0, (tl.duration() - 0.1).max(0.0)));
    let (mut image, t) = state
        .preview
        .stitched(spec, t, req.step, pose)
        .map_err(err)?;
    if let Some(c) = &req.clock {
        image = clock_on_data_url(&image, &m.clock_with_offset(c), t).map_err(err)?;
    }
    Ok(PreviewFrame {
        image,
        t,
        duration: tl.duration(),
    })
}

// ---------------------------------------------------------------- lenses & venues

#[tauri::command]
fn lens_search(query: String, width: u32, height: u32) -> Vec<LensCandidate> {
    if query.trim().is_empty() {
        // Common phone main lenses (+ ultra-wides) instead of one fixed model.
        return panorama_core::lensdetect::generic_candidates(width.max(1), height.max(1));
    }
    lens::search(&query, width, height)
}

#[tauri::command]
fn lens_default(model: Option<String>, width: u32, height: u32) -> Option<LensChoice> {
    lens::preset_for_model(model.as_deref().unwrap_or("iPhone 13"), width, height)
        .or_else(|| lens::default_preset(width, height))
}

/// The whole lens database for the picker (brand -> model -> lens).
#[tauri::command]
async fn lens_catalog(width: u32, height: u32) -> CmdResult<Vec<lens::CatalogEntry>> {
    tauri::async_runtime::spawn_blocking(move || lens::catalog(width, height)).await.map_err(err)
}

#[tauri::command]
fn lens_choose(state: State<AppState>, candidate: LensCandidate, width: u32, height: u32) -> CmdResult<LensChoice> {
    {
        // "Recently used" at the top of the picker.
        let mut s = state.settings.lock().unwrap();
        let key = format!("{}|{}", candidate.camera, candidate.lens);
        s.recent_lenses.retain(|k| *k != key);
        s.recent_lenses.insert(0, key);
        s.recent_lenses.truncate(6);
        let _ = s.save(&state.settings_path);
    }
    let p = lens::load(&candidate).map_err(err)?;
    Ok(LensChoice {
        params: lens::scale_to(&p, width, height),
        candidate: Some(candidate),
    })
}

#[tauri::command]
fn list_venues(state: State<AppState>) -> CmdResult<Vec<Venue>> {
    Ok(state.library().map_err(err)?.list_venues())
}

#[tauri::command]
fn get_venue(state: State<AppState>, id: String) -> CmdResult<Venue> {
    state.library().map_err(err)?.load_venue(&id).map_err(err)
}

/// Use an existing venue for a match (skips calibration).
#[tauri::command]
fn use_venue(state: State<AppState>, id: String, venue_id: String) -> CmdResult<MatchProject> {
    let lib = state.library().map_err(err)?;
    let mut m = lib.load_match(&id).map_err(err)?;
    let v = lib.load_venue(&venue_id).map_err(err)?;
    if let (Some(p), Some((w, h))) = (&m.prepared, v.video_size)
        && (p.target.width, p.target.height) != (w, h)
    {
        return Err(format!(
            "This venue was set up for {w}x{h} video but these videos are {}x{}. Run Auto-calibrate instead.",
            p.target.width, p.target.height
        ));
    }
    m.venue_id = Some(venue_id.clone());
    m.updated = now();
    lib.save_match(&m).map_err(err)?;
    let mut s = state.settings.lock().unwrap();
    s.last_venue = Some(venue_id);
    let _ = s.save(&state.settings_path);
    Ok(m)
}

#[derive(Deserialize)]
struct CalibrateReq {
    id: String,
    venue_name: String,
    venue_id: Option<String>,
    /// None = detect automatically.
    left_lens: Option<LensChoice>,
    /// None = detect automatically.
    right_lens: Option<LensChoice>,
    field_roi: Option<FieldRoi>,
}

/// What the original files say about each phone (metadata only, quick).
#[derive(Serialize)]
struct CameraIds {
    left: panorama_core::lensdetect::CameraId,
    right: panorama_core::lensdetect::CameraId,
    /// Preset each would get from its metadata (None = needs detection).
    left_lens: Option<LensChoice>,
    right_lens: Option<LensChoice>,
}

#[tauri::command]
async fn camera_ids(state: State<'_, AppState>, id: String) -> CmdResult<CameraIds> {
    let lib = state.library().map_err(err)?;
    let m = lib.load_match(&id).map_err(err)?;
    let (w, h) = m
        .prepared
        .as_ref()
        .map(|p| (p.target.width, p.target.height))
        .unwrap_or((1920, 1080));
    tauri::async_runtime::spawn_blocking(move || {
        let ident = |files: &Vec<PathBuf>| {
            files
                .first()
                .and_then(|p| panorama_core::lensdetect::identify(p).ok())
                .unwrap_or_default()
        };
        let (l, r) = (ident(&m.left_files), ident(&m.right_files));
        let preset = |c: &panorama_core::lensdetect::CameraId| {
            c.model.as_ref().and_then(|model| {
                lens::preset_for_model(model, w, h).filter(|ch| {
                    ch.candidate
                        .as_ref()
                        .is_some_and(|k| k.camera.to_lowercase().ends_with(&model.to_lowercase()))
                })
            })
        };
        Ok(CameraIds {
            left_lens: preset(&l),
            right_lens: preset(&r),
            left: l,
            right: r,
        })
    })
    .await
    .map_err(err)?
}

/// Auto-calibrate (background job): calibration + full-pitch view -> venue.
#[tauri::command]
fn start_calibration(app: AppHandle, state: State<AppState>, req: CalibrateReq) -> CmdResult<u64> {
    let lib = state.library().map_err(err)?;
    let m = lib.load_match(&req.id).map_err(err)?;
    if m.prepared_missing() {
        return Err(WORK_GONE.into());
    }
    let (tl, l, r) = timeline_of(&m).map_err(err)?;
    let settings_path = state.settings_path.clone();
    let title = format!("Calibrating - {}", req.venue_name);
    let id = req.id.clone();
    let queue_key = id.clone();
    // A new calibration (e.g. a lens picked while one runs) replaces the old one.
    for j in state.queue.list() {
        if j.match_id == id && j.kind == "calibrate" && matches!(j.status, jobs::Status::Queued | jobs::Status::Running) {
            state.queue.cancel(&app, j.id);
        }
    }
    let job = state.queue.push(
        &app,
        &queue_key,
        "calibrate",
        &title,
        Box::new(move |rep| {
            // Sample frames inside the suggested match window when known
            // (avoids moments when the phones were still being set up).
            let (skip_start, skip_end) = m
                .suggestion
                .as_ref()
                .map(|s| (s.start, (tl.duration() - s.end).max(0.0)))
                .unwrap_or((0.0, 0.0));
            // Lenses: chosen by hand, or automatic per camera (metadata,
            // else iPhone 13 1x).
            let p0 = m.prepared.as_ref().expect("prepared");
            let manual_info = |c: &LensChoice| panorama_core::project::LensInfo {
                summary: c
                    .candidate
                    .as_ref()
                    .map(|k| {
                        format!(
                            "{} (chosen by hand)",
                            panorama_core::lensdetect::short_label(k)
                        )
                    })
                    .unwrap_or_else(|| "custom profile (chosen by hand)".into()),
                source: panorama_core::lensdetect::LensSource::Manual,
                confidence: 1.0,
                camera_model: None,
            };
            let (left_lens, right_lens, lens_info) =
                if let (Some(a), Some(b)) = (&req.left_lens, &req.right_lens) {
                    (a.clone(), b.clone(), [manual_info(a), manual_info(b)])
                } else {
                    rep.update(0.02, "Identifying the phones and lenses", None, None);
                    // Automatic: phone model from the file, else iPhone 13 1x.
                    // Never guessed from calibration scores.
                    let det = panorama_core::lensdetect::automatic(
                        &m.left_files,
                        &m.right_files,
                        p0.target.width,
                        p0.target.height,
                    )?;
                    for (side, d) in ["left", "right"].iter().zip(det.iter()) {
                        log::info!("lens {side}: {} [{:?}]", d.summary(), d.camera.model);
                    }
                    let info = |d: &panorama_core::lensdetect::LensDetection| {
                        panorama_core::project::LensInfo {
                            summary: d.summary(),
                            source: d.source,
                            confidence: d.confidence,
                            camera_model: d.camera.display(),
                        }
                    };
                    let [dl, dr] = det;
                    let a = req.left_lens.clone().unwrap_or_else(|| dl.choice.clone());
                    let b = req.right_lens.clone().unwrap_or_else(|| dr.choice.clone());
                    let il = if req.left_lens.is_some() {
                        manual_info(&a)
                    } else {
                        info(&dl)
                    };
                    let ir = if req.right_lens.is_some() {
                        manual_info(&b)
                    } else {
                        info(&dr)
                    };
                    (a, b, [il, ir])
                };
            rep.update(0.5, "Matching the two cameras", None, None);
            let mut req2 = calibrate::CalibrateRequest {
                left: l.clone(),
                right: r.clone(),
                left_lens: left_lens.params.clone(),
                right_lens: right_lens.params.clone(),
                sync_offset_frames: tl.offset_frames,
                num_frames: 8,
                skip_start_secs: tl.to_left(skip_start),
                skip_end_secs: skip_end,
                field_roi: req.field_roi.clone(),
            };
            let out = match calibrate::calibrate(&req2) {
                Ok(o) => o,
                Err(e) => {
                    log::warn!(
                        "calibration in match window failed ({e:#}); retrying over whole video"
                    );
                    req2.skip_start_secs = 0.0;
                    req2.skip_end_secs = 0.0;
                    calibrate::calibrate(&req2)?
                }
            };
            if rep.cancel.load(std::sync::atomic::Ordering::Relaxed) {
                anyhow::bail!("cancelled");
            }
            rep.update(0.6, "Finding the full-pitch view", None, None);
            let p = m.prepared.as_ref().expect("prepared");
            // No outline drawn: suggest one from the green area.
            let (a, b) = m
                .suggestion
                .as_ref()
                .map(|s| (s.start, s.end))
                .unwrap_or((0.0, tl.duration()));
            let field_roi = match req.field_roi.clone() {
                Some(r) => Some(r),
                None => {
                    rep.update(0.55, "Finding the pitch", None, None);
                    match panorama_core::pitch::detect(&l, &r, &tl, a, b) {
                        Ok(r) => Some(r),
                        Err(e) => {
                            log::warn!("pitch detection failed: {e:#}");
                            None
                        }
                    }
                }
            };
            let mut venue = Venue {
                id: req
                    .venue_id
                    .clone()
                    .unwrap_or_else(|| slug(&req.venue_name)),
                name: req.venue_name.clone(),
                left_lens: Some(left_lens.clone()),
                right_lens: Some(right_lens.clone()),
                calibration: Some(out.calibration.clone()),
                field_roi,
                full_pitch_views: Vec::new(),
                video_size: Some((p.target.width, p.target.height)),
                framing: view::Framing::FitPitch,
                cylindrical: true,
                manual: None,
                framing_confirmed: false,
                updated: now(),
                lens_info: Some(lens_info),
                lens_reset: false,
                projection: None,
                panini: 1.0,
                manual_frame: None,
                adjust: Default::default(),
                seam_offset: 0.0,
                blend: None,
                fill_style: Default::default(),
                fill_color: None,
                curve: 0.0,
                flat_aspect: None,
                alert_dismissed: None,
            };
            if let Some(old) = req.venue_id.as_ref().and_then(|id| lib.load_venue(id).ok()) {
                venue.projection = old.projection;
                venue.panini = old.panini;
                venue.adjust = old.adjust;
                venue.seam_offset = old.seam_offset;
                venue.blend = old.blend;
                venue.fill_style = old.fill_style;
                venue.fill_color = old.fill_color;
                venue.curve = old.curve;
                venue.flat_aspect = old.flat_aspect;
                venue.cylindrical = old.cylindrical;
            }
            for (i, (w, h)) in [(3840u32, 1080u32), (1920, 1080)].into_iter().enumerate() {
                venue.resolve_view(w, h)?;
                rep.update(
                    0.6 + 0.15 * (i + 1) as f64,
                    "Finding the full-pitch view",
                    None,
                    None,
                );
            }
            rep.update(0.92, "Matching the cameras' colours", None, None);
            let color = panorama_core::color::compute(&out.calibration, &l, &r, &tl, a, b)
                .map(|c| c.transfer)
                .ok();
            let lib = Library::open(lib.root.clone())?;
            lib.save_venue(&venue)?;
            let mut m = lib.load_match(&id)?;
            m.venue_id = Some(venue.id.clone());
            m.color_match = color;
            m.updated = now();
            lib.save_match(&m)?;
            let mut s = Settings::load(&settings_path);
            s.last_venue = Some(venue.id.clone());
            let _ = s.save(&settings_path);
            log::info!(
                "calibrated venue {}: confidence {:.2}, {} matches",
                venue.id,
                out.confidence,
                out.total_matches
            );
            Ok(())
        }),
    );
    Ok(job)
}

/// Suggest a field outline from the green area of the pitch.
#[tauri::command]
async fn detect_pitch(state: State<'_, AppState>, id: String) -> CmdResult<FieldRoi> {
    pitch_detect_inner(state, id).await.map(|(r, _)| r)
}

/// Pitch boundary per camera (normalised points) for snapping outline points.
#[tauri::command]
async fn pitch_edges(state: State<'_, AppState>, id: String) -> CmdResult<[Vec<[f64; 2]>; 2]> {
    pitch_detect_inner(state, id).await.map(|(_, e)| e)
}

async fn pitch_detect_inner(
    state: State<'_, AppState>,
    id: String,
) -> CmdResult<(FieldRoi, [Vec<[f64; 2]>; 2])> {
    let m = state.library().map_err(err)?.load_match(&id).map_err(err)?;
    if m.prepared_missing() {
        return Err(WORK_GONE.into());
    }
    let (tl, l, r) = timeline_of(&m).map_err(err)?;
    let (a, b) = m
        .suggestion
        .as_ref()
        .map(|s| (s.start, s.end))
        .unwrap_or((0.0, tl.duration()));
    tauri::async_runtime::spawn_blocking(move || {
        panorama_core::pitch::detect_with_edges(&l, &r, &tl, a, b)
    })
    .await
    .map_err(err)?
    .map_err(|e| {
        format!("Could not find the pitch automatically ({e:#}). Please draw the outline by hand.")
    })
}

/// Render size for a full-pitch export of `w`x`h`: the picture's own shape
/// fitted inside, padded (letterboxed) when it is wider than the export.
fn full_render_size(venue: &Venue, w: u32, h: u32) -> (u32, u32, Option<(u32, u32)>) {
    let a = venue.picture_aspect().unwrap_or(3840.0 / 1080.0);
    let out = w as f32 / h as f32;
    if out < a - 0.05 {
        // Wider picture than the export: full width, letterboxed.
        (w, ((w as f32 / a).round() as u32).max(2) & !1, Some((w, h)))
    } else if out > a + 0.05 && venue.picture_aspect().is_some() {
        // Narrower Flat (cropped) picture: full height, its own width.
        ((((h as f32 * a).round() as u32).max(4)) & !3, h, None)
    } else {
        (w, h, None)
    }
}

#[derive(Deserialize)]
struct FramingReq {
    venue_id: String,
    framing: view::Framing,
    cylindrical: bool,
    manual: Option<(f32, f32, f32)>,
    confirmed: bool,
    /// "auto" | "flat" | "curved" | "panini" (missing = unchanged).
    #[serde(default)]
    projection: Option<String>,
    #[serde(default)]
    panini: Option<f32>,
    /// Manual frame with independent edges (lens shift).
    #[serde(default)]
    manual_frame: Option<panorama_core::frame::Frame>,
    #[serde(default)]
    adjust: Option<[panorama_core::frame::CameraAdjust; 2]>,
    #[serde(default)]
    seam_offset: Option<f32>,
    /// Some(None) clears the override.
    #[serde(default)]
    blend: Option<Option<f32>>,
    /// Back to the automatic framing (Fit pitch, auto projection, no adjustments).
    #[serde(default)]
    reset: bool,
    #[serde(default)]
    fill_style: Option<panorama_core::frame::FillStyle>,
    #[serde(default)]
    fill_color: Option<[f32; 3]>,
    /// Curved: straightening (0 = full cylinder .. 0.6).
    #[serde(default)]
    curve: Option<f32>,
    /// Flat (cropped) picture shape; 0 = the export's.
    #[serde(default)]
    flat_aspect: Option<f32>,
    /// The projection alert was closed at this severity.
    #[serde(default)]
    dismiss_alert: Option<f32>,
}

#[derive(Serialize)]
struct FramingGeometry {
    /// Projection centre (radians, reco yaw).
    centre_yaw: f32,
    /// Outline per camera as [lon, lat] degrees relative to the centre.
    outline: [Vec<[f32; 2]>; 2],
    /// Cameras whose outline runs into the picture edge ("left" / "right").
    corner_warnings: Vec<String>,
    /// Share of the outline outside the current 3840x1080 frame (0-1).
    outline_outside: f32,
}

/// Geometry for the framing overview (outline, centre, warnings).
#[tauri::command]
async fn framing_geometry(
    state: State<'_, AppState>,
    venue_id: String,
) -> CmdResult<FramingGeometry> {
    let lib = state.library().map_err(err)?;
    let mut v = lib.load_venue(&venue_id).map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || {
        let cal = v
            .effective_calibration()
            .ok_or("The venue is not calibrated yet.")?;
        let centre = panorama_core::frame::centre_yaw(&cal);
        let roi = v.field_roi.clone().unwrap_or(FieldRoi {
            left: Vec::new(),
            right: Vec::new(),
        });
        let view = v.resolve_view(3840, 1080).map_err(err)?;
        let outside = match (&view.frame, roi.left.len() >= 3 && roi.right.len() >= 3) {
            (Some(f), true) => panorama_core::frame::outline_outside(&cal, &roi, f),
            (None, true) if !view.cylindrical => panorama_core::frame::outline_outside_flat(
                &cal,
                &roi,
                view.yaw,
                view.pitch,
                view.fov,
                view.aspect,
            ),
            _ => 0.0,
        };
        Ok(FramingGeometry {
            centre_yaw: centre,
            outline: panorama_core::frame::outline_lonlat(&cal, &roi, centre),
            corner_warnings: panorama_core::frame::corner_warnings(&roi),
            outline_outside: outside,
        })
    })
    .await
    .map_err(err)?
}

/// Fit-pitch frame for each projection, scored (for the comparison strip).
#[tauri::command]
async fn projection_options(
    state: State<'_, AppState>,
    venue_id: String,
) -> CmdResult<Vec<panorama_core::frame::ProjectionOption>> {
    test_delay().await;
    let lib = state.library().map_err(err)?;
    let v = lib.load_venue(&venue_id).map_err(err)?;
    tauri::async_runtime::spawn_blocking(move || {
        if v.effective_calibration().is_none() {
            return Err("The venue is not calibrated yet.".to_string());
        }
        if !v
            .field_roi
            .as_ref()
            .is_some_and(|r| r.left.len() >= 3 && r.right.len() >= 3)
        {
            return Err("Draw or find the field outline first.".to_string());
        }
        v.projection_options(3840, 1080).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Change how the full-pitch view is framed; recomputes the default view.
#[tauri::command]
async fn set_venue_framing(state: State<'_, AppState>, req: FramingReq) -> CmdResult<Venue> {
    let lib = state.library().map_err(err)?;
    let mut v = lib.load_venue(&req.venue_id).map_err(err)?;
    v.framing = req.framing;
    v.cylindrical = req.cylindrical;
    if req.manual.is_some() {
        v.manual = req.manual;
    }
    if let Some(p) = req.projection.as_deref() {
        use panorama_core::frame::Projection;
        v.projection = match p {
            "flat" => Some(Projection::Flat),
            "curved" => Some(Projection::Curved),
            "panini" => Some(Projection::Panini),
            _ => None,
        };
    }
    // One setting for every mode: keep the old Curved / Flat switch in step.
    if let Some(p) = v.projection {
        v.cylindrical = p != panorama_core::frame::Projection::Flat;
    }
    if let Some(k) = req.curve {
        v.curve = k.clamp(0.0, 0.6);
    }
    if let Some(a) = req.flat_aspect {
        v.flat_aspect = (a > 0.0).then(|| a.clamp(1.0, 4.0));
    }
    if let Some(sev) = req.dismiss_alert {
        v.alert_dismissed = v.effective_projection().map(|p| (p, sev));
    }
    if let Some(d) = req.panini {
        v.panini = d.clamp(0.0, 1.5);
    }
    if req.manual_frame.is_some() {
        v.manual_frame = req.manual_frame;
    }
    if let Some(a) = req.adjust {
        v.adjust = a;
    }
    if let Some(s) = req.seam_offset {
        v.seam_offset = s.clamp(0.0, 0.45);
    }
    if let Some(b) = req.blend {
        v.blend = b.map(|x| x.clamp(0.01, 0.5));
    }
    if let Some(s) = req.fill_style {
        v.fill_style = s;
    }
    if req.fill_color.is_some() {
        v.fill_color = req.fill_color;
    }
    if req.reset {
        v.framing = view::Framing::FitPitch;
        v.projection = None;
        v.panini = 1.0;
        v.curve = 0.0;
        v.flat_aspect = None;
        v.manual_frame = None;
        v.manual = None;
        v.adjust = Default::default();
        v.seam_offset = 0.0;
        v.blend = None;
    }
    v.framing_confirmed = req.confirmed;
    v.full_pitch_views.clear();
    let mut v = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<Venue> {
        v.resolve_view(3840, 1080)?;
        Ok(v)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    v.updated = now();
    lib.save_venue(&v).map_err(err)?;
    Ok(v)
}

#[tauri::command]
fn save_venue_roi(
    state: State<AppState>,
    venue_id: String,
    field_roi: Option<FieldRoi>,
) -> CmdResult<Venue> {
    let lib = state.library().map_err(err)?;
    let mut v = lib.load_venue(&venue_id).map_err(err)?;
    v.field_roi = field_roi.clone();
    if let Some(c) = v.calibration.as_mut() {
        c.field_roi = field_roi;
    }
    // Only the framing depends on the outline: drop the cached views so they
    // are re-fitted (no re-calibration needed).
    v.full_pitch_views.clear();
    v.framing_confirmed = false;
    v.updated = now();
    lib.save_venue(&v).map_err(err)?;
    Ok(v)
}

/// Thumbnails for the trim timeline (stitched full-pitch view when available).
#[tauri::command]
async fn timeline_thumbnails(
    state: State<'_, AppState>,
    id: String,
    count: u32,
) -> CmdResult<Vec<PreviewFrame>> {
    let mut out = Vec::new();
    let m = state.library().map_err(err)?.load_match(&id).map_err(err)?;
    if m.prepared_missing() {
        return Err(WORK_GONE.into());
    }
    let (tl, _, _) = timeline_of(&m).map_err(err)?;
    let n = count.clamp(2, 60);
    let slot = tl.duration() / n as f64;
    for i in 0..n {
        let t = slot * (i as f64 + 0.5);
        // Skip a bump / re-aim if a clear moment is inside this thumbnail's slot.
        let t = match &m.suggestion {
            Some(sg) if sg.events.iter().any(|e| t >= e.0 - 1.0 && t <= e.1 + 1.0) => {
                let c = suggest::steady_point(sg, t, 0.5, slot * i as f64, slot * (i + 1) as f64);
                if (c - t).abs() < slot { c } else { t }
            }
            _ => t,
        };
        let f = stitched_frame(
            state.clone(),
            PreviewReq {
                id: id.clone(),
                t: Some(t),
                step: None,
                view: "full".into(),
                width: 320,
                venue: None,
                pose: None,
                outline: false,
                clock: None,
                aspect: None,
            },
        )
        .await?;
        out.push(f);
    }
    Ok(out)
}

#[tauri::command]
fn set_segments(
    state: State<AppState>,
    id: String,
    segments: Vec<Segment>,
    main_parts: Option<usize>,
) -> CmdResult<MatchProject> {
    let lib = state.library().map_err(err)?;
    let mut m = lib.load_match(&id).map_err(err)?;
    for s in &segments {
        if s.end <= s.start {
            return Err("Each part must end after it starts.".into());
        }
    }
    m.segments = segments;
    m.main_parts = main_parts;
    m.updated = now();
    lib.save_match(&m).map_err(err)?;
    Ok(m)
}

// ---------------------------------------------------------------- export

#[derive(Deserialize)]
struct ExportOpts {
    id: String,
    full_pitch: bool,
    broadcast: bool,
    full_size: (u32, u32),
    broadcast_size: (u32, u32),
    quality: String,
    /// Draft: only the first N seconds of each part (quick check).
    preview_secs: Option<f64>,
    /// Preview start chosen by the analyst (timeline s); default: a steady part.
    #[serde(default)]
    preview_at: Option<f64>,
    /// Broadcast camera options.
    #[serde(default)]
    broadcast_opts: panorama_core::broadcast::BroadcastOptions,
    /// "hevc" (default) | "h264" | "av1".
    #[serde(default)]
    codec: Option<String>,
    /// Advanced 0-100 quality value.
    #[serde(default)]
    quality_value: Option<u8>,
    /// Output frame rate (None = as recorded).
    #[serde(default)]
    fps_out: Option<f64>,
    /// Keep the sound.
    #[serde(default = "yes")]
    audio: bool,
    /// Several clips: one file each instead of one joined video.
    #[serde(default)]
    separate_clips: bool,
}

fn yes() -> bool {
    true
}

fn out_codec(s: Option<&str>) -> export::OutCodec {
    match s {
        Some("h264") => export::OutCodec::H264,
        Some("av1") => export::OutCodec::Av1,
        _ => export::OutCodec::Hevc,
    }
}

fn quality_of(s: &str) -> QualityPreset {
    match s {
        "draft" => QualityPreset::Draft,
        "high" => QualityPreset::High,
        "archive" => QualityPreset::Archive,
        _ => QualityPreset::Standard,
    }
}

/// Re-create the prepared working videos when they were cleaned up.
/// `force`: prepare again even though the files exist ("Re-prepare videos",
/// e.g. after wrong HDR colours). Sync, venue and trim are kept.
fn ensure_prepared(
    lib: &Library,
    mid: &str,
    encoder: Option<String>,
    force: bool,
    rep: &jobs::Reporter,
) -> anyhow::Result<()> {
    let mut m = lib.load_match(mid)?;
    if !force && !m.prepared_missing() {
        return Ok(());
    }
    log::info!(
        "{} working files for match {mid}",
        if force { "Re-preparing" } else { "Re-creating" }
    );
    rep.update(0.0, "Re-creating working files", None, None);
    let pair = prepare::prepare_pair(
        &m.left_files,
        &m.right_files,
        &prepare::PrepareOptions {
            work_dir: lib.work_dir(mid),
            encoder,
        },
        &rep.cancel,
        |p| {
            rep.update(
                0.0,
                &format!("Re-creating working files: {}", p.stage),
                None,
                None,
            )
        },
    )?;
    m.prepared = Some(pair);
    m.updated = now();
    lib.save_match(&m)?;
    Ok(())
}

static AI_DIAG: std::sync::OnceLock<panorama_core::broadcast::AiDiagnostics> =
    std::sync::OnceLock::new();

/// AI setup facts (model, execution providers). Probed once per run.
fn ai_diag(app: &AppHandle, state: &AppState) -> Option<panorama_core::broadcast::AiDiagnostics> {
    if let Some(d) = AI_DIAG.get() {
        return Some(d.clone());
    }
    let m = model_path(app, state)?;
    let d = panorama_core::broadcast::ai_diagnostics(&m);
    log::info!(
        "AI diagnostics: {}",
        serde_json::to_string(&d).unwrap_or_default()
    );
    let _ = AI_DIAG.set(d.clone());
    Some(d)
}

/// Whether the Broadcast AI can use the graphics card (for the CPU warning).
#[tauri::command]
async fn ai_status(app: AppHandle) -> CmdResult<Option<panorama_core::broadcast::AiDiagnostics>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        ai_diag(&app, &state)
    })
    .await
    .map_err(err)
}

#[tauri::command]
fn start_export(app: AppHandle, state: State<AppState>, opts: ExportOpts) -> CmdResult<Vec<u64>> {
    let lib = state.library().map_err(err)?;
    let m = lib.load_match(&opts.id).map_err(err)?;
    let (tl, l, r) = timeline_of(&m).map_err(err)?;
    let vid = m.venue_id.clone().ok_or("Set up the venue first.")?;
    let mut venue = lib.load_venue(&vid).map_err(err)?;
    let mut cal = venue
        .calibration
        .clone()
        .ok_or("The venue is not calibrated yet.")?;
    cal.sync_offset = tl.offset_frames;
    if cal.field_roi.is_none() {
        cal.field_roi = venue.field_roi.clone();
    }
    let (out_dir, encoder) = {
        let s = state.settings.lock().unwrap();
        (
            s.output_dir.clone(),
            (!s.encoder.is_empty()).then(|| s.encoder.clone()),
        )
    };
    let quality = quality_of(&opts.quality);
    let codec = out_codec(opts.codec.as_deref());
    let encoder = export::encoder_for(codec, encoder.as_deref());
    let keep_work = state.settings.lock().unwrap().keep_intermediates;
    let model = model_path(&app, &state);
    if opts.broadcast && model.is_none() {
        return Err("The AI model file is missing, so the Broadcast view is not available.".into());
    }
    let mut segments = if m.segments.is_empty() {
        vec![Segment {
            start: 0.0,
            end: tl.duration(),
        }]
    } else {
        m.segments.clone()
    };
    if let Some(p) = opts.preview_secs {
        // Start on a steady part, clear of bumps / re-aims (or where the analyst put it).
        for (i, s) in segments.iter_mut().enumerate() {
            let at = match (i, opts.preview_at, &m.suggestion) {
                (0, Some(t), _) => t.clamp(s.start, s.end),
                (_, _, Some(sug)) => suggest::steady_point(sug, s.start, p, s.start, s.end),
                _ => s.start,
            };
            s.start = at;
            s.end = s.end.min(at + p);
        }
    }
    let base = sanitize_filename(&format!(
        "{} {}",
        m.date,
        if m.home.is_empty() {
            m.name.clone()
        } else {
            format!("{} vs {}", m.home, m.away)
        }
    ));
    let mut ids = Vec::new();
    let mut modes = Vec::new();
    if opts.full_pitch {
        modes.push(ViewMode::FullPitch);
    }
    if opts.broadcast {
        modes.push(ViewMode::Broadcast);
    }
    if modes.is_empty() {
        return Err("Choose at least one view to export.".into());
    }
    let groups: Vec<(String, Vec<Segment>)> = if opts.separate_clips && segments.len() > 1 {
        segments
            .iter()
            .enumerate()
            .map(|(i, s)| (format!(" - clip {}", i + 1), vec![*s]))
            .collect()
    } else {
        vec![(String::new(), segments.clone())]
    };
    let jobs_list: Vec<(ViewMode, String, Vec<Segment>)> = modes
        .iter()
        .flat_map(|m| {
            groups
                .iter()
                .map(move |(sfx, segs)| (*m, sfx.clone(), segs.clone()))
        })
        .collect();
    for (mode, clip_sfx, segments) in jobs_list {
        let (w, h) = if mode == ViewMode::FullPitch {
            opts.full_size
        } else {
            opts.broadcast_size
        };
        let label = if mode == ViewMode::FullPitch {
            "Full pitch"
        } else {
            "Broadcast"
        };
        let suffix = if opts.preview_secs.is_some() {
            " (preview)"
        } else {
            ""
        };
        let output = unique_path(&out_dir.join(format!("{base} - {label}{clip_sfx}{suffix}.mp4")));
        // Letterbox 16:9: render the 32:9 view and pad. Flat (cropped) with its
        // own picture shape renders at that shape.
        let (rw, rh, pad) = if mode == ViewMode::FullPitch {
            full_render_size(&venue, w, h)
        } else {
            (w, h, None)
        };
        let full_pitch = if mode == ViewMode::FullPitch {
            let v = venue.resolve_view(rw, rh).map_err(err)?;
            let _ = lib.save_venue(&venue);
            Some(v)
        } else {
            None
        };
        let req = ExportRequest {
            left: l.clone(),
            right: r.clone(),
            calibration: cal.clone(),
            sync_offset: Some(tl.offset_frames),
            mode,
            width: rw,
            height: rh,
            quality,
            encoder: encoder.clone(),
            segments: segments.clone(),
            output: output.clone(),
            full_pitch,
            model: model.clone(),
            max_frames: None,
            pad_to: pad,
            match_colors: true,
            broadcast: opts.broadcast_opts,
            events: None,
            codec,
            quality_value: opts.quality_value,
            fps_out: opts.fps_out,
            audio: opts.audio,
            clock: m
                .clock
                .as_ref()
                .filter(|c| c.enabled)
                .map(|c| m.clock_with_offset(c)),
            adjust: venue.adjust,
            seam_offset: venue.seam_offset,
            blend: venue.blend,
        };
        let prep_encoder = state.settings.lock().unwrap().encoder.clone();
        let prep_encoder = (!prep_encoder.is_empty()).then_some(prep_encoder);
        let lib2 = Library::open(lib.root.clone()).map_err(err)?;
        let mid = m.id.clone();
        let title = format!("{label}{clip_sfx} - {}", m.name);
        let mode_s = if mode == ViewMode::FullPitch {
            "full_pitch"
        } else {
            "broadcast"
        }
        .to_string();
        ids.push(state.queue.push(
            &app,
            &m.id,
            "export",
            &title,
            Box::new(move |rep| {
                std::fs::create_dir_all(req.output.parent().unwrap_or(Path::new(".")))?;
                if let Some(free) = media::free_space_bytes(&req.output)
                    && free < 2_000_000_000
                {
                    anyhow::bail!("No space left on the output drive (less than 2 GB free).");
                }
                ensure_prepared(&lib2, &mid, prep_encoder.clone(), false, &rep)?;
                let rep2 = rep.clone();
                let res = export::run_export(&req, rep.cancel.clone(), move |p| {
                    let frac = if p.frames_total > 0 {
                        p.frames_done as f64 / p.frames_total as f64
                    } else {
                        0.0
                    };
                    rep2.update(
                        frac.min(0.995),
                        &p.stage,
                        Some(p.fps).filter(|f| *f > 0.0),
                        Some(p.eta_secs).filter(|e| *e > 0.0),
                    );
                })?;
                rep.add_output(&res.output.display().to_string());
                let mut m = lib2.load_match(&mid)?;
                m.exports.push(ExportRecord {
                    path: res.output.clone(),
                    mode: mode_s.clone(),
                    width: w,
                    height: h,
                    finished: now(),
                    elapsed_secs: res.elapsed_secs,
                    size_bytes: res.size_bytes,
                });
                m.updated = now();
                lib2.save_match(&m)?;
                // Free the working videos once the last export of this match is done.
                if !keep_work && !rep.others_pending(&mid, "export") {
                    // The preview may hold the working videos open (Windows locks them).
                    rep.app().state::<AppState>().preview.close();
                    let mut result = lib2.clean_work(&mid);
                    for _ in 0..10 {
                        if result.is_ok() {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        result = lib2.clean_work(&mid);
                    }
                    match result {
                        Ok(n) => {
                            log::info!("removed working files of {mid}: {:.1} GB", n as f64 / 1e9)
                        }
                        Err(e) => log::warn!("could not remove working files of {mid}: {e}"),
                    }
                }
                log::info!(
                    "export done: {} ({} frames, {:.1} fps, {})",
                    res.output.display(),
                    res.frames,
                    res.fps,
                    res.encoder
                );
                Ok(())
            }),
        ));
    }
    Ok(ids)
}

fn sanitize_filename(s: &str) -> String {
    s.chars()
        .map(|c| {
            if "<>:\"/\\|?*".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn unique_path(p: &Path) -> PathBuf {
    if !p.exists() {
        return p.to_path_buf();
    }
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    for i in 2.. {
        let c = p.with_file_name(format!("{stem} ({i}).{ext}"));
        if !c.exists() {
            return c;
        }
    }
    unreachable!()
}

#[tauri::command]
fn list_jobs(state: State<AppState>) -> Vec<jobs::JobInfo> {
    state.queue.list()
}

#[tauri::command]
fn cancel_job(app: AppHandle, state: State<AppState>, id: u64) {
    state.queue.cancel(&app, id);
}

#[tauri::command]
fn clear_finished_jobs(state: State<AppState>) {
    state.queue.clear_finished();
}

#[tauri::command]
fn jobs_busy(state: State<AppState>) -> bool {
    state.queue.busy()
}

#[derive(Serialize)]
struct ExportEstimate {
    /// Predicted size of each output file (bytes), in the order of the jobs.
    bytes: u64,
    /// Predicted processing time (s) for all outputs.
    secs: f64,
    /// Space needed on the output drive (bytes), incl. temporary files.
    disk_needed: u64,
    /// Free space on the output drive.
    free: u64,
    /// Working files that must be re-created first (bytes, 0 when present).
    reprepare_bytes: u64,
    /// True when measured with a 10-second test encode.
    measured: bool,
}

/// Predict output size and time with a 10-second test encode of the
/// chosen settings (falls back to a table when the working files are gone).
#[tauri::command]
async fn estimate_export(app: AppHandle, opts: ExportOpts) -> CmdResult<ExportEstimate> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let lib = state.library().map_err(err)?;
        let m = lib.load_match(&opts.id).map_err(err)?;
        let (tl, l, r) = timeline_of(&m).map_err(err)?;
        let out_dir = state.settings.lock().unwrap().output_dir.clone();
        let codec = out_codec(opts.codec.as_deref());
        let quality = quality_of(&opts.quality);
        let mut total: f64 = if m.segments.is_empty() {
            tl.duration()
        } else {
            m.segments.iter().map(|s| s.end - s.start).sum()
        };
        if let Some(p) = opts.preview_secs {
            total = total.min(p * m.segments.len().max(1) as f64);
        }
        let mut views = Vec::new();
        if opts.full_pitch {
            views.push((ViewMode::FullPitch, opts.full_size));
        }
        if opts.broadcast {
            views.push((ViewMode::Broadcast, opts.broadcast_size));
        }
        let missing = m.prepared_missing();
        let reprepare_bytes = if missing {
            // Re-encoded intermediates run at ~20-30 Mbit/s per side.
            (tl.duration() * 2.0 * 25e6 / 8.0) as u64
        } else {
            0
        };
        let mut bytes = 0u64;
        let mut secs = 0.0;
        let mut measured = !missing;
        let qv = opts.quality_value.unwrap_or(quality.reco().1);
        for (mode, (w, h)) in views {
            let px = w as f64 * h as f64;
            let fallback = || {
                // Measured HEVC Mbit/s at 3840x1080 (4.15 MP) by quality value (Part 4).
                const TABLE: [(f64, f64); 8] = [
                    (20.0, 2.6),
                    (36.0, 5.1),
                    (44.0, 8.2),
                    (50.0, 10.1),
                    (56.0, 13.2),
                    (62.0, 17.2),
                    (75.0, 26.3),
                    (92.0, 42.2),
                ];
                let q = (qv as f64).clamp(20.0, 92.0);
                let i = TABLE.iter().position(|(x, _)| *x >= q).unwrap_or(7).max(1);
                let ((x0, y0), (x1, y1)) = (TABLE[i - 1], TABLE[i]);
                let per_mp = (y0 + (y1 - y0) * (q - x0) / (x1 - x0)) / 4.147;
                let codec_f = match codec {
                    export::OutCodec::H264 => 1.0,
                    export::OutCodec::Hevc => 1.0,
                    export::OutCodec::Av1 => 0.8,
                };
                let mbps = per_mp * px / 1e6 * codec_f;
                let fps = if mode == ViewMode::Broadcast {
                    28.0
                } else {
                    60.0
                };
                ((mbps * 1e6 / 8.0 * total) as u64, total * tl.fps / fps)
            };
            let (b, s) = if missing {
                fallback()
            } else {
                let seg0 = m.segments.first().copied().unwrap_or(Segment {
                    start: 0.0,
                    end: tl.duration(),
                });
                let start = seg0.start + ((seg0.end - seg0.start) / 2.0 - 5.0).max(0.0);
                let test = std::env::temp_dir()
                    .join(format!("panorama-estimate-{}.mp4", std::process::id()));
                let venue = m.venue_id.as_ref().and_then(|v| lib.load_venue(v).ok());
                let (rw, rh) = match (&venue, mode) {
                    (Some(v), ViewMode::FullPitch) => {
                        let (a, b, _) = full_render_size(v, w, h);
                        (a, b)
                    }
                    _ => (w, h),
                };
                let mut cal = venue
                    .as_ref()
                    .and_then(|v| v.calibration.clone())
                    .ok_or("The venue is not calibrated yet.")?;
                if cal.field_roi.is_none() {
                    cal.field_roi = venue.as_ref().and_then(|v| v.field_roi.clone());
                }
                let full_pitch = if mode == ViewMode::FullPitch {
                    venue
                        .as_ref()
                        .and_then(|v| v.clone().resolve_view(rw, rh).ok())
                } else {
                    None
                };
                let req = ExportRequest {
                    left: l.clone(),
                    right: r.clone(),
                    calibration: cal,
                    sync_offset: Some(tl.offset_frames),
                    mode,
                    width: rw,
                    height: rh,
                    quality,
                    encoder: None,
                    segments: vec![Segment {
                        start,
                        end: start + 10.0,
                    }],
                    output: test.clone(),
                    full_pitch,
                    model: model_path(&app, &state),
                    max_frames: None,
                    pad_to: None,
                    match_colors: true,
                    broadcast: opts.broadcast_opts,
                    events: None,
                    codec,
                    quality_value: opts.quality_value,
                    fps_out: None,
                    audio: opts.audio,
                    clock: m
                        .clock
                        .as_ref()
                        .filter(|c| c.enabled)
                        .map(|c| m.clock_with_offset(c)),
                    adjust: venue.as_ref().map(|v| v.adjust).unwrap_or_default(),
                    seam_offset: venue.as_ref().map(|v| v.seam_offset).unwrap_or(0.0),
                    blend: venue.as_ref().and_then(|v| v.blend),
                };
                let seen = Arc::new(std::sync::atomic::AtomicU64::new(0));
                let seen2 = seen.clone();
                let run = export::run_export(
                    &req,
                    Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    move |p| {
                        if p.fps > 0.0 {
                            seen2.store(p.fps.to_bits(), std::sync::atomic::Ordering::Relaxed);
                        }
                    },
                );
                let fps_seen = f64::from_bits(seen.load(std::sync::atomic::Ordering::Relaxed));
                match run {
                    Ok(res) => {
                        let _ = std::fs::remove_file(&test);
                        let per_sec = res.size_bytes as f64 / 10.0;
                        let fps = if fps_seen > 0.0 { fps_seen } else { res.fps };
                        let scale = (w as f64 * h as f64) / (rw as f64 * rh as f64);
                        (
                            (per_sec * total * scale.sqrt()) as u64,
                            total * tl.fps / fps.max(1.0) + 10.0,
                        )
                    }
                    Err(e) => {
                        log::warn!("test encode failed, using the table: {e}");
                        let _ = std::fs::remove_file(&test);
                        measured = false;
                        fallback()
                    }
                }
            };
            bytes += b;
            secs += s;
        }
        if missing {
            secs += tl.duration() / 3.0;
        }
        // Letterbox / frame-rate passes need a second copy for a moment.
        let temp_copy = opts.full_pitch
            && (opts.full_size.0 as f32 / opts.full_size.1 as f32) < 2.5
            || opts.fps_out.is_some();
        let disk_needed = bytes + if temp_copy { bytes } else { 0 };
        let free = media::free_space_bytes(&out_dir).unwrap_or(0);
        Ok(ExportEstimate {
            bytes,
            secs,
            disk_needed,
            free,
            reprepare_bytes,
            measured,
        })
    })
    .await
    .map_err(err)?
}

#[derive(Serialize)]
struct MatchSpace {
    /// Working files (prepared videos).
    work_bytes: u64,
    /// Exported videos that still exist.
    export_bytes: u64,
}

/// Disk space used by a match.
#[tauri::command]
fn match_space(state: State<AppState>, id: String) -> CmdResult<MatchSpace> {
    let lib = state.library().map_err(err)?;
    let m = lib.load_match(&id).map_err(err)?;
    Ok(MatchSpace {
        work_bytes: lib.work_bytes(&id),
        export_bytes: m
            .exports
            .iter()
            .filter_map(|e| std::fs::metadata(&e.path).ok())
            .map(|md| md.len())
            .sum(),
    })
}

/// Delete a match's working files (re-created automatically when needed).
#[tauri::command]
fn clean_match(state: State<AppState>, id: String) -> CmdResult<u64> {
    if state.queue.list().iter().any(|j| {
        j.match_id == id && matches!(j.status, jobs::Status::Queued | jobs::Status::Running)
    }) {
        return Err("This match has jobs running. Wait for them to finish first.".into());
    }
    state.preview.close();
    state.library().map_err(err)?.clean_work(&id).map_err(err)
}

/// Re-create cleaned-up working files (for previews / trimming).
#[tauri::command]
fn start_reprepare(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    force: Option<bool>,
) -> CmdResult<u64> {
    let force = force.unwrap_or(false);
    if force {
        state.preview.close();
    }
    let lib = state.library().map_err(err)?;
    let m = lib.load_match(&id).map_err(err)?;
    let encoder = state.settings.lock().unwrap().encoder.clone();
    let encoder = (!encoder.is_empty()).then_some(encoder);
    Ok(state.queue.push(
        &app,
        &id,
        "prepare",
        &format!(
            "{} - {}",
            if force {
                "Re-preparing videos"
            } else {
                "Re-creating working files"
            },
            m.name
        ),
        Box::new(move |rep| ensure_prepared(&lib, &m.id, encoder, force, &rep)),
    ))
}

/// Friendly warnings about the recordings (never blocking).
#[tauri::command]
async fn footage_warnings(
    state: State<'_, AppState>,
    left: Vec<media::VideoInfo>,
    right: Vec<media::VideoInfo>,
    id: Option<String>,
) -> CmdResult<Vec<panorama_core::checks::FootageWarning>> {
    let lib = state.library().map_err(err)?;
    let m = id.as_ref().and_then(|i| lib.load_match(i).ok());
    let (left, right) = match &m {
        Some(m) if left.is_empty() => {
            let probe = |files: &Vec<PathBuf>| {
                files
                    .iter()
                    .filter_map(|p| media::probe(p).ok())
                    .collect::<Vec<_>>()
            };
            let (lf, rf) = (m.left_files.clone(), m.right_files.clone());
            tauri::async_runtime::spawn_blocking(move || (probe(&lf), probe(&rf)))
                .await
                .map_err(err)?
        }
        _ => (left, right),
    };
    let sync = m.as_ref().and_then(|m| m.sync.clone());
    let free = media::free_space_bytes(&lib.root);
    Ok(panorama_core::checks::check(
        &left,
        &right,
        sync.as_ref(),
        free,
    ))
}

#[derive(Serialize)]
struct DiskStatus {
    library_dir: PathBuf,
    library_free: Option<u64>,
    output_dir: PathBuf,
    output_free: Option<u64>,
    /// Working files of all matches.
    work_bytes: u64,
}

/// Free space for the Home screen.
#[tauri::command]
fn disk_status(state: State<AppState>) -> CmdResult<DiskStatus> {
    let lib = state.library().map_err(err)?;
    let out = state.settings.lock().unwrap().output_dir.clone();
    Ok(DiskStatus {
        library_free: media::free_space_bytes(&lib.root),
        output_free: media::free_space_bytes(&out),
        work_bytes: lib
            .list_matches()
            .iter()
            .map(|m| lib.work_bytes(&m.id))
            .sum(),
        library_dir: lib.root.clone(),
        output_dir: out,
    })
}

/// Output codecs this computer can encode.
#[tauri::command]
async fn output_codecs() -> CmdResult<Vec<(String, String, bool)>> {
    tauri::async_runtime::spawn_blocking(media::available_output_codecs)
        .await
        .map_err(err)
}

// ---------------------------------------------------------------- diagnostics

/// Zip logs, settings and match files (no videos) for support.
#[tauri::command]
fn export_diagnostics(state: State<AppState>, dest: PathBuf) -> CmdResult<String> {
    use std::io::Write;
    let f = std::fs::File::create(&dest).map_err(err)?;
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut add = |name: &str, bytes: &[u8]| -> anyhow::Result<()> {
        z.start_file(name, opt)?;
        z.write_all(bytes)?;
        Ok(())
    };
    let info = format!(
        "Panorama Studio {}\nOS: {} {}\nTime: {}\n",
        APP_VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        now()
    );
    add("info.txt", info.as_bytes()).map_err(err)?;
    if let Ok(s) = std::fs::read(&state.settings_path) {
        add("settings.json", &s).map_err(err)?;
    }
    if let Ok(rd) = std::fs::read_dir(&state.log_dir) {
        for e in rd.flatten() {
            if let Ok(b) = std::fs::read(e.path()) {
                add(&format!("logs/{}", e.file_name().to_string_lossy()), &b).map_err(err)?;
            }
        }
    }
    if let Ok(lib) = state.library() {
        for m in lib.list_matches() {
            if let Ok(b) = serde_json::to_vec_pretty(&m) {
                add(&format!("matches/{}.json", m.id), &b).map_err(err)?;
            }
        }
        for v in lib.list_venues() {
            if let Ok(b) = serde_json::to_vec_pretty(&v) {
                add(&format!("venues/{}.json", v.id), &b).map_err(err)?;
            }
        }
    }
    if let Some(d) = AI_DIAG.get() {
        add("ai.json", &serde_json::to_vec_pretty(d).unwrap_or_default()).map_err(err)?;
    }
    let jobs = serde_json::to_vec_pretty(&state.queue.list()).unwrap_or_default();
    add("jobs.json", &jobs).map_err(err)?;
    z.finish().map_err(err)?;
    Ok(dest.display().to_string())
}

#[derive(Serialize)]
struct UpdateEndpoint {
    url: String,
}

/// Updater endpoint for the chosen channel.
#[tauri::command]
fn update_endpoint(state: State<AppState>) -> UpdateEndpoint {
    let ch = state.settings.lock().unwrap().update_channel.clone();
    UpdateEndpoint {
        url: updater_url(&ch),
    }
}

fn updater_url(channel: &str) -> String {
    // Testing hook (local update demo). Plain http only works in builds made
    // with plugins.updater.dangerousInsecureTransportProtocol, never in releases.
    if let Ok(u) = std::env::var("PANO_UPDATE_URL") {
        return u;
    }
    let repo =
        "https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/download/updater";
    if channel == "beta" {
        format!("{repo}/latest-beta.json")
    } else {
        format!("{repo}/latest.json")
    }
}

#[derive(Serialize, Clone)]
struct UpdateInfo {
    available: bool,
    version: Option<String>,
    notes: Option<String>,
    date: Option<String>,
}

/// Shown when the update server can't be reached (the raw error goes to the log).
const UPDATE_OFFLINE_MSG: &str = "Couldn't check for updates (no internet?)";

/// Result of this launch's update check per channel: checked once per launch
/// (Home, the app shell and Settings all ask); `force` = the "Check now" button.
static UPDATE_CHECK: tauri::async_runtime::Mutex<Option<(String, Result<UpdateInfo, String>)>> =
    tauri::async_runtime::Mutex::const_new(None);

#[tauri::command]
async fn check_update(
    app: AppHandle,
    state: State<'_, AppState>,
    force: Option<bool>,
) -> CmdResult<UpdateInfo> {
    let ch = state.settings.lock().unwrap().update_channel.clone();
    let mut cache = UPDATE_CHECK.lock().await;
    if !force.unwrap_or(false)
        && let Some((c, r)) = cache.as_ref()
        && *c == ch
    {
        return r.clone();
    }
    let mut r = check_update_once(&app, &ch).await;
    if let Err(e) = &r {
        // One retry with a short back-off (flaky Wi-Fi, DNS just waking up).
        log::warn!("update check failed ({e}); retrying in 3 s");
        let _ = tauri::async_runtime::spawn_blocking(|| {
            std::thread::sleep(std::time::Duration::from_secs(3))
        })
        .await;
        r = check_update_once(&app, &ch).await;
    }
    let r = r.map_err(|e| {
        log::warn!("update check failed: {e}");
        UPDATE_OFFLINE_MSG.to_string()
    });
    *cache = Some((ch, r.clone()));
    r
}

async fn check_update_once(app: &AppHandle, ch: &str) -> Result<UpdateInfo, String> {
    use tauri_plugin_updater::UpdaterExt;
    let url = updater_url(ch).parse().map_err(err)?;
    let up = app
        .updater_builder()
        .endpoints(vec![url])
        .map_err(err)?
        .build()
        .map_err(err)?;
    match up.check().await.map_err(err)? {
        Some(u) => Ok(UpdateInfo {
            available: true,
            version: Some(u.version.clone()),
            notes: u.body.clone(),
            date: u.date.map(|d| d.to_string()),
        }),
        None => Ok(UpdateInfo {
            available: false,
            version: None,
            notes: None,
            date: None,
        }),
    }
}

#[tauri::command]
async fn install_update(app: AppHandle, state: State<'_, AppState>) -> CmdResult<()> {
    use tauri_plugin_updater::UpdaterExt;
    if state.queue.busy() {
        return Err("Wait for running jobs to finish before updating.".into());
    }
    let ch = state.settings.lock().unwrap().update_channel.clone();
    let url = updater_url(&ch).parse().map_err(err)?;
    let up = app
        .updater_builder()
        .endpoints(vec![url])
        .map_err(err)?
        .build()
        .map_err(err)?;
    let Some(u) = up.check().await.map_err(err)? else {
        return Ok(());
    };
    if let Err(e) = u.download_and_install(|_, _| {}, || {}).await {
        let e = e.to_string();
        log::warn!("update install failed: {e}");
        #[cfg(target_os = "macos")]
        if e.contains("os error 30")
            || e.contains("Read-only file system")
            || e.contains("AppTranslocation")
        {
            return Err(mac::MOVE_MSG.into());
        }
        return Err(e);
    }
    app.restart();
}

// ---------------------------------------------------------------- macOS install location

/// macOS: an app run from Downloads / the DMG (or still quarantined) runs from a
/// read-only "App Translocation" copy, so updates can't replace it.
#[derive(Serialize)]
struct InstallLocation {
    /// The app should be moved to /Applications.
    needs_move: bool,
    /// Why ("translocated" | "outside-applications").
    reason: Option<String>,
    app_path: Option<String>,
}

#[tauri::command]
fn install_location() -> InstallLocation {
    #[cfg(target_os = "macos")]
    {
        if let Some(app) = mac::bundle_path() {
            let p = app.display().to_string();
            let reason = if p.contains("/AppTranslocation/") {
                Some("translocated")
            } else if !p.starts_with("/Applications/")
                && std::env::var_os("PANO_ALLOW_ANY_LOCATION").is_none()
            {
                Some("outside-applications")
            } else {
                None
            };
            if let Some(r) = reason {
                log::warn!("app runs from {p} ({r}); updates need it in /Applications");
            }
            return InstallLocation {
                needs_move: reason.is_some(),
                reason: reason.map(str::to_owned),
                app_path: Some(p),
            };
        }
    }
    InstallLocation {
        needs_move: false,
        reason: None,
        app_path: None,
    }
}

/// Copy the app to /Applications, clear the quarantine flag on the copy, start it and quit.
#[tauri::command]
fn move_to_applications(app: AppHandle) -> CmdResult<()> {
    #[cfg(target_os = "macos")]
    {
        let dest = mac::move_to_applications().map_err(err)?;
        log::info!("moved the app to {}; relaunching", dest.display());
        std::process::Command::new("/usr/bin/open")
            .arg("-n")
            .arg(&dest)
            .spawn()
            .map_err(err)?;
        app.exit(0);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Err("only needed on macOS".into())
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::PathBuf;
    use std::process::Command;

    pub const MOVE_MSG: &str = "The update couldn't be installed because macOS runs Panorama Studio from a temporary, read-only copy (it was opened from Downloads or the disk image). Move Panorama Studio to your Applications folder so updates can install: use the \"Move and restart\" button, or see the steps in the install guide.";

    /// `/…/Panorama Studio.app` of the running executable.
    pub fn bundle_path() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        exe.ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .map(|p| p.to_path_buf())
    }

    pub fn move_to_applications() -> anyhow::Result<PathBuf> {
        let src = bundle_path().ok_or_else(|| anyhow::anyhow!("can't find the app bundle"))?;
        let name = src
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("bad bundle path"))?;
        let dest = PathBuf::from("/Applications").join(name);
        let tmp =
            PathBuf::from("/Applications").join(format!(".{}.moving", name.to_string_lossy()));
        let _ = std::fs::remove_dir_all(&tmp);
        // ditto keeps symlinks, permissions and the code signature intact.
        let ok = Command::new("/usr/bin/ditto")
            .arg(&src)
            .arg(&tmp)
            .status()?
            .success();
        if !ok {
            let _ = std::fs::remove_dir_all(&tmp);
            anyhow::bail!("copying to /Applications failed (no permission?)");
        }
        let _ = Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(&tmp)
            .status();
        if dest.exists() {
            std::fs::remove_dir_all(&dest)?;
        }
        std::fs::rename(&tmp, &dest)?;
        Ok(dest)
    }
}

// ---------------------------------------------------------------- setup

fn init_logging(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    let file = tracing_appender::rolling::daily(dir, "panorama-studio.log");
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new("info,wgpu=warn,naga=warn,ort=warn")
            }),
        )
        .with_ansi(false)
        .with_writer(file)
        .try_init();
}

/// `--self-check`: load FFmpeg, ONNX Runtime and the GPU, print a report (and
/// write it to `out` - a GUI exe has no console on Windows), exit 0 / 1.
/// The app version as built (tauri.conf.json; CI sets it from the tag).
fn app_version() -> String {
    APP_VERSION.to_owned()
}

/// The real build version (build.rs): tag builds "0.3.8-beta.1", dev/local "0.3.8-dev+<sha>".
pub const APP_VERSION: &str = env!("PANO_APP_VERSION");

pub fn self_check_cli(out: Option<PathBuf>) -> i32 {
    let exe = std::env::current_exe().unwrap_or_default();
    let require_gpu = std::env::var_os("PANO_SELFCHECK_REQUIRE_GPU").is_some();
    let (ok, report) = panorama_core::selfcheck::run(&exe, &app_version(), require_gpu);
    println!("{report}");
    if let Some(p) = out {
        let _ = std::fs::write(p, &report);
    }
    if ok { 0 } else { 1 }
}

/// Entry point.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Testing aid: PANO_TEST_PROFILE=<folder> runs a separate copy (own settings,
    // logs and library under that folder, no single-instance lock) next to a
    // normal one. Set WEBVIEW2_USER_DATA_FOLDER too on Windows.
    let test_profile = std::env::var_os("PANO_TEST_PROFILE").map(PathBuf::from);
    let mut builder = tauri::Builder::default();
    if test_profile.is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // Second launch, a clicked notification (Windows) or the login item: show the window.
            notify::show_main(app);
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::Focused(true) = e {
                notify::brought_forward(w.app_handle());
            }
        })
        .setup(move |app| {
            let (cfg, logs) = match &test_profile {
                Some(p) => (p.join("config"), p.join("logs")),
                None => (app.path().app_config_dir()?, app.path().app_log_dir()?),
            };
            init_logging(&logs);
            // Bundled ffmpeg/ffprobe live next to the exe or in resources/.
            if std::env::var_os("PANO_FFMPEG_DIR").is_none()
                && let Ok(res) = app.path().resource_dir()
            {
                for d in [res.join("resources"), res.clone()] {
                    let exe = if cfg!(windows) {
                        "ffmpeg.exe"
                    } else {
                        "ffmpeg"
                    };
                    if d.join(exe).is_file() {
                        // SAFETY: single-threaded setup.
                        unsafe { std::env::set_var("PANO_FFMPEG_DIR", &d) };
                        break;
                    }
                }
            }
            media::export_tool_dir_to_path();
            // Release builds load ONNX Runtime dynamically; point it at the
            // copy shipped with the app (as reco's release packages do).
            if std::env::var_os("ORT_DYLIB_PATH").is_none()
                && let Ok(res) = app.path().resource_dir()
            {
                let name = if cfg!(windows) {
                    "onnxruntime.dll"
                } else if cfg!(target_os = "macos") {
                    "libonnxruntime.dylib"
                } else {
                    "libonnxruntime.so"
                };
                for d in [res.clone(), res.join("resources")] {
                    if d.join(name).is_file() {
                        // SAFETY: single-threaded setup.
                        unsafe { std::env::set_var("ORT_DYLIB_PATH", d.join(name)) };
                        break;
                    }
                }
            }
            let settings_path = cfg.join("settings.json");
            let mut settings = Settings::load(&settings_path);
            if let Some(p) = &test_profile
                && !settings_path.is_file()
            {
                settings.library_dir = p.join("library");
                settings.output_dir = p.join("videos");
            }
            let _ = std::fs::create_dir_all(&settings.library_dir);
            log::info!(
                "Panorama Studio {} starting; library {}",
                APP_VERSION,
                settings.library_dir.display()
            );
            // Validate the HDR tone-map routes by their output in the background
            // (cached per GPU/driver/FFmpeg); logs GPU, routes and scores.
            std::thread::spawn(|| {
                let v = panorama_core::tonemap_check::validated();
                log::info!(
                    "HDR tone-map route: {}",
                    panorama_core::media::tonemap_route()
                        .map(|r| r.name())
                        .unwrap_or("none works")
                );
                let _ = v;
            });
            let queue = Queue::start(app.handle().clone());
            app.manage(AppState {
                settings: Mutex::new(settings),
                settings_path,
                log_dir: logs,
                queue,
                preview: PreviewWorker::start(),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            remember_dir,
            app_info,
            self_check,
            list_matches,
            get_match,
            save_match,
            create_match,
            delete_match,
            probe_files,
            start_analysis,
            set_sync_override,
            camera_frames,
            stitched_frame,
            lens_search,
            lens_default,
            lens_choose,
            lens_catalog,
            list_venues,
            get_venue,
            use_venue,
            start_calibration,
            save_venue_roi,
            detect_pitch,
            set_venue_framing,
            timeline_thumbnails,
            set_segments,
            start_export,
            ai_status,
            camera_ids,
            framing_geometry,
            projection_options,
            pitch_edges,
            save_clock,
            estimate_export,
            match_space,
            clean_match,
            start_reprepare,
            output_codecs,
            footage_warnings,
            disk_status,
            list_jobs,
            cancel_job,
            clear_finished_jobs,
            jobs_busy,
            export_diagnostics,
            update_endpoint,
            check_update,
            install_update,
            install_location,
            move_to_applications,
            notify::take_pending_open,
            side_frame,
            audio_peaks,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Panorama Studio");
}

#[cfg(test)]
mod eta_tests {
    use super::smooth_eta;
    use std::time::Instant;

    #[test]
    fn time_left_is_steady() {
        let now = Instant::now();
        // Rises at most ~10 % at once.
        let (v, n) = smooth_eta(Some((100.0, now)), None, 200.0, false);
        assert!(v <= 110.0 + 1e-6 && n.is_none(), "{v}");
        // ...and not again within 10 s.
        let (v, _) = smooth_eta(Some((100.0, now)), Some(now), 200.0, false);
        assert!(v <= 100.0 + 1e-6, "{v}");
        // Drops smoothly (20 % of the way), not in one jump.
        let (v, _) = smooth_eta(Some((100.0, now)), None, 50.0, false);
        assert!((v - 90.0).abs() < 0.5, "{v}");
        // A new, slower step may raise it, with a note.
        let (v, n) = smooth_eta(Some((100.0, now)), None, 200.0, true);
        assert!((v - 200.0).abs() < 1e-6 && n == Some(true), "{v}");
    }
}
