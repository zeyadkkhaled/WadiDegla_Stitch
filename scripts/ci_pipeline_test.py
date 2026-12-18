#!/usr/bin/env python3
"""Real-job pipeline test on synthetic footage (no match footage: the repo is public).

    python scripts/ci_pipeline_test.py --pano <pano> --work <dir> [--model yolo26n.onnx]
        [--broadcast run|skip] [--reference ci/hdr-reference.png] [--enforce-color]

Uses the ffmpeg in PANO_FFMPEG_DIR (the bundled one in CI), else PATH.
Pairs: HDR (HLG/BT.2020 10-bit HEVC), SDR, mixed size/fps. Each: pano prepare ->
sync -> calibrate -> 2 s full-pitch export, output must be SDR BT.709.
Also: required filters/encoders exist, encoders run, Broadcast export (or a clear
skip), HDR colour vs the Windows libplacebo reference frame.
Exit 1 on any failure.
"""
import argparse, json, os, re, shutil, subprocess, sys
import numpy as np

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
EXE = ".exe" if os.name == "nt" else ""
FAIL = []

# Filters / encoders the app uses (grep of core-ext + app/src-tauri). Tone-map
# filters (libplacebo / zscale / tonemap / lut3d) are alternatives: the app
# test-runs them at start-up and needs one; lut3d is required on macOS.
FILTERS = ["scale", "crop", "fps", "format", "setsar", "setparams", "pad", "testsrc2", "color", "concat"]
ENCODERS = ["aac", "libx264", "libx265"]
MAC_ENCODERS = ["h264_videotoolbox", "hevc_videotoolbox"]


def tool(name):
    d = os.environ.get("PANO_FFMPEG_DIR")
    if d and os.path.isfile(os.path.join(d, name + EXE)):
        return os.path.join(d, name + EXE)
    return shutil.which(name) or name


FF, FP = tool("ffmpeg"), tool("ffprobe")


def check(ok, what):
    print(("  ok   " if ok else "  FAIL ") + what, flush=True)
    if not ok:
        FAIL.append(what)
    return ok


def run(cmd, timeout=None, **kw):
    try:
        r = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, **kw)
    except subprocess.TimeoutExpired:
        print(f"    $ {' '.join(map(str, cmd))[:200]}\n    timed out after {timeout} s")
        return subprocess.CompletedProcess(cmd, 124, "", "timeout")
    if r.returncode != 0:
        tail = "\n".join((r.stderr or r.stdout).strip().splitlines()[-6:])
        print(f"    $ {' '.join(map(str, cmd))[:200]}\n    {tail}")
    return r


def ff_list(kind):
    out = run([FF, "-hide_banner", f"-{kind}"]).stdout
    names = set()
    for line in out.splitlines():
        p = line.split()
        if len(p) >= 2 and re.fullmatch(r"[A-Z.|]{2,6}", p[0]):
            names.add(p[1])
    return names


def inventory():
    print("== FFmpeg filters / encoders the app uses")
    print("  ffmpeg:", run([FF, "-hide_banner", "-version"]).stdout.splitlines()[0])
    filters, encoders = ff_list("filters"), ff_list("encoders")
    # Cross-check the list against the code so a new filter cannot slip in unlisted.
    src = ""
    for d in ["core-ext/src", "app/src-tauri/src"]:
        for dp, _, fs in os.walk(os.path.join(ROOT, d)):
            for f in fs:
                if f.endswith(".rs"):
                    src += open(os.path.join(dp, f), encoding="utf-8").read()
    for f in FILTERS + ENCODERS:
        if f not in ("concat", "color"):
            check(re.search(rf"\b{f}\b", src) is not None, f"{f} is referenced in the code")
    for f in FILTERS:
        check(f in filters, f"filter {f}")
    for e in ENCODERS + (MAC_ENCODERS if sys.platform == "darwin" else []):
        check(e in encoders, f"encoder {e}")
    tm = [f for f in ["libplacebo", "zscale", "lut3d"] if f in filters]
    print("  tone-map filters present:", ", ".join(tm) or "none")
    if sys.platform == "darwin":
        check("lut3d" in filters, "filter lut3d (macOS tone-map route)")


