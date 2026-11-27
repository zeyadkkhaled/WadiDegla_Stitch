//! A single thread that owns the video decoders and GPU renderer used for
//! previews (they are not thread-safe). Commands send requests and wait for
//! the reply.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use anyhow::{Result, anyhow};
use base64::Engine;
use panorama_core::preview::{Pose, PreviewSession};
use panorama_core::sync::Timeline;
use panorama_core::reco_core::calibration::MatchCalibration;

/// What the preview should show.
#[derive(Debug, Clone)]
pub struct OpenSpec {
    /// Match id (cache key).
    pub key: String,
    /// Prepared left video.
    pub left: PathBuf,
    /// Prepared right video.
    pub right: PathBuf,
    /// Sync timeline.
    pub timeline: Timeline,
    /// Calibration (None = raw cameras only).
    pub calibration: Option<MatchCalibration>,
    /// Stitched output size.
    pub size: (u32, u32),
    /// Field outline to draw over stitched previews.
    pub outline: Option<panorama_core::reco_core::calibration::FieldRoi>,
}

enum Req {
    Cameras {
        spec: OpenSpec,
        t: f64,
        width: u32,
        reply: Sender<Result<(String, String)>>,
    },
    Stitched {
        spec: OpenSpec,
        t: Option<f64>,
        step: Option<f64>,
        pose: Pose,
        reply: Sender<Result<(String, f64)>>,
    },
    Close,
}

/// Handle to the preview thread.
pub struct PreviewWorker {
    tx: Sender<Req>,
}

fn data_url(jpeg: &[u8]) -> String {
    format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(jpeg)
    )
}

impl PreviewWorker {
    /// Start the thread.
    pub fn start() -> Self {
        let (tx, rx) = channel::<Req>();
        std::thread::Builder::new()
            .name("pano-preview".into())
            .spawn(move || run(rx))
            .expect("spawn preview thread");
        Self { tx }
    }

    /// Raw left/right camera frames at timeline time `t` as data URLs.
    pub fn cameras(&self, spec: OpenSpec, t: f64, width: u32) -> Result<(String, String)> {
        let (reply, rx) = channel();
        self.tx
            .send(Req::Cameras { spec, t, width, reply })
            .map_err(|_| anyhow!("preview stopped"))?;
        rx.recv().map_err(|_| anyhow!("preview stopped"))?
    }

    /// Stitched frame. `t` seeks; otherwise `step` advances (playback).
    pub fn stitched(&self, spec: OpenSpec, t: Option<f64>, step: Option<f64>, pose: Pose) -> Result<(String, f64)> {
        let (reply, rx) = channel();
        self.tx
            .send(Req::Stitched {
                spec,
                t,
                step,
                pose,
                reply,
            })
            .map_err(|_| anyhow!("preview stopped"))?;
        rx.recv().map_err(|_| anyhow!("preview stopped"))?
    }

    /// Release decoders (e.g. before deleting files).
    pub fn close(&self) {
        let _ = self.tx.send(Req::Close);
    }
}

struct Open {
    key: String,
    cal_sig: String,
    size: (u32, u32),
    offset: i64,
    session: PreviewSession,
    t: f64,
}

fn signature(c: &Option<MatchCalibration>) -> String {
    c.as_ref().map(|c| serde_json::to_string(c).unwrap_or_default()).unwrap_or_default()
}

fn ensure<'a>(cur: &'a mut Option<Open>, spec: &OpenSpec) -> Result<&'a mut Open> {
    let sig = signature(&spec.calibration);
    let reuse = matches!(cur, Some(o) if o.key == spec.key);
    if !reuse {
        *cur = None;
        let session = PreviewSession::open(
            &spec.left,
            &spec.right,
            spec.timeline,
            spec.calibration.as_ref(),
            spec.size.0,
            spec.size.1,
        )?;
        *cur = Some(Open {
            key: spec.key.clone(),
            cal_sig: sig.clone(),
            size: spec.size,
            offset: spec.timeline.offset_frames,
            session,
            t: -1.0,
        });
    }
    let o = cur.as_mut().expect("just set");
    if o.cal_sig != sig || o.size != spec.size {
        if let Some(c) = &spec.calibration {
            o.session.set_calibration(c, spec.size.0, spec.size.1)?;
        }
        o.cal_sig = sig;
        o.size = spec.size;
    }
    if o.offset != spec.timeline.offset_frames {
        o.session.set_timeline(spec.timeline);
        o.offset = spec.timeline.offset_frames;
        o.t = -1.0;
    }
    Ok(o)
}

fn run(rx: Receiver<Req>) {
    let mut cur: Option<Open> = None;
    while let Ok(req) = rx.recv() {
        match req {
            Req::Close => cur = None,
            Req::Cameras { spec, t, width, reply } => {
                let r = (|| {
                    let o = ensure(&mut cur, &spec)?;
                    o.session.seek(t)?;
                    o.t = t;
                    let l = o.session.camera_jpeg(true, width, 80)?;
                    let r = o.session.camera_jpeg(false, width, 80)?;
                    Ok((data_url(&l), data_url(&r)))
                })();
                let _ = reply.send(r);
            }
            Req::Stitched {
                spec,
                t,
                step,
                pose,
                reply,
            } => {
                let r = (|| {
                    let o = ensure(&mut cur, &spec)?;
                    match (t, step) {
                        (Some(t), _) => {
                            if (t - o.t).abs() > 1e-3 {
                                o.session.seek(t)?;
                                o.t = t;
                            }
                        }
                        (None, Some(s)) => {
                            o.t = o.session.advance(s)?;
                        }
                        (None, None) => {
                            if o.t < 0.0 {
                                o.session.seek(0.0)?;
                                o.t = 0.0;
                            }
                        }
                    }
                    o.session.set_outline(spec.outline.clone());
                    let jpg = o.session.stitched_jpeg(pose, 82)?;
                    Ok((data_url(&jpg), o.t))
                })();
                let _ = reply.send(r);
            }
        }
    }
}
