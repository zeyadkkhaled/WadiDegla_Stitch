//! Regression test (v0.3.3): Fit pitch + Panini on the venue calibrations of
//! the short test pair and of the full first half keeps its framing, and the
//! export leaves no pixel empty after the fill (the dark wedges at the top /
//! bottom of the seam in v0.3.2). Numbers only, grey test frames; needs a GPU
//! (skipped without one).

use panorama_core::frame::{Projection, fit_frame};
use panorama_core::reco_core::calibration::FieldRoi;
use panorama_core::{calibrate, view};

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn check(cal_file: &str, want_edges: [f32; 4]) {
    if panorama_core::reco_core::gpu::GpuContext::new_blocking().is_err() {
        eprintln!("no GPU: skipped");
        return;
    }
    let cal = calibrate::load(&fixture(cal_file)).unwrap();
    let roi: FieldRoi = serde_json::from_slice(&std::fs::read(fixture("roi.json")).unwrap()).unwrap();
    let aspect = 3840.0 / 1080.0;
    let fr = fit_frame(&cal, &roi, Projection::Panini, 1.0, aspect, 0.025).unwrap();
    let e = fr.edges_deg();
    for k in 0..4 {
        assert!((e[k] - want_edges[k]).abs() < 0.3, "{cal_file}: edges {e:?}, expected {want_edges:?}");
    }
    let v = view::view_from_frame(fr, aspect, view::Framing::FitPitch);
    let empty = view::unfilled_fraction(&cal, 1920, 1080, &v, 1920).unwrap();
    assert!(empty == 0.0, "{cal_file}: {:.4} % of the frame left black after the fill", empty * 100.0);
}

#[test]
fn panini_fit_short_pair_has_no_gaps() {
    check("cal_short.json", SHORT);
}

#[test]
fn panini_fit_full_match_has_no_gaps() {
    check("cal_full.json", [-83.03, 76.23, -34.35, 14.34]);
}

// Panini fit of the short pair (v0.3.1 and v0.3.3 give the same frame).
const SHORT: [f32; 4] = [-78.66, 71.80, -32.19, 13.42];
