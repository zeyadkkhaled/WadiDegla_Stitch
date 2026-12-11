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
/// Run a command with a time limit (a hanging tool must not hang the check).
fn run_limited(
    cmd: &mut std::process::Command,
    secs: u64,
) -> std::io::Result<std::process::Output> {
    use std::process::Stdio;
    let child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let id = child.id();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    match rx.recv_timeout(std::time::Duration::from_secs(secs)) {
        Ok(r) => r,
        Err(_) => {
            #[cfg(unix)]
            let _ = std::process::Command::new("kill")
                .args(["-9", &id.to_string()])
                .status();
            #[cfg(windows)]
            let _ = std::process::Command::new("taskkill")
                .args(["/F", "/PID", &id.to_string()])
                .status();
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("no answer within {secs} s"),
            ))
        }
    }
}

/// Add a line to the report and print it at once (CI sees how far a hanging
/// start got).
macro_rules! say {
    ($r:expr, $($a:tt)*) => {{
        let line = format!($($a)*);
        println!("{line}");
        use std::io::Write as _;
        let _ = std::io::stdout().flush();
        $r.push_str(&line);
        $r.push_str("\n");
    }};
}

pub fn run(exe: &Path, version: &str, require_gpu: bool) -> (bool, String) {
    let mut r = String::new();
    let mut ok = true;
    say!(r, "Panorama Studio {version} self-check");
    say!(r, "os: {} {}", std::env::consts::OS, std::env::consts::ARCH);
    say!(r, "exe: {}", exe.display());
    let dirs = resource_dirs(exe);
    let find = |name: &str| dirs.iter().map(|d| d.join(name)).find(|p| p.is_file());

    // 1. FFmpeg libraries: linked into this binary, so getting here means dyld
    //    / Windows loaded them. Initialise them too.
    crate::reco_io::init();
    say!(r, "ffmpeg libraries: loaded");

    println!("... checking the ffmpeg tools");
    // 2. Bundled ffmpeg / ffprobe tools.
    let exe_name = |n: &str| {
        if cfg!(windows) {
            format!("{n}.exe")
        } else {
            n.to_string()
        }
    };
    match find(&exe_name("ffmpeg")) {
        Some(p) => {
            // SAFETY: single-threaded at this point.
            unsafe { std::env::set_var("PANO_FFMPEG_DIR", p.parent().unwrap_or(Path::new("."))) };
            for tool in ["ffmpeg", "ffprobe"] {
                match run_limited(crate::media::command(tool).arg("-version"), 30) {
                    Ok(o) if o.status.success() => {
                        let first = String::from_utf8_lossy(&o.stdout)
                            .lines()
                            .next()
                            .unwrap_or("")
                            .to_string();
                        say!(r, "{tool}: {first}");
                    }
                    Ok(o) => {
                        ok = false;
                        say!(
                            r,
                            "{tool}: FAILED (exit {:?}) {}",
                            o.status.code(),
                            String::from_utf8_lossy(&o.stderr).trim()
                        );
                    }
                    Err(e) => {
                        ok = false;
                        say!(r, "{tool}: FAILED to start: {e}");
                    }
                }
            }
        }
        None => {
            ok = false;
            say!(r, "ffmpeg tool: NOT FOUND next to the app");
        }
    }

    println!("... checking the HDR tone-map route");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(crate::media::tonemap_route());
    });
    match rx.recv_timeout(std::time::Duration::from_secs(180)) {
        Ok(Some(t)) => say!(
            r,
            "hdr tone-map: {} [{}]",
            t.name(),
            crate::tonemap_check::validated().summary()
        ),
        Ok(None) => {
            ok = false;
            say!(
                r,
                "hdr tone-map: FAILED (no route works: libplacebo, lut3d, zscale)"
            );
        }
        Err(_) => {
            ok = false;
            say!(r, "hdr tone-map: FAILED (no answer within 180 s)");
        }
    }

    println!("... checking ONNX Runtime");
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
                say!(r, "onnx runtime: FAILED ({})", d.provider_errors.join("; "));
            } else {
                say!(
                    r,
                    "onnx runtime: {} providers {:?}",
                    lib.display(),
                    d.providers
                );
            }
        }
        (None, Some(_)) if cfg!(all(target_os = "macos", target_arch = "x86_64")) => {
            // Microsoft ships no ONNX Runtime for Intel Macs (known since 0.2).
            say!(
                r,
                "onnx runtime: not included in Intel Mac builds (Broadcast view unavailable)"
            );
        }
        (lib, model) => {
            ok = false;
            say!(
                r,
                "onnx runtime: MISSING (library {:?}, model {:?})",
                lib.is_some(),
                model.is_some()
            );
        }
    }

    println!("... checking the graphics adapter");
    // 4. Graphics adapter (wgpu: Metal / DX12 / Vulkan).
    // In a thread with a time limit: on a virtual machine without a GPU the
    // driver can hang instead of failing.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(
            crate::reco_core::gpu::GpuContext::new_blocking()
                .map(|g| g.gpu_name().to_string())
                .map_err(|e| e.to_string()),
        );
    });
    let gpu = rx
        .recv_timeout(std::time::Duration::from_secs(30))
        .unwrap_or_else(|_| Err("no answer within 30 s".to_string()));
    match gpu {
        Ok(g) => {
            say!(r, "gpu: {g}");
        }
        Err(e) => {
            say!(
                r,
                "gpu: {} ({e})",
                if require_gpu {
                    "FAILED"
                } else {
                    "not available here"
                }
            );
            if require_gpu {
                ok = false;
            }
        }
    }
    say!(r, "result: {}", if ok { "OK" } else { "FAILED" });
    (ok, r)
}
