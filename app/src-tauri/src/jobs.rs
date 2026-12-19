//! Background job queue: one job runs at a time on its own thread; progress
//! is pushed to the UI as `job-update` events. Jobs keep running while the
//! window is minimised or closed to the tray.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

/// Status of a job.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Waiting in the queue.
    Queued,
    /// Running now.
    Running,
    /// Finished OK.
    Done,
    /// Failed (see `error`).
    Failed,
    /// Cancelled by the user.
    Cancelled,
}

/// Job as shown in the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobInfo {
    /// Id.
    pub id: u64,
    /// Match it belongs to.
    pub match_id: String,
    /// "prepare" | "calibrate" | "export".
    pub kind: String,
    /// Title for the queue list.
    pub title: String,
    /// Status.
    pub status: Status,
    /// 0..1.
    pub progress: f64,
    /// Current step text.
    pub stage: String,
    /// Processing speed (frames/s), when known.
    pub fps: Option<f64>,
    /// Seconds remaining, when known.
    pub eta_secs: Option<f64>,
    /// Plain-language error.
    pub error: Option<String>,
    /// Technical details for "Copy details".
    pub details: Option<String>,
    /// Output files (exports).
    pub outputs: Vec<String>,
    /// Plain-language steps (prepare): label, state, seconds left.
    pub steps: Vec<JobStep>,
    /// One plain line on why a slow step runs.
    pub why: Option<String>,
    /// Seconds since the job started running (set when it ends).
    pub elapsed_secs: Option<f64>,
}

/// One step of a multi-step job.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobStep {
    /// "Reading the videos", ...
    pub label: String,
    /// "todo" | "now" | "done" | "skipped".
    pub state: String,
    /// 0..1 within the step.
    pub progress: f64,
    /// Seconds left in this step (estimate).
    pub eta_secs: Option<f64>,
}

/// Progress reporter handed to a running job.
#[derive(Clone)]
pub struct Reporter {
    app: AppHandle,
    queue: Arc<Queue>,
    id: u64,
    /// Set when the user cancels.
    pub cancel: Arc<AtomicBool>,
}

impl Reporter {
    /// Update progress fields and notify the UI.
    pub fn update(&self, progress: f64, stage: &str, fps: Option<f64>, eta: Option<f64>) {
        let info = {
            let mut jobs = self.queue.jobs.lock().unwrap();
            let Some(j) = jobs.iter_mut().find(|j| j.id == self.id) else {
                return;
            };
            j.progress = progress.clamp(0.0, 1.0);
            j.stage = stage.to_string();
            j.fps = fps;
            j.eta_secs = eta;
            j.clone()
        };
        let _ = self.app.emit("job-update", &info);
    }

    /// Set the step list and the "why" line.
    pub fn set_steps(&self, steps: Vec<JobStep>, why: Option<String>) {
        let info = {
            let mut jobs = self.queue.jobs.lock().unwrap();
            let Some(j) = jobs.iter_mut().find(|j| j.id == self.id) else {
                return;
            };
            j.steps = steps;
            j.why = why;
            j.clone()
        };
        let _ = self.app.emit("job-update", &info);
    }

    /// Add an output file.
    pub fn add_output(&self, path: &str) {
        let mut jobs = self.queue.jobs.lock().unwrap();
        if let Some(j) = jobs.iter_mut().find(|j| j.id == self.id) {
            j.outputs.push(path.to_string());
        }
    }

    /// The app handle.
    /// Are other jobs of this kind queued or running for the match?
    pub fn others_pending(&self, match_id: &str, kind: &str) -> bool {
        self.queue
            .list()
            .iter()
            .any(|j| j.id != self.id && j.match_id == match_id && j.kind == kind && matches!(j.status, Status::Queued | Status::Running))
    }

    /// The app handle.
    pub fn app(&self) -> &AppHandle {
        &self.app
    }
}

type Work = Box<dyn FnOnce(Reporter) -> anyhow::Result<()> + Send>;

/// The queue.
pub struct Queue {
    jobs: Mutex<Vec<JobInfo>>,
    pending: Mutex<VecDeque<(u64, Work)>>,
    wake: Condvar,
    cancels: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    next: Mutex<u64>,
}

impl Queue {
    /// Create the queue and start its worker thread.
    pub fn start(app: AppHandle) -> Arc<Self> {
        let q = Arc::new(Self {
            jobs: Mutex::new(Vec::new()),
            pending: Mutex::new(VecDeque::new()),
            wake: Condvar::new(),
            cancels: Mutex::new(HashMap::new()),
            next: Mutex::new(1),
        });
        let q2 = q.clone();
        std::thread::Builder::new()
            .name("pano-jobs".into())
            .spawn(move || worker(app, q2))
            .expect("spawn job worker");
        q
    }

