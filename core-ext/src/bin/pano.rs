//! `pano`: command-line front end for panorama-core (testing, scripting and
//! the end-to-end `run-all` check). The desktop app uses the same library.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use panorama_core::export::{ExportRequest, QualityPreset, Segment, ViewMode};
use panorama_core::{calibrate, export, lens, media, prepare, suggest, sync, view};

#[derive(Parser)]
#[command(name = "pano", version, about = "Panorama Studio engine tools")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Probe video files.
    Probe { files: Vec<PathBuf> },
    /// Search the lens database.
    LensSearch {
        query: String,
        #[arg(long, default_value_t = 0)]
        width: u32,
        #[arg(long, default_value_t = 0)]
        height: u32,
    },
    /// Save the default (or a model's) lens preset scaled to a video.
    LensPreset {
        /// Video whose size to scale to.
        video: PathBuf,
        /// Phone model (default iPhone 13).
        #[arg(long, default_value = "iPhone 13")]
        model: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Join / normalise inputs.
    /// AI providers and accelerated (Core ML / DirectML) vs CPU detections on
    /// frames of a video (or a synthetic input). Exit 1 when they differ.
    AiCheck {
        #[arg(long)]
        model: PathBuf,
        /// Videos or images (repeatable); frames are spread over each video.
        #[arg(long)]
        video: Vec<PathBuf>,
        #[arg(long, default_value_t = 3)]
        frames: usize,
        /// Fail unless the CPU finds at least this many detections (a meaningful test).
        #[arg(long, default_value_t = 0)]
        min_detections: usize,
    },
    /// Validate the HDR tone-map routes by their output; prints the scores.
    /// Exit 1 when no route passes or a corrupted frame is not caught.
    TonemapCheck {
        /// Write the reference frame (RGB24) from this route instead.
        #[arg(long)]
        write_reference: Option<PathBuf>,
        #[arg(long, default_value = "libplacebo")]
        route: String,
    },
    Prepare {
        #[arg(long, num_args = 1.., required = true)]
        left: Vec<PathBuf>,
        #[arg(long, num_args = 1.., required = true)]
        right: Vec<PathBuf>,
        #[arg(long)]
        work: PathBuf,
    },
    /// Audio sync analysis.
    Sync { left: PathBuf, right: PathBuf },
    /// Detect the phone / lens per camera (metadata, else scored candidates).
    DetectLens {
        /// Prepared left video.
        left: PathBuf,
        /// Prepared right video.
        right: PathBuf,
        /// Original left recording (metadata); default = `left`.
        #[arg(long)]
        left_orig: Option<PathBuf>,
        /// Original right recording (metadata); default = `right`.
        #[arg(long)]
        right_orig: Option<PathBuf>,
        /// Sync offset (frames); measured when omitted.
        #[arg(long, allow_hyphen_values = true)]
        sync: Option<i64>,
        /// Only print the metadata tags.
        #[arg(long)]
        tags_only: bool,
    },
    /// Calibrate with the default lens preset and audio sync.
    Calibrate {
        left: PathBuf,
        right: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = 6)]
        frames: usize,
        /// Use this sync offset (frames) instead of analysing audio.
        #[arg(long, allow_hyphen_values = true)]
        sync: Option<i64>,
        #[arg(long, default_value = "iPhone 13")]
        model: String,
        /// Use the Nth ranked lens preset (0 = best) for both sides.
        #[arg(long, default_value_t = 0)]
        lens_rank: usize,
        /// Ignore the phone model tag in the files and use --model.
        #[arg(long)]
        force_model: bool,
        /// Phone model for the right camera only (overrides its tag and --model).
        #[arg(long)]
        right_model: Option<String>,
        /// Seconds (left video time) to skip at the start when sampling frames.
        #[arg(long, default_value_t = 0.0)]
        skip_start: f64,
        /// Seconds to skip at the end when sampling frames.
        #[arg(long, default_value_t = 0.0)]
        skip_end: f64,
    },
    /// Solve the full-pitch view for an output size.
    SolveView {
        calibration: PathBuf,
        #[arg(long, default_value_t = 3840)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        /// Input video (for its size).
        #[arg(long)]
        video: PathBuf,
        /// "fit" (whole field outline in frame, soft fill) or "no-empty".
        #[arg(long, default_value = "no-empty")]
        framing: String,
        /// Field outline JSON (`{"left": [[x,y],...], "right": [...]}`).
        #[arg(long)]
        roi: Option<PathBuf>,
        /// Curved (cylindrical) projection.
        #[arg(long)]
        curved: bool,
        /// Off-centre window fit: flat | curved | panini | auto (compares all three).
        #[arg(long)]
        window: Option<String>,
        /// Panini strength.
        #[arg(long, default_value_t = 1.0)]
        panini: f32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Detect the pitch outline automatically (green area).
    DetectPitch {
        left: PathBuf,
        right: PathBuf,
        #[arg(long, allow_hyphen_values = true, default_value_t = 0)]
        sync: i64,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Render one stitched still at a timeline time.
    Still {
        left: PathBuf,
        right: PathBuf,
        calibration: PathBuf,
        #[arg(long, default_value_t = 10.0)]
        at: f64,
        /// View JSON from solve-view; default = reco's default 16:9 view.
        #[arg(long)]
        view: Option<PathBuf>,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Export a video.
    Export {
        left: PathBuf,
        right: PathBuf,
        calibration: PathBuf,
        #[arg(long, value_parser = ["full", "broadcast"], default_value = "full")]
        mode: String,
        #[arg(long)]
        view: Option<PathBuf>,
        #[arg(long)]
        model: Option<PathBuf>,
        #[arg(long, default_value_t = 3840)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        /// Segments as start-end seconds, e.g. 10-70 (repeatable).
        #[arg(long)]
        segment: Vec<String>,
        #[arg(long)]
        max_frames: Option<u64>,
        /// Skip colour/exposure matching between the cameras.
        #[arg(long)]
        no_color_match: bool,
        /// Write reco's per-frame pipeline events (JSONL) here.
        #[arg(long)]
        events: Option<PathBuf>,
        /// Broadcast: ball | balanced | players.
        #[arg(long, default_value = "balanced")]
        follow: String,
        /// Broadcast: calm | normal | fast.
        #[arg(long, default_value = "normal")]
        speed: String,
        /// hevc | h264 | av1.
        #[arg(long, default_value = "hevc")]
        codec: String,
        /// draft | standard | high | archive.
        #[arg(long, default_value = "standard")]
        quality: String,
        /// Advanced 0-100 quality value (overrides --quality).
        #[arg(long)]
        quality_value: Option<u8>,
        /// Output frame rate (default: as recorded).
        #[arg(long)]
        fps_out: Option<f64>,
        #[arg(long)]
        no_audio: bool,
        /// Burn in a match clock: JSON file with ClockOptions.
        #[arg(long)]
        clock: Option<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Statistics of a broadcast export from its events log.
    BroadcastStats {
        events: PathBuf,
        #[arg(long, default_value_t = 30.0)]
        fps: f64,
    },
    /// Debug overlay: full panorama with detections / target / camera box
    /// over the broadcast output.
    Overlay {
        left: PathBuf,
        right: PathBuf,
        calibration: PathBuf,
        /// Full-pitch view JSON (curved recommended).
        #[arg(long)]
        view: PathBuf,
        /// Events JSONL of the broadcast export.
        #[arg(long)]
        events: PathBuf,
        /// The broadcast export.
        #[arg(long)]
        broadcast: PathBuf,
        /// Segment start used for the broadcast export (timeline seconds).
        #[arg(long, default_value_t = 0.0)]
        start: f64,
        #[arg(long, default_value_t = 20.0)]
        secs: f64,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Suggest match start / end.
    Suggest {
        left: PathBuf,
        right: PathBuf,
        #[arg(long, allow_hyphen_values = true, default_value_t = 0)]
        sync: i64,
    },
    /// Count black pixels on the borders of an output video.
    CheckBlack {
        video: PathBuf,
        #[arg(long, default_value_t = 5)]
        samples: usize,
    },
    /// List working H.264 encoders.
    Encoders,
    /// Set lenses guessed by older betas back to automatic in a venue file.
    MigrateVenue {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// End-to-end check over pair folders -> markdown report.
    RunAll {
        /// Folders with left/right videos (names containing "left"/"right").
        #[arg(required = true)]
        pairs: Vec<PathBuf>,
        #[arg(long, default_value = "out")]
        work: PathBuf,
        #[arg(long, default_value = "docs/report.md")]
        report: PathBuf,
        /// Export at most this many seconds per pair (0 = suggested window).
        #[arg(long, default_value_t = 0.0)]
        max_secs: f64,
        /// Also export the broadcast view with this YOLO model.
        #[arg(long)]
        model: Option<PathBuf>,
    },
}

fn main() -> Result<()> {
    panorama_core::init_cli_logging();
    media::export_tool_dir_to_path();
    let cli = Cli::parse();
    let cancel = Arc::new(AtomicBool::new(false));
    match cli.cmd {
        Cmd::Probe { files } => {
            for f in files {
                println!("{}", serde_json::to_string_pretty(&media::probe(&f)?)?);
            }
        }
        Cmd::LensSearch {
            query,
            width,
            height,
        } => {
            for c in lens::search(&query, width, height).into_iter().take(40) {
                println!("{}", c.label());
            }
            println!("--- ranked main-lens presets for '{query}':");
            for c in lens::ranked_for_model(&query, width.max(1), height.max(1))
                .into_iter()
                .take(8)
            {
                println!("{}", c.label());
            }
        }
        Cmd::LensPreset {
            video,
            model,
            output,
        } => {
            let i = media::probe(&video)?;
            let c = lens::preset_for_model(&model, i.width, i.height)
                .with_context(|| format!("no profile for {model}"))?;
            lens::save_profile(&c, &output)?;
            println!(
                "{} -> {} (fx={:.1} fy={:.1} cx={:.1} cy={:.1} d={:?})",
                c.candidate.as_ref().map(|c| c.label()).unwrap_or_default(),
                output.display(),
                c.params.fx,
                c.params.fy,
                c.params.cx,
                c.params.cy,
                c.params.d
            );
        }
        Cmd::AiCheck { model, video, frames, min_detections } => {
            let d = panorama_core::broadcast::ai_diagnostics(&model);
            println!("providers: {:?}", d.providers);
            if !d.provider_errors.is_empty() {
                println!("provider errors: {:?}", d.provider_errors);
            }
            println!("ai runs on: {}", panorama_core::broadcast::ai_provider(&d));
            #[cfg(feature = "ort")]
            {
                let c = panorama_core::broadcast::compare_inputs(&model, |size| {
                    let mut all: Vec<Vec<f32>> = Vec::new();
                    for v in &video {
                        match grab_chw(v, size, frames) {
                            Ok(f) => all.extend(f),
                            Err(e) => eprintln!("frames of {}: {e:#}", v.display()),
                        }
                    }
                    if all.is_empty() {
                        all.push(panorama_core::broadcast::synthetic_input(size));
                    }
                    all
                })?;
                println!(
                    "accelerated vs CPU: {} | detections {} vs {} | max box diff {:.2} px | max conf diff {:.3} | {:.1} ms vs {:.1} ms per {}x{} inference ({:.1} vs {:.1} fps)",
                    if c.ok { "MATCH" } else { "DIFFERENT" },
                    c.dets_accel, c.dets_cpu, c.max_box_px, c.max_conf, c.accel_ms, c.cpu_ms, c.input_size, c.input_size,
                    1000.0 / c.accel_ms.max(1e-3), 1000.0 / c.cpu_ms.max(1e-3)
                );
                if !c.ok {
                    bail!("accelerated and CPU detections differ");
                }
                if c.dets_cpu < min_detections {
                    bail!("only {} CPU detections on the test inputs (need {min_detections})", c.dets_cpu);
                }
            }
        }
        Cmd::TonemapCheck {
            write_reference,
            route,
        } => {
            use panorama_core::tonemap_check as tc;
            let r = media::ToneMap::from_id(&route).context("unknown route")?;
            if let Some(out) = write_reference {
                tc::write_reference(r, &out)?;
                println!("wrote {}", out.display());
                return Ok(());
            }
            println!("gpu: {}", tc::gpu_info());
            let mut any = false;
            for c in media::tonemap_candidates() {
                let sc = tc::score_route(*c);
                any |= sc.ok;
                match &sc.error {
                    Some(e) => println!("route {:<14} FAILED   {e}", sc.route),
                    None => println!(
                        "route {:<14} {}  dE {:6.2}  cast {:5.2}",
                        sc.route,
                        if sc.ok { "ok      " } else { "REJECTED" },
                        sc.de,
                        sc.cast
                    ),
                }
                if let Ok(f) = tc::render_route(*c) {
                    let (de, cast) =
                        tc::color_sanity(&tc::corrupt_green_magenta(&f), tc::reference());
                    if cast <= tc::MAX_CAST {
                        bail!(
                            "{}: green/magenta-corrupted frame NOT caught (dE {de:.2}, cast {cast:.2})",
                            c.id()
                        );
                    }
                    println!("    corrupted copy caught: dE {de:.2}, cast {cast:.2}");
                }
            }
            println!(
                "chosen: {}",
                media::tonemap_route().map(|r| r.name()).unwrap_or("none")
            );
            println!(
                "chosen-id: {}",
                media::tonemap_route().map(|r| r.id()).unwrap_or("none")
            );
            if !any {
                bail!("no tone-map route passed");
            }
        }
        Cmd::Prepare { left, right, work } => {
            let p = prepare::prepare_pair(
                &left,
                &right,
                &prepare::PrepareOptions {
                    work_dir: work,
                    encoder: None,
                },
                &cancel,
                |p| eprint!("\r{} {:5.1}%   ", p.stage, p.fraction * 100.0),
            )?;
            eprintln!();
            println!("{}", serde_json::to_string_pretty(&p)?);
        }
        Cmd::Sync { left, right } => {
            let fps = media::probe(&left)?.fps();
            let t = std::time::Instant::now();
            let r = sync::analyse(&left, &right, fps)?;
            println!("{}", serde_json::to_string_pretty(&r)?);
            eprintln!("sync took {:.1}s", t.elapsed().as_secs_f64());
        }
        Cmd::DetectLens {
            left,
            right,
            left_orig,
            right_orig,
            sync: sync_arg,
            tags_only,
        } => {
            let lo = left_orig.unwrap_or_else(|| left.clone());
            let ro = right_orig.unwrap_or_else(|| right.clone());
            if tags_only {
                for p in [&lo, &ro] {
                    let id = panorama_core::lensdetect::identify(p)?;
                    println!(
                        "{}: {:?} / {:?} focal35 {:?} encoder {:?}",
                        p.display(),
                        id.make,
                        id.model,
                        id.focal_35mm,
                        id.encoder
                    );
                }
                return Ok(());
            }
            let li = media::probe(&left)?;
            let ri = media::probe(&right)?;
            let off = match sync_arg {
                Some(s) => s,
                None => sync::analyse(&left, &right, li.fps())?.offset_frames,
            };
            let (w, h) = (li.width, li.height);
            let (l2, r2) = (left.clone(), right.clone());
            let mut cal = |lp: &panorama_core::reco_core::calibration::CameraParams,
                           rp: &panorama_core::reco_core::calibration::CameraParams,
                           frames: usize| {
                let t0 = std::time::Instant::now();
                let r = calibrate::calibrate(&calibrate::CalibrateRequest {
                    left: l2.clone(),
                    right: r2.clone(),
                    left_lens: lp.clone(),
                    right_lens: rp.clone(),
                    sync_offset_frames: off,
                    num_frames: frames,
                    skip_start_secs: 0.0,
                    skip_end_secs: 0.0,
                    field_roi: None,
                });
                match r {
                    Ok(o) => {
                        eprintln!(
                            "  calibrated in {:.0}s: conf {:.3}, {} matches, err {:?}",
                            t0.elapsed().as_secs_f64(),
                            o.confidence,
                            o.total_matches,
                            o.mean_error_px
                        );
                        Some((o.confidence, o.total_matches, o.mean_error_px))
                    }
                    Err(e) => {
                        eprintln!("  calibration failed: {e:#}");
                        None
                    }
                }
            };
            let lo_v = [lo];
            let ro_v = [ro];
            let res = panorama_core::lensdetect::detect(
                &panorama_core::lensdetect::DetectInput {
                    left_originals: &lo_v,
                    right_originals: &ro_v,
                    left: &left,
                    right: &right,
                    width: w,
                    height: h,
                    left_duration: li.duration,
                    right_duration: ri.duration,
                },
                &mut cal,
                |s| eprintln!("{s}"),
            )?;
            for (side, d) in ["left", "right"].iter().zip(res.iter()) {
                println!("{side}: {}", d.summary());
                for s in &d.scored {
                    println!(
                        "    {:<28} score {:.3}  line {:>6}  conf {:>5}  matches {:>5}  err {}",
                        panorama_core::lensdetect::short_label(&s.candidate),
                        s.score,
                        s.line_rms_deg
                            .map(|v| format!("{v:.3}"))
                            .unwrap_or("-".into()),
                        s.calib_confidence
                            .map(|v| format!("{v:.2}"))
                            .unwrap_or("-".into()),
                        s.matches.map(|v| v.to_string()).unwrap_or("-".into()),
                        s.reproj_px.map(|v| format!("{v:.2}")).unwrap_or("-".into()),
                    );
                }
            }
            println!(
                "{}",
                serde_json::to_string(
                    &res.iter()
                        .map(|d| (d.summary(), d.choice.candidate.clone()))
                        .collect::<Vec<_>>()
                )?
            );
        }
        Cmd::Calibrate {
            left,
            right,
            output,
            frames,
            sync: sync_arg,
            model,
            lens_rank,
            force_model,
            right_model,
            skip_start,
            skip_end,
        } => {
            let li = media::probe(&left)?;
            let ri = media::probe(&right)?;
            let off = match sync_arg {
                Some(s) => s,
                None => {
                    let r = sync::analyse(&left, &right, li.fps())?;
                    eprintln!(
                        "sync: {:.3}s = {} frames, confidence {:.2} ({})",
                        r.offset_secs, r.offset_frames, r.confidence, r.verdict
                    );
                    r.offset_frames
                }
            };
            let pick = |tag: Option<&str>, w: u32, h: u32| -> Result<lens::LensChoice> {
                let m = if force_model {
                    model.as_str()
                } else {
                    tag.unwrap_or(&model)
                };
                let c = lens::ranked_for_model(m, w, h)
                    .into_iter()
                    .nth(lens_rank)
                    .context("no lens profile")?;
                Ok(lens::LensChoice {
                    params: lens::scale_to(&lens::load(&c)?, w, h),
                    candidate: Some(c),
                })
            };
            let ll = pick(li.model.as_deref(), li.width, li.height)?;
            let rl = match &right_model {
                Some(m) => {
                    let c = lens::ranked_for_model(m, ri.width, ri.height)
                        .into_iter()
                        .next()
                        .context("no lens profile")?;
                    lens::LensChoice {
                        params: lens::scale_to(&lens::load(&c)?, ri.width, ri.height),
                        candidate: Some(c),
                    }
                }
                None => pick(ri.model.as_deref(), ri.width, ri.height)?,
            };
            eprintln!(
                "lenses: left {} / right {}",
                ll.candidate.as_ref().map(|c| c.label()).unwrap_or_default(),
                rl.candidate.as_ref().map(|c| c.label()).unwrap_or_default()
            );
            let out = calibrate::calibrate(&calibrate::CalibrateRequest {
                left,
                right,
                left_lens: ll.params,
                right_lens: rl.params,
                sync_offset_frames: off,
                num_frames: frames,
                skip_start_secs: skip_start,
                skip_end_secs: skip_end,
                field_roi: None,
            })?;
            calibrate::save(&out.calibration, &output)?;
            eprintln!(
                "calibrated in {:.1}s: confidence {:.2}, {} matches over {} frames, error {:?}",
                out.elapsed_secs,
                out.confidence,
                out.total_matches,
                out.frames_used,
                out.mean_error_px
            );
        }
        Cmd::SolveView {
            calibration,
            width,
            height,
            video,
            framing,
            roi,
            curved,
            window,
            panini,
            output,
        } => {
            let cal = calibrate::load(&calibration)?;
            let i = media::probe(&video)?;
            let t = std::time::Instant::now();
            let roi: Option<panorama_core::reco_core::calibration::FieldRoi> = match roi {
                Some(f) => Some(serde_json::from_slice(&std::fs::read(f)?)?),
                None => cal.field_roi.clone(),
            };
            let aspect = width as f32 / height as f32;
            let v = if let Some(win) = window {
                use panorama_core::frame::{Projection, fit_frame};
                let roi =
                    roi.context("window fit needs --roi (or an outline in the calibration)")?;
                let fr = match win.as_str() {
                    "flat" => fit_frame(&cal, &roi, Projection::Flat, panini, aspect, 0.025)?,
                    "curved" => fit_frame(&cal, &roi, Projection::Curved, panini, aspect, 0.025)?,
                    "panini" => fit_frame(&cal, &roi, Projection::Panini, panini, aspect, 0.025)?,
                    _ => {
                        let all = view::projection_options(
                            &cal, i.width, i.height, aspect, &roi, panini, 0.0, 0.025, None,
                        )?;
                        for o in &all {
                            eprintln!(
                                "option {:?}: growth {:.2}, empty {:.1} %, cut off {:.1} %, bend {:.1} %, recommended {}, warning {:?}",
                                o.frame.projection,
                                o.edge_growth,
                                o.empty * 100.0,
                                o.outside * 100.0,
                                o.bend * 100.0,
                                o.recommended,
                                o.warning
                            );
                        }
                        // Auto = the best whole-pitch fit, as the app does.
                        let opts = view::fit_options(
                            &cal, i.width, i.height, aspect, &roi, panini, 0.0, 0.025,
                        )?;
                        for o in &opts {
                            eprintln!(
                                "{:?}: edges {:?} deg, edge growth {:.2}, empty {:.1} %, score {:.2}",
                                o.frame.projection,
                                o.frame.edges_deg().map(|e| (e * 10.0).round() / 10.0),
                                o.edge_growth,
                                o.empty * 100.0,
                                o.score
                            );
                        }
                        opts[0].frame
                    }
                };
                eprintln!(
                    "frame {:?}: edges {:?} deg, edge growth {:.2}",
                    fr.projection,
                    fr.edges_deg(),
                    fr.edge_growth()
                );
                view::view_from_frame(fr, aspect, view::Framing::FitPitch)
            } else if framing == "fit" {
                let roi =
                    roi.context("fit framing needs --roi (or an outline in the calibration)")?;
                view::solve_fit_pitch(&cal, i.width, i.height, aspect, &roi, 0.025, curved)?
            } else {
                view::solve_full_pitch(
                    &cal,
                    i.width,
                    i.height,
                    &view::SolveOptions {
                        aspect,
                        field_roi: roi,
                        cylindrical: curved,
                        ..Default::default()
                    },
                )?
            };
            eprintln!(
                "empty canvas in frame: {:.2} %",
                100.0 * view::empty_fraction(&cal, i.width, i.height, &v)?
            );
            std::fs::write(&output, serde_json::to_string_pretty(&v)?)?;
            println!("{}", serde_json::to_string_pretty(&v)?);
            eprintln!("solved in {:.1}s", t.elapsed().as_secs_f64());
        }
        Cmd::Still {
            left,
            right,
            calibration,
            at,
            view: view_file,
            width,
            height,
            output,
        } => {
            let cal = calibrate::load(&calibration)?;
            let li = media::probe(&left)?;
            let ri = media::probe(&right)?;
            let tl = sync::Timeline {
                offset_frames: cal.sync_offset,
                fps: li.fps(),
                left_duration: li.duration,
                right_duration: ri.duration,
            };
            let mut s = panorama_core::preview::PreviewSession::open(
                &left,
                &right,
                tl,
                Some(&cal),
                width,
                height,
            )?;
            s.seek(at)?;
            let (pose, fill, curved) = match view_file {
                Some(f) => {
                    let v: view::FullPitchView = serde_json::from_slice(&std::fs::read(f)?)?;
                    (
                        panorama_core::preview::Pose::from_view(&v),
                        v.fill,
                        v.cylindrical,
                    )
                }
                None => (
                    panorama_core::preview::Pose {
                        yaw: 0.0,
                        pitch: 0.0,
                        fov: 75.0,
                        cylindrical: false,
                        fill: false,
                        color: None,
                        frame: None,
                        seam: 0.0,
                        fill_style: 0,
                        fill_color: None,
                    },
                    false,
                    false,
                ),
            };
            let _ = (fill, curved);
            let (px, w, h) = s.stitched_rgba(pose)?;
            view::save_rgba(&px, w, h, &output)?;
            let c = view::coverage_of(&px, w, h);
            println!("{} ({} black pixels)", output.display(), c.total);
        }
        Cmd::Export {
            left,
            right,
            calibration,
            mode,
            view: view_file,
            model,
            width,
            height,
            segment,
            max_frames,
            no_color_match,
            events,
            follow,
            speed,
            codec,
            quality,
            quality_value,
            fps_out,
            no_audio,
            clock,
            output,
        } => {
            let cal = calibrate::load(&calibration)?;
            let full_pitch = match view_file {
                Some(f) => Some(serde_json::from_slice(&std::fs::read(f)?)?),
                None => None,
            };
            let segments = segment
                .iter()
                .map(|s| parse_segment(s))
                .collect::<Result<Vec<_>>>()?;
            let req = ExportRequest {
                left,
                right,
                calibration: cal,
                sync_offset: None,
                mode: if mode == "broadcast" {
                    ViewMode::Broadcast
                } else {
                    ViewMode::FullPitch
                },
                width,
                height,
                quality: match quality.as_str() {
                    "draft" => QualityPreset::Draft,
                    "high" => QualityPreset::High,
                    "archive" => QualityPreset::Archive,
                    _ => QualityPreset::Standard,
                },
                encoder: None,
                segments,
                output,
                full_pitch,
                model,
                max_frames,
                pad_to: None,
                match_colors: !no_color_match,
                broadcast: panorama_core::broadcast::BroadcastOptions {
                    follow: match follow.as_str() {
                        "ball" => panorama_core::broadcast::Follow::Ball,
                        "players" => panorama_core::broadcast::Follow::Players,
                        _ => panorama_core::broadcast::Follow::Balanced,
                    },
                    speed: match speed.as_str() {
                        "calm" => panorama_core::broadcast::Speed::Calm,
                        "fast" => panorama_core::broadcast::Speed::Fast,
                        "reco-default" => panorama_core::broadcast::Speed::RecoDefault,
                        _ => panorama_core::broadcast::Speed::Normal,
                    },
                    min_fov: None,
                },
                events,
                codec: match codec.as_str() {
                    "h264" => export::OutCodec::H264,
                    "av1" => export::OutCodec::Av1,
                    _ => export::OutCodec::Hevc,
                },
                quality_value,
                fps_out,
                audio: !no_audio,
                adjust: Default::default(),
                seam_offset: 0.0,
                blend: None,
                clock: match &clock {
                    Some(p) => Some(serde_json::from_slice(&std::fs::read(p)?)?),
                    None => None,
                },
            };
            let r = export::run_export(&req, cancel.clone(), |p| {
                eprint!(
                    "\r{} {}/{} frames  {:.1} fps  ETA {:.0}s   ",
                    p.stage, p.frames_done, p.frames_total, p.fps, p.eta_secs
                );
            })?;
            eprintln!();
            println!("{}", serde_json::to_string_pretty(&r)?);
        }
        Cmd::DetectPitch {
            left,
            right,
            sync: off,
            output,
        } => {
            let li = media::probe(&left)?;
            let ri = media::probe(&right)?;
            let tl = sync::Timeline {
                offset_frames: off,
                fps: li.fps(),
                left_duration: li.duration,
                right_duration: ri.duration,
            };
            let roi = panorama_core::pitch::detect(&left, &right, &tl, 0.0, tl.duration())?;
            std::fs::write(&output, serde_json::to_string_pretty(&roi)?)?;
            println!("{}", serde_json::to_string_pretty(&roi)?);
        }
        Cmd::Suggest {
            left,
            right,
            sync: off,
        } => {
            let li = media::probe(&left)?;
            let ri = media::probe(&right)?;
            let tl = sync::Timeline {
                offset_frames: off,
                fps: li.fps(),
                left_duration: li.duration,
                right_duration: ri.duration,
            };
            let t = std::time::Instant::now();
            let lsig = suggest::signals(&left, tl.left_skip(), tl.duration(), &cancel)?;
            let rsig = suggest::signals(&right, tl.right_skip(), tl.duration(), &cancel)?;
            if std::env::var_os("PANO_DEBUG_SIGNALS").is_some() {
                let n = lsig.activity.len().min(rsig.activity.len());
                for m in 0..n.div_ceil(60) {
                    let r = m * 60..((m + 1) * 60).min(n);
                    let avg = |v: &[f32]| v[r.clone()].iter().sum::<f32>() / r.len() as f32;
                    let mx = |v: &[f32]| v[r.clone()].iter().cloned().fold(0f32, f32::max);
                    eprintln!(
                        "min {m:3}: act L {:5.2} R {:5.2} | cam L {:5.2}/{:5.2} R {:5.2}/{:5.2}",
                        avg(&lsig.activity),
                        avg(&rsig.activity),
                        avg(&lsig.camera_motion),
                        mx(&lsig.camera_motion),
                        avg(&rsig.camera_motion),
                        mx(&rsig.camera_motion)
                    );
                }
            }
            let mut s = suggest::suggest_from_signals(&lsig, &rsig);
            s.activity.clear();
            println!("{}", serde_json::to_string_pretty(&s)?);
            eprintln!("analysis took {:.1}s", t.elapsed().as_secs_f64());
        }
        Cmd::BroadcastStats { events, fps } => {
            let st = panorama_core::broadcast::analyse(&events, 16.0 / 9.0, fps, 40.0)?;
            println!("{}", serde_json::to_string_pretty(&st)?);
        }
        Cmd::Overlay {
            left,
            right,
            calibration,
            view: view_file,
            events,
            broadcast,
            start,
            secs,
            output,
        } => {
            let cal = calibrate::load(&calibration)?;
            let v: view::FullPitchView = serde_json::from_slice(&std::fs::read(view_file)?)?;
            let li = media::probe(&left)?;
            let ri = media::probe(&right)?;
            let tl = sync::Timeline {
                offset_frames: cal.sync_offset,
                fps: li.fps(),
                left_duration: li.duration,
                right_duration: ri.duration,
            };
            panorama_core::broadcast::render_overlay(
                &events,
                &left,
                &right,
                &cal,
                &tl,
                &v,
                start,
                secs,
                &broadcast,
                16.0 / 9.0,
                &output,
            )?;
            println!("{}", output.display());
        }
        Cmd::CheckBlack { video, samples } => {
            for (t, n) in export::black_border_check(&video, samples)? {
                println!("t={t:8.1}s  black border pixels: {n}");
            }
        }
        Cmd::MigrateVenue { input, output } => {
            let mut v: panorama_core::project::Venue = serde_json::from_slice(&std::fs::read(&input)?)?;
            let show = |v: &panorama_core::project::Venue| {
                v.lens_info.as_ref().map(|i| format!("{:?} / {:?}", i[0].source, i[1].source)).unwrap_or_default()
            };
            let before = show(&v);
            let changed = v.migrate_auto_lenses();
            println!("{}: {before} -> {} (changed: {changed}, calibration kept: {})", v.name, show(&v), v.calibration.is_some());
            panorama_core::project::write_json(&output, &v)?;
        }
        Cmd::Encoders => {
            for e in media::available_h264_encoders() {
                println!("{e}");
            }
        }
        Cmd::RunAll {
            pairs,
            work,
            report,
            max_secs,
            model,
        } => {
            let md = panorama_core::report::run_all(
                &panorama_core::report::RunAllOptions {
                    pairs: &pairs,
                    work: &work,
                    report: &report,
                    max_secs,
                    model: model.as_deref(),
                },
                cancel,
            )?;
            println!("{md}");
        }
    }
    Ok(())
}

fn parse_segment(s: &str) -> Result<Segment> {
    let (a, b) = s
        .split_once('-')
        .context("segment must look like START-END")?;
    let start: f64 = a.trim().parse()?;
    let end: f64 = b.trim().parse()?;
    if end <= start {
        bail!("segment end must be after start: {s}");
    }
    Ok(Segment { start, end })
}

#[allow(dead_code)]
fn exists(p: &Path) -> bool {
    p.exists()
}

/// `n` frames spread over `video`, scaled to size x size, as CHW floats 0..1.
#[cfg(feature = "ort")]
fn grab_chw(video: &Path, size: u32, n: usize) -> Result<Vec<Vec<f32>>> {
    // Still images: one frame.
    let dur = media::probe(video).map(|i| i.duration).unwrap_or(0.0);
    let n = if dur < 0.2 { 1 } else { n };
    let s = size as usize;
    let mut out = Vec::new();
    for i in 0..n.max(1) {
        let t = dur * (i as f64 + 0.5) / n.max(1) as f64;
        let mut cmd = media::command("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error"]);
        if dur >= 0.2 {
            cmd.args(["-ss", &format!("{t:.3}")]);
        }
        let o = cmd
            .arg("-i")
            .arg(video)
            .args(["-frames:v", "1", "-vf", &format!("scale={s}:{s}"), "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
            .output()?;
        if o.stdout.len() != s * s * 3 {
            bail!("could not read a frame at {t:.1} s");
        }
        let mut chw = vec![0f32; 3 * s * s];
        for (p, px) in o.stdout.chunks_exact(3).enumerate() {
            for c in 0..3 {
                chw[c * s * s + p] = px[c] as f32 / 255.0;
            }
        }
        out.push(chw);
    }
    Ok(out)
}
