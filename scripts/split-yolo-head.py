#!/usr/bin/env python3
"""Split reco's end-to-end YOLO model into a backbone and its post-processing head.

On Apple-chip Macs Core ML runs the head's integer index maths (TopK -> Div/Mod ->
Gather) in 16-bit precision on the Neural Engine / GPU; indices up to ~2.7 M don't
fit, so GatherElements fails ("Out of range value in index tensor"). The app runs
<stem>.backbone.onnx with Core ML and <stem>.head.onnx on the CPU (engine patch 11).

    split-yolo-head.py <model.onnx>   -> <stem>.backbone.onnx, <stem>.head.onnx (same folder)

Needs `pip install onnx`. Verifies that backbone -> head gives exactly the
original output on a random input when onnxruntime is installed.
"""
import os
import sys

import onnx
from onnx import helper, utils

CUT = "/model.23/Transpose_output_0"  # [1, N, 4 + classes], the only tensor entering the head


def main():
    src = sys.argv[1]
    stem = src[: -len(".onnx")]
    m = onnx.load(src)
    g = m.graph
    names = {o for n in g.node for o in n.output}
    if CUT not in names:
        sys.exit(f"cut tensor {CUT} not in {src}: model layout changed, update scripts/split-yolo-head.py")
    inp = g.input[0].name
    out = g.output[0].name
    bb, hd = stem + ".backbone.onnx", stem + ".head.onnx"
    utils.extract_model(src, bb, [inp], [CUT])
    utils.extract_model(src, hd, [CUT], [out])
    # Keep the model's metadata (class names) on the backbone, which reco reads labels from.
    for p in (bb, hd):
        x = onnx.load(p)
        del x.metadata_props[:]
        x.metadata_props.extend(m.metadata_props)
        onnx.save(x, p)
    print(f"wrote {bb} ({os.path.getsize(bb)} bytes) and {hd} ({os.path.getsize(hd)} bytes)")
    try:
        import numpy as np
        import onnxruntime as ort
    except ImportError:
        print("onnxruntime not installed; skipped the equivalence check")
        return
    size = [d.dim_value for d in g.input[0].type.tensor_type.shape.dim]
    x = np.random.default_rng(0).random(size, dtype=np.float32)
    full = ort.InferenceSession(src, providers=["CPUExecutionProvider"]).run(None, {inp: x})[0]
    feat = ort.InferenceSession(bb, providers=["CPUExecutionProvider"]).run(None, {inp: x})[0]
    two = ort.InferenceSession(hd, providers=["CPUExecutionProvider"]).run(None, {CUT: feat})[0]
    if full.shape != two.shape or not np.allclose(full, two, atol=1e-4):
        sys.exit("backbone + head differ from the original model")
    print(f"backbone + head == original model (output {full.shape})")


if __name__ == "__main__":
    main()
