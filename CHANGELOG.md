# Changelog

Release notes shown in the app's "What's new" dialog come from the matching
section below (`## 0.1.1`, ...).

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
