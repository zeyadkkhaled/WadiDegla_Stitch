//! Headless start-up check (`panorama-studio --self-check`), run by CI on the
//! packaged app: proves that the bundled FFmpeg libraries and tools, ONNX
//! Runtime and the graphics adapter load on a clean machine.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Folders where the packaged app keeps its resources, relative to the exe.
pub fn resource_dirs(exe: &Path) -> Vec<PathBuf> {
    let d = exe.parent().unwrap_or(Path::new("."));
    vec![
        d.to_path_buf(),
        d.join("resources"),
        d.join("..").join("Resources"),
        d.join("..").join("Resources").join("resources"),
    ]
}

/// Run the checks. Returns (ok, report). The GPU is reported but only
/// required when `require_gpu` is set (CI's macOS VMs have no Metal GPU).
pub fn run(exe: &Path, version: &str, require_gpu: bool) -> (bool, String) {
    let mut r = String::new();
    let mut ok = true;
    let _ = writeln!(r, "Panorama Studio {version} self-check");
    let _ = writeln!(r, "os: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    let _ = writeln!(r, "exe: {}", exe.display());
    let dirs = resource_dirs(exe);
    let find = |name: &str| dirs.iter().map(|d| d.join(name)).find(|p| p.is_file());

    // 1. FFmpeg libraries: linked into this binary, so getting here means dyld
    //    / Windows loaded them. Initialise them too.
    crate::reco_io::init();
    let _ = writeln!(r, "ffmpeg libraries: loaded");

    // 2. Bundled ffmpeg / ffprobe tools.
    let exe_name = |n: &str| if cfg!(windows) { format!("{n}.exe") } else { n.to_string() };
    match find(&exe_name("ffmpeg")) {
        Some(p) => {
            // SAFETY: single-threaded at this point.
            unsafe { std::env::set_var("PANO_FFMPEG_DIR", p.parent().unwrap_or(Path::new("."))) };
            for tool in ["ffmpeg", "ffprobe"] {
                match crate::media::command(tool).arg("-version").output() {
                    Ok(o) if o.status.success() => {
                        let first = String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("").to_string();
                        let _ = writeln!(r, "{tool}: {first}");
                    }
                    Ok(o) => {
                        ok = false;
                        let _ = writeln!(r, "{tool}: FAILED (exit {:?}) {}", o.status.code(), String::from_utf8_lossy(&o.stderr).trim());
                    }
                    Err(e) => {
                        ok = false;
                        let _ = writeln!(r, "{tool}: FAILED to start: {e}");
                    }
                }
            }
        }
        None => {
            ok = false;
            let _ = writeln!(r, "ffmpeg tool: NOT FOUND next to the app");
        }
    }

    // 3. ONNX Runtime + AI model (Broadcast view).
    let ort_name = if cfg!(windows) {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    };
    match (find(ort_name), find("yolo26n.onnx")) {
        (Some(lib), Some(model)) => {
            // SAFETY: single-threaded at this point.
            unsafe { std::env::set_var("ORT_DYLIB_PATH", &lib) };
            let d = crate::broadcast::ai_diagnostics(&model);
            if d.providers.is_empty() {
                ok = false;
                let _ = writeln!(r, "onnx runtime: FAILED ({})", d.provider_errors.join("; "));
            } else {
                let _ = writeln!(r, "onnx runtime: {} providers {:?}", lib.display(), d.providers);
            }
        }
        (lib, model) => {
            ok = false;
            let _ = writeln!(r, "onnx runtime: MISSING (library {:?}, model {:?})", lib.is_some(), model.is_some());
        }
    }

    // 4. Graphics adapter (wgpu: Metal / DX12 / Vulkan).
    // In a thread with a time limit: on a virtual machine without a GPU the
    // driver can hang instead of failing.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(crate::reco_core::gpu::GpuContext::new_blocking().map(|g| g.gpu_name().to_string()).map_err(|e| e.to_string()));
    });
    let gpu = rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap_or_else(|_| Err("no answer within 30 s".to_string()));
    match gpu {
        Ok(g) => {
            let _ = writeln!(r, "gpu: {g}");
        }
        Err(e) => {
            let _ = writeln!(r, "gpu: {} ({e})", if require_gpu { "FAILED" } else { "not available here" });
            if require_gpu {
                ok = false;
            }
        }
    }
    let _ = writeln!(r, "result: {}", if ok { "OK" } else { "FAILED" });
    (ok, r)
}
