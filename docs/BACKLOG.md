# Backlog ("later")

- Wire reco's `CylindricalProjection` into the stitch renderer: a cylindrical full-pitch view would keep more of the corners than the perspective view (the "waist" at the seam limits vertical FOV to ~42°).
- Scale mismatched inputs inside the decoder (engine patch) instead of re-encoding, to save time and disk on 90-minute matches.
- Player-detection-based kick-off / whistle detection (YOLO on a 0.2 fps proxy) and whistle audio detection to refine the motion-based suggestion.
- Clock-drift correction (resample one side) if a pair ever shows drift above ~1 frame per half; measured 0.18 ms/min so far.
- "Virtual" joins (pass chained segments to reco) to avoid copying long split recordings.
- Broadcast: tiled / 640-px detection around the current camera window so the ball (class 32) is found more often; today it is seen in ~8 % of frames on the full match and never on the short pair.
- **Not planned: independent per-camera zoom.** Each camera could be scaled on its own, but players would change size as they cross the seam (and lines would kink there). v0.3 instead frames each end of the pitch on its own with an off-centre (lens-shift) window over one consistent projection, which solves the same problem without breaking the stitch geometry.
- Per-camera roll is applied as a rotation of each camera plane (`zRz` / `xRz` in the calibration layout); large values (> 2 deg) slowly misalign the seam - an automatic horizon levelling from the pitch lines would be nicer.
- Camera-drift tracking (re-solve the rig during a match): only if drift is ever confirmed. v0.3.3 found the seam gaps / kink came from the fill and the lens choice, not from drift.
- **Open (v0.3.3, released as is): framing issue reported by the user after testing the local v0.3.3 build.** Details come in the next round; fix it there.
