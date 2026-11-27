# Backlog ("later")

- Wire reco's `CylindricalProjection` into the stitch renderer: a cylindrical full-pitch view would keep more of the corners than the perspective view (the "waist" at the seam limits vertical FOV to ~42°).
- Scale mismatched inputs inside the decoder (engine patch) instead of re-encoding, to save time and disk on 90-minute matches.
- Player-detection-based kick-off / whistle detection (YOLO on a 0.2 fps proxy) and whistle audio detection to refine the motion-based suggestion.
- Clock-drift correction (resample one side) if a pair ever shows drift above ~1 frame per half; measured 0.18 ms/min so far.
- "Virtual" joins (pass chained segments to reco) to avoid copying long split recordings.
- Broadcast: tiled / 640-px detection around the current camera window so the ball (class 32) is found more often; today it is seen in ~8 % of frames on the full match and never on the short pair.
