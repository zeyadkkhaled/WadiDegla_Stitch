#!/usr/bin/env python3
"""Bake the Windows HDR->SDR look (libplacebo, tonemapping=bt.2390) into 3D LUTs.

Run on a machine whose ffmpeg has a working libplacebo (Vulkan GPU):
    python scripts/make-hdr-lut.py
Writes core-ext/assets/tonemap_{hlg,pq}_p<peak>.bin: 33^3 RGB entries,
little-endian u16, red fastest (.cube order). Input = BT.2020 R'G'B' (HLG or PQ
code values, full 0..1), output = BT.709 R'G'B' (gamma, full 0..1). The macOS
route (media.rs, `lut3d`) turns them into a .cube file at run time.
"""
import os, subprocess, sys, tempfile
import numpy as np

N = 33
PER_ROW = 256  # patches per row, 2x2 px each
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PLACEBO = ("libplacebo=tonemapping=bt.2390:colorspace=bt709:color_primaries=bt709:"
           "color_trc=bt709:range=pc:format=gbrp16le:contrast_recovery=0")


def bake(trc: str, out_name: str, peak: float = 1.0, out_dir: str = "") -> None:
    g = np.linspace(0.0, 1.0, N)
    b, gg, r = np.meshgrid(g, g, g, indexing="ij")  # red fastest
    rgb = np.stack([r.ravel(), gg.ravel(), b.ravel()], axis=1)
    # libplacebo detects the frame peak: clip the grid so it sees `peak`.
    rgb = np.minimum(rgb, peak)
    rows = -(-len(rgb) // PER_ROW)
    pad = np.zeros((rows * PER_ROW, 3))
    pad[: len(rgb)] = rgb
    img = pad.reshape(rows, PER_ROW, 3).repeat(2, 0).repeat(2, 1)
    h, w = img.shape[:2]
    with tempfile.TemporaryDirectory() as td:
        src = os.path.join(td, "grid.raw")
        dst = os.path.join(td, "out.raw")
        (img * 65535 + 0.5).astype("<u2").tofile(src)
        vf = (f"scale=out_color_matrix=bt2020:out_range=tv:flags=accurate_rnd+full_chroma_int+bitexact,"
              f"format=yuv444p12le,setparams=color_primaries=bt2020:color_trc={trc}:colorspace=bt2020nc:range=tv,"
              f"{PLACEBO}")
        subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-init_hw_device", "vulkan",
                        "-f", "rawvideo", "-pix_fmt", "rgb48le", "-s", f"{w}x{h}", "-framerate", "30",
                        "-stream_loop", "29", "-i", src, "-frames:v", "30", "-vf", vf,
                        "-f", "rawvideo", "-pix_fmt", "rgb48le", dst], check=True)
        frames = np.fromfile(dst, "<u2").reshape(-1, h, w, 3)
    last = frames[-1].astype(np.float64)
    # Average each 2x2 patch.
    patches = last.reshape(rows, 2, PER_ROW, 2, 3).mean(axis=(1, 3)).reshape(-1, 3)[: N ** 3]
    out = os.path.join(out_dir or os.path.join(ROOT, "core-ext", "assets"), out_name)
    os.makedirs(os.path.dirname(out), exist_ok=True)
    np.clip(np.round(patches), 0, 65535).astype("<u2").tofile(out)
    print(out, "white ->", patches[-1] / 65535, "mid grey ->", patches[(N ** 3) // 2] / 65535)


# libplacebo's dynamic peak detection follows the frame's ~99.995th percentile
# of max(R',G',B'). Clipping the grid at P makes it detect P, so each file is
# the Windows look for content whose peak is P; the app measures the clip's peak
# and blends the two nearest files.
PEAKS = {"hlg": ("arib-std-b67", [0.5, 0.6, 0.7, 0.8, 0.9, 1.0]),
         "pq": ("smpte2084", [0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0])}

if __name__ == "__main__":
    for name, (trc, peaks) in PEAKS.items():
        for p in peaks:
            bake(trc, f"tonemap_{name}_p{round(p * 100)}.bin", p)
    sys.exit(0)
