# Changelog

Release notes shown in the app's "What's new" dialog come from the matching
section below (`## 0.1.1`, ...).

## 0.3.1

- **New: a guided tour for first-time users.** It highlights one part of the screen at a time and explains it in a
  sentence or two. Restart it from **Help** in the sidebar (or Settings).
- Each step of a match (videos, sync, venue, framing, trim, export) shows its own short tips the first time you
  reach it. "Show the step tips again" in Help brings them back.

## 0.3.0

- **Frame each end of the pitch on its own.** The near side no longer has to zoom out to fit the far corner on the
  other side: Fit pitch now uses an off-centre frame, so both goals fit without the huge stretching.
- **New Panini projection** (default when it fits best): straight vertical lines and much less stretching at the
  ends. A comparison of Panini / Curved / Flat shows which fits your pitch best.
- **No more black areas** in any mode, Manual included: the sky continues smoothly above, a soft blur of the
  nearest picture fills the rest. Or choose blur, a solid colour, or crop to the pitch.
- **Manual framing on an overview** of the whole panorama: drag the left and right edges separately, move the
  picture up or down.
- **Phone and lens detected per camera**: read from the video when the phone wrote its model, otherwise found by
  testing likely lenses during calibration. Change it with one click.
- **Much better field-outline editor**: drag and add points anywhere, delete points, move the whole outline, undo /
  redo, zoom in, snap to the pitch edge. Editing the outline no longer needs a new calibration.
- **Per-camera fine-tuning**: horizon, exposure, colours, seam position and blend.
- **New Wadi Degla look**: the club crest and golden gazelle, crest colours, new Home screen, icons, light theme.

## 0.2.0

- **Whole pitch in the picture**: new curved view shows both goals and all corners (about 155 degrees instead of
  107); "Fit pitch" is the default, with an automatic pitch outline and a check step after calibration.
- **Better picture**: correct colours (no more washed-out look), iPhone HDR converted properly, the two phones'
  colours and brightness matched.
- **Broadcast (AI camera) works**: in 0.1 the AI was not included in the installed app, so the camera never moved.
  Now it follows play; choose what to follow and how fast the camera moves, and make a 30-second preview first.
- **4x smaller videos**: HEVC by default - a 45-minute half at standard quality is about 1.7 GB (was ~7 GB).
  More sizes, Draft / Standard / High / Archive, 25 / 30 fps, mute, several clips, predicted size and time.
- **Less disk use**: working files are deleted after export (and re-created if needed); Library shows space per
  match with a Clean up button.
- **Match clock**: optional TV-style clock and score in the video.
- **Recording tips** and friendly notes about your footage (HDR, different settings, 0.5x lens...).
- **New look**: Wadi Degla yellow and black, Home screen, light theme, keyboard shortcuts (space, arrow keys).

## 0.1.1

- Updates now come from the public download page, so automatic updates work from this version on.
  (Version 0.1.0 cannot update itself - install 0.1.1 once by hand.)
- Broadcast view: the AI camera no longer shows black areas below the halfway line.
- Field outline: quick clicks no longer lose points.
- Export progress: correct speed and time left; shows "finding the start point" while seeking.
- Smaller temporary files while preparing videos.

## 0.1.0

- First release: two phone recordings in, one full-pitch video out.
- Joins split recordings, fixes mismatched sizes / frame rates / rotation.
- Sound-based sync (works when phones were started minutes apart) with a manual nudge.
- iPhone 13 1x lens preset, searchable lens database, reusable venues, field outline.
- Full-pitch view with no empty areas (3840x1080 default), optional AI broadcast view.
- Suggested start / end / half-time, job queue with progress, notifications, library.