def encoders_run():
    print("== encoders actually run")
    def works(e):
        return run([FF, "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                    "testsrc2=size=1280x720:rate=30:duration=0.5", "-c:v", e, "-f", "null", "-"]).returncode == 0
    check(works("libx264"), "software fallback libx264")
    check(works("libx265"), "software fallback libx265")
    if sys.platform == "darwin":
        hw = {e: works(e) for e in MAC_ENCODERS}
        for e, ok in hw.items():
            # GitHub's macOS VMs may have no hardware encoder: the app then falls back to software.
            print(f"  {'ok  ' if ok else 'warn'} hardware {e}: {'works' if ok else 'not available on this machine (app uses software)'}")


def gen_pair(kind, d):
    """Left/right views of one moving wide scene, right starts 0.2 s later."""
    os.makedirs(d, exist_ok=True)
    scene = "testsrc2=size=2400x720:rate=30"
    audio = "anoisesrc=d=8:c=pink:r=48000:seed=42:a=0.3"
    out = []
    for side, x, ss in (("left", 0, "0"), ("right", 1040, "0.2")):
        w, fps = 1360, 30
        vf = f"crop={w}:720:{x}:0"
        if kind == "mixed" and side == "right":
            vf += ",scale=1088:576,fps=25"
        if kind == "hdr":
            # Pitch-like levels (green, mid-tones, some highlights), not a test card at full blast.
            vf += ",eq=brightness=-0.1:saturation=0.6,colorchannelmixer=rr=0.75:gg=0.95:bb=0.65,format=yuv420p10le"
            enc = ["-c:v", "libx265", "-tag:v", "hvc1", "-x265-params",
                   "log-level=error:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:range=limited",
                   "-color_primaries", "bt2020", "-color_trc", "arib-std-b67", "-colorspace", "bt2020nc", "-color_range", "tv"]
        else:
            vf += ",format=yuv420p"
            enc = ["-c:v", "libx264", "-preset", "veryfast", "-color_primaries", "bt709", "-color_trc", "bt709",
                   "-colorspace", "bt709", "-color_range", "tv"]
        p = os.path.join(d, f"{side}.mp4")
        r = run([FF, "-hide_banner", "-loglevel", "error", "-y", "-ss", ss, "-f", "lavfi", "-i", scene,
                 "-ss", ss, "-f", "lavfi", "-i", audio, "-t", "6", "-vf", vf, *enc, "-c:a", "aac", "-shortest", p])
        if not check(r.returncode == 0, f"{kind}: make synthetic {side} clip"):
            return None
        out.append(p)
    return out


def probe(p):
    r = run([FP, "-v", "error", "-select_streams", "v:0", "-show_entries",
             "stream=pix_fmt,color_transfer,color_primaries,color_space,width,height,nb_frames:format=duration", "-of", "json", p])
    j = json.loads(r.stdout or "{}")
    s = (j.get("streams") or [{}])[0]
    s["duration"] = float(j.get("format", {}).get("duration", 0))
    s["frames"] = int(s.get("nb_frames") or 0) if str(s.get("nb_frames", "")).isdigit() else 0
    return s


def is_sdr709(s):
    return (s.get("pix_fmt") == "yuv420p" and s.get("color_transfer") == "bt709"
            and s.get("color_primaries") == "bt709")


def pair_src(d, side):
    return os.path.join(d, "src", f"{side}.mp4")


def coreml_checks(pano, model, video, cmd, bo):
    """Apple-chip build: Core ML is the AI provider, gives the same detections as the
    CPU on the clip's frames, and the 2 s Broadcast clip matches a CPU-only render."""
    print("== Core ML (Apple chip)")
    imgs = [os.path.join(os.environ.get("RUNNER_TEMP", ""), "ai-test", f) for f in ("bus.jpg", "zidane.jpg")]
    imgs = [p for p in imgs if os.path.isfile(p)]
    cmd_ai = [pano, "ai-check", "--model", model, "--video", video, "--frames", "4"]
    for p in imgs:
        cmd_ai += ["--video", p]
    if imgs:
        cmd_ai += ["--min-detections", "3"]  # real people / a bus: a meaningful comparison
    r = run(cmd_ai, timeout=900)
    out = r.stdout or ""
    for l in out.splitlines():
        if l.startswith(("providers", "provider errors", "ai runs on", "accelerated vs CPU")) or "split model" in l:
            print("   ", l)
    check('providers: ["CoreML", "CPU"]' in out, "Core ML is an AI provider (passed its check vs the CPU)")
    check(r.returncode == 0 and "MATCH" in out,
          "Core ML (split: backbone on Core ML, head on CPU) detections match the CPU" + (" on test photos with people" if imgs else ""))
    # Broadcast clip with Core ML (already rendered: bo) vs on the CPU only.
    import time
    bc = bo.replace(".mp4", "-cpu.mp4")
    env = dict(os.environ, RECO_DISABLE_COREML="1")
    t0 = time.time()
    rc = run([bc if x == bo else x for x in cmd], timeout=900, env=env)
    t_cpu = time.time() - t0
    if not check(rc.returncode == 0, "2 s Broadcast export on the CPU only (RECO_DISABLE_COREML)"):
        return
    diffs = []
    for t in (0.3, 1.0, 1.7):
        a, b = frame_rgb(bo, t), frame_rgb(bc, t)
        if a.shape == b.shape and a.size:
            diffs.append(np.abs(a - b).mean() * 255)
    worst = max(diffs) if diffs else 999
    print(f"    Broadcast picture Core ML vs CPU: mean abs diff {', '.join(f'{d:.2f}' for d in diffs)} (0-255)")
    check(worst < 3.0, "Broadcast clip with Core ML looks the same as on the CPU (mean diff < 3/255)")
    n = probe(bc).get("frames") or 0
    return t_cpu, n


def job(pano, kind, d, model, broadcast, expect_coreml=False):
    print(f"== {kind} pair")
    pair = gen_pair(kind, os.path.join(d, "src"))
    if not pair:
        return None
    work = os.path.join(d, "work")
    r = run([pano, "prepare", "--left", pair[0], "--right", pair[1], "--work", work])
    if not check(r.returncode == 0, f"{kind}: prepare"):
        return None
    prep = json.loads(r.stdout)
    for n in prep.get("notes", []):
        print("    note:", n)
    lp, rp = prep["left"]["path"], prep["right"]["path"]
    for p in (lp, rp):
        s = probe(p)
        if kind == "hdr":
            check(is_sdr709(s), f"{kind}: prepared {os.path.basename(p)} is SDR BT.709 ({s.get('color_transfer')})")
    if kind == "mixed":
        a, b = probe(lp), probe(rp)
        check((a["width"], a["height"]) == (b["width"], b["height"]), f"{kind}: both sides converted to one size")
    r = run([pano, "sync", lp, rp])
    check(r.returncode == 0, f"{kind}: sync")
    cal = os.path.join(d, "cal.json")
    r = run([pano, "calibrate", lp, rp, "-o", cal])
    if not check(r.returncode == 0 and os.path.isfile(cal), f"{kind}: calibrate"):
        return lp
    view = os.path.join(d, "view.json")
    r = run([pano, "solve-view", cal, "--width", "1920", "--height", "540", "--video", lp, "-o", view])
    if not check(r.returncode == 0 and os.path.isfile(view), f"{kind}: solve full-pitch view"):
        return lp
    out = os.path.join(d, "full.mp4")
    r = run([pano, "export", lp, rp, cal, "--mode", "full", "--view", view, "--width", "1920", "--height", "540",
             "--segment", "0-2", "-o", out])
    if check(r.returncode == 0 and os.path.isfile(out), f"{kind}: 2 s full-pitch export"):
        s = probe(out)
        check(is_sdr709(s), f"{kind}: export is SDR BT.709 ({s.get('pix_fmt')}, {s.get('color_transfer')}/{s.get('color_primaries')})")
        check(1.5 <= s["duration"] <= 2.6, f"{kind}: export lasts ~2 s ({s['duration']:.2f} s)")
    if kind == "sdr" and broadcast != "none":
        bo = os.path.join(d, "broadcast.mp4")
        cmd = [pano, "export", lp, rp, cal, "--mode", "broadcast", "--view", view, "--width", "1280", "--height", "720",
               "--segment", "0-2", "-o", bo]
        if model:
            cmd += ["--model", model]
        import time
        t0 = time.time()
        r = run(cmd, timeout=600)
        t_bc = time.time() - t0
        if broadcast == "run":
            check(r.returncode == 0 and is_sdr709(probe(bo)), "sdr: 2 s Broadcast export")
            n = probe(bo).get("frames") or 0
            print(f"    Broadcast 2 s: {t_bc:.1f} s wall" + (f", {n / t_bc:.1f} fps (whole export incl. start-up)" if n else ""))
            if expect_coreml and r.returncode == 0 and model:
                res = coreml_checks(pano, model, pair_src(d, "left"), cmd, bo)
                if res:
                    t_cpu, nc = res
                    print(f"    CPU-only 2 s Broadcast: {t_cpu:.1f} s wall" + (f", {nc / t_cpu:.1f} fps" if nc else ""))
        elif broadcast == "try":
            # GitHub's Windows runners have no GPU: the AI camera may be too slow there.
            ok = r.returncode == 0
            print(f"  {'ok  ' if ok else 'warn'} sdr: 2 s Broadcast export {'' if ok else '(no result in 10 min on this GPU-less runner)'}")
        else:
            msg = (r.stderr + r.stdout).lower()
            check(r.returncode != 0 and ("onnx" in msg or "broadcast" in msg),
                  "sdr: Broadcast export is refused with a clear message (no ONNX Runtime on Intel Macs)")
            print("    message:", (r.stderr or r.stdout).strip().splitlines()[-1][:160] if (r.stderr or r.stdout).strip() else "")
    return lp


def frame_rgb(p, t=1.0, w=480):
    r = subprocess.run([FF, "-hide_banner", "-loglevel", "error", "-ss", str(t), "-i", p, "-frames:v", "1", "-vf",
                        f"scale={w}:-2:in_color_matrix=bt709:in_range=tv:flags=area,format=rgb24", "-f", "rawvideo", "-"],
                       capture_output=True)
    h = len(r.stdout) // (w * 3)
    return np.frombuffer(r.stdout, np.uint8)[: h * w * 3].reshape(h, w, 3).astype(np.float64) / 255


def read_png(p):
    r = subprocess.run([FF, "-hide_banner", "-loglevel", "error", "-i", p, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
                       capture_output=True)
    w = int(json.loads(run([FP, "-v", "error", "-show_entries", "stream=width", "-of", "json", p]).stdout)["streams"][0]["width"])
    return np.frombuffer(r.stdout, np.uint8).reshape(-1, w, 3).astype(np.float64) / 255


def lab(rgb):
    lin = np.where(rgb <= 0.04045, rgb / 12.92, ((rgb + 0.055) / 1.055) ** 2.4)
    m = np.array([[0.4124, 0.3576, 0.1805], [0.2126, 0.7152, 0.0722], [0.0193, 0.1192, 0.9505]])
    xyz = lin @ m.T / np.array([0.95047, 1.0, 1.08883])
    f = np.where(xyz > 0.008856, np.cbrt(xyz), 7.787 * xyz + 16 / 116)
    return np.stack([116 * f[..., 1] - 16, 500 * (f[..., 0] - f[..., 1]), 200 * (f[..., 1] - f[..., 2])], -1)


def compare(a, b):
    """Mean CIE76 dE, luma diff % and saturation diff % (b relative to a)."""
    h = min(len(a), len(b))
    a, b = a[:h], b[:h]
    de = np.linalg.norm(lab(a) - lab(b), axis=-1).mean()
    y = lambda x: (x @ np.array([0.2126, 0.7152, 0.0722])).mean()
    sat = lambda x: np.where(x.max(-1) > 0, (x.max(-1) - x.min(-1)) / np.maximum(x.max(-1), 1e-6), 0).mean()
    return de, (y(b) / y(a) - 1) * 100, (sat(b) / sat(a) - 1) * 100


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pano", required=True)
    ap.add_argument("--work", required=True)
    ap.add_argument("--model")
    ap.add_argument("--broadcast", choices=["run", "try", "skip", "none"], default="none")
    ap.add_argument("--reference", help="Windows libplacebo frame of the HDR pair (left, t=1 s)")
    ap.add_argument("--enforce-color", action="store_true", help="fail when outside dE 2 / luma 2 %% / sat 3 %%")
    ap.add_argument("--save-frame", help="write the HDR prepared frame here (to make the reference)")
    ap.add_argument("--only", choices=["hdr", "sdr", "mixed"], action="append")
    ap.add_argument("--expect-coreml", action="store_true", help="Apple-chip build: require Core ML for the AI")
    a = ap.parse_args()
    a.pano = os.path.abspath(a.pano)
    shutil.rmtree(a.work, ignore_errors=True)
    inventory()
    encoders_run()
    print("== HDR tone-map routes validated by output (reference look + green/magenta check)")
    tc = run([a.pano, "tonemap-check"], timeout=600)
    print("\n".join("  " + l for l in (tc.stdout or "").splitlines() if not l.startswith("\x1b")))
    check(tc.returncode == 0, "a tone-map route passes and corrupted frames are caught")
    hdr_prepared = None
    for kind in a.only or ["hdr", "sdr", "mixed"]:
        lp = job(a.pano, kind, os.path.join(a.work, kind), a.model, a.broadcast, a.expect_coreml)
        if kind == "hdr":
            hdr_prepared = lp
            # Re-prepare path: corrupt the chosen GPU route's output like the Intel Arc bug;
            # prepare must notice and redo it with the next route.
            pair = [os.path.join(a.work, kind, "src", f"{x}.mp4") for x in ("left", "right")]
            route = next((l.split()[-1] for l in (tc.stdout or "").splitlines() if l.startswith("chosen-id:")), "")
            if route and route != "lut3d" and all(os.path.isfile(x) for x in pair):
                env = dict(os.environ, PANO_TEST_CORRUPT_PREPARE=route)
                rr = run([a.pano, "prepare", "--left", pair[0], "--right", pair[1], "--work",
                          os.path.join(a.work, "hdr-corrupt")], env=env)
                check(rr.returncode == 0 and "prepared again" in (rr.stdout or ""),
                      f"hdr: corrupted {route} output detected and re-prepared")
    if hdr_prepared and (a.reference or a.save_frame):
        print("== HDR colour vs the Windows reference (libplacebo BT.2390)")
        mine = frame_rgb(hdr_prepared)
        if a.save_frame:
            subprocess.run([FF, "-hide_banner", "-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24",
                            "-s", f"{mine.shape[1]}x{mine.shape[0]}", "-i", "-", a.save_frame],
                           input=(mine * 255 + 0.5).astype(np.uint8).tobytes())
        if a.reference:
            de, dy, ds = compare(read_png(a.reference), mine)
            print(f"  dE {de:.2f}  luma {dy:+.2f} %  saturation {ds:+.2f} %")
            if a.enforce_color:
                check(de < 2.0, f"mean dE {de:.2f} < 2")
                check(abs(dy) <= 2.0, f"mean luma within 2 % ({dy:+.2f} %)")
                check(abs(ds) <= 3.0, f"saturation within 3 % ({ds:+.2f} %)")
    print("\n" + ("PASS" if not FAIL else f"FAILED ({len(FAIL)}): " + "; ".join(FAIL)))
    sys.exit(1 if FAIL else 0)


if __name__ == "__main__":
    main()