    /// Queue a job; returns its id.
    pub fn push(&self, app: &AppHandle, match_id: &str, kind: &str, title: &str, work: Work) -> u64 {
        let id = {
            let mut n = self.next.lock().unwrap();
            let id = *n;
            *n += 1;
            id
        };
        let info = JobInfo {
            id,
            match_id: match_id.to_string(),
            kind: kind.to_string(),
            title: title.to_string(),
            status: Status::Queued,
            progress: 0.0,
            stage: "Waiting".into(),
            fps: None,
            eta_secs: None,
            error: None,
            details: None,
            outputs: Vec::new(),
            steps: Vec::new(),
            why: None,
            elapsed_secs: None,
        };
        self.jobs.lock().unwrap().push(info.clone());
        self.cancels.lock().unwrap().insert(id, Arc::new(AtomicBool::new(false)));
        self.pending.lock().unwrap().push_back((id, work));
        self.wake.notify_one();
        let _ = app.emit("job-update", &info);
        id
    }

    /// Cancel a queued or running job.
    pub fn cancel(&self, app: &AppHandle, id: u64) {
        if let Some(c) = self.cancels.lock().unwrap().get(&id) {
            c.store(true, Ordering::Relaxed);
        }
        let mut removed = false;
        {
            let mut p = self.pending.lock().unwrap();
            let before = p.len();
            p.retain(|(i, _)| *i != id);
            removed = removed || p.len() != before;
        }
        if removed {
            let _ = self.set_status(app, id, Status::Cancelled, None, None);
        }
    }

    /// Snapshot of all jobs.
    pub fn list(&self) -> Vec<JobInfo> {
        self.jobs.lock().unwrap().clone()
    }

    /// Remove finished jobs from the list.
    pub fn clear_finished(&self) {
        self.jobs
            .lock()
            .unwrap()
            .retain(|j| matches!(j.status, Status::Queued | Status::Running));
    }

    /// Is anything queued or running?
    /// Drop finished jobs of a match (after it was deleted).
    pub fn forget_match(&self, match_id: &str) {
        self.jobs.lock().unwrap().retain(|j| j.match_id != match_id || matches!(j.status, Status::Queued | Status::Running));
    }

    /// Is any job queued or running?
    pub fn busy(&self) -> bool {
        self.jobs
            .lock()
            .unwrap()
            .iter()
            .any(|j| matches!(j.status, Status::Queued | Status::Running))
    }

    fn set_status(&self, app: &AppHandle, id: u64, s: Status, err: Option<String>, details: Option<String>) -> Option<JobInfo> {
        let info = {
            let mut jobs = self.jobs.lock().unwrap();
            let Some(j) = jobs.iter_mut().find(|j| j.id == id) else {
                return None;
            };
            j.status = s;
            if s == Status::Done {
                j.progress = 1.0;
                j.stage = "Finished".into();
                j.eta_secs = None;
            }
            if s == Status::Cancelled {
                j.stage = "Cancelled".into();
            }
            j.error = err;
            j.details = details;
            j.clone()
        };
        let _ = app.emit("job-update", &info);
        Some(info)
    }
}

fn worker(app: AppHandle, q: Arc<Queue>) {
    loop {
        let (id, work) = {
            let mut p = q.pending.lock().unwrap();
            while p.is_empty() {
                p = q.wake.wait(p).unwrap();
            }
            p.pop_front().expect("non-empty")
        };
        let cancel = q
            .cancels
            .lock()
            .unwrap()
            .get(&id)
            .cloned()
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        q.set_status(&app, id, Status::Running, None, None);
        let rep = Reporter {
            app: app.clone(),
            queue: q.clone(),
            id,
            cancel: cancel.clone(),
        };
        let started = std::time::Instant::now();
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(rep)));
        let end = match res {
            Ok(Ok(())) => q.set_status(&app, id, Status::Done, None, None),
            Ok(Err(e)) if cancel.load(Ordering::Relaxed) || e.to_string().contains("cancelled") => {
                q.set_status(&app, id, Status::Cancelled, None, None)
            }
            Ok(Err(e)) => {
                log::error!("job {id} failed: {e:#}");
                q.set_status(
                    &app,
                    id,
                    Status::Failed,
                    Some(crate::friendly_error(&e)),
                    Some(format!("{e:#}")),
                )
            }
            Err(p) => {
                let msg = p
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_else(|| "unknown panic".into());
                log::error!("job {id} panicked: {msg}");
                q.set_status(
                    &app,
                    id,
                    Status::Failed,
                    Some("Something went wrong inside the video engine.".into()),
                    Some(format!("panic: {msg}")),
                )
            }
        };
        if let Some(mut info) = end {
            info.elapsed_secs = Some(started.elapsed().as_secs_f64());
            crate::notify::job_ended(&app, &info);
        }
    }
}
