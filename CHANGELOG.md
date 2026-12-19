# Changelog

Release notes shown in the app's "What's new" dialog come from the matching
section below (`## 0.1.1`, ...).

## 0.4.1-beta.1

- **Lenses are automatic again, as in the earlier betas:** each camera uses the phone model from the video file,
  or the iPhone 13 1x main lens when the file has none. The app no longer guesses a lens from calibration
  results. A lens only changes when you pick one with Change, and only a picked lens is saved for the venue.
- **Venues fixed automatically:** a venue that saved a guessed lens (for example "Samsung Galaxy S23 Ultra") is
  set back to automatic and calibrated again the next time you open it. Lenses you picked are kept.
- **Picking a lens during calibration** now stops that calibration and starts again with your lens.
- **Move around while preparing:** you can open Sync (or any ready step) while preparing runs; the job keeps
  going and its progress shows on every page.
- **One steady time left:** a single "about X left" with the current step's name. It counts down smoothly and
  only goes up when a slower step starts, with one line saying why.

## 0.4.0-beta.1

- **Fix sync by hand:** in the Sync step, "Fix sync by hand" shows both videos side by side, each with its own
  scrubber, frame buttons, arrow keys and a small sound waveform. Pause both on the same moment (a clap, the
  kick-off whistle) and click "These are the same moment". It opens by itself when the sound match is weak.
- **Notifications:** a notification with a sound when preparing or exporting finishes or fails (and calibration,
  if it took longer than 30 s). The taskbar button flashes / the Dock icon bounces; clicking the notification
  brings the app forward on that match. Turn it off in Settings. On a Mac the app asks for permission first.
- **Clear progress while preparing:** the steps in plain words with time left for each, plus one line on why
  converting is needed and tips to make it faster next time.
- **Phone and lens picker:** each camera's phone is shown clearly in Venue; pick Brand, Model and Lens (or
  search), with recently used phones at the top. Changing it calibrates again automatically.
- **Previews start on a steady part** of the video, skipping camera bumps; you can move the start by hand.

## 0.3.9-beta.3

- **Mac (Apple chip): Core ML now really runs Broadcast's AI.** In beta.1 Core ML started but the last step of
  the AI model (picking the final detections) gave wrong results on the Neural Engine, so the app fell back to
  the processor. The model now runs in two parts: Core ML does the heavy part, the processor does the small last
  step. The first Broadcast export after updating is slower while macOS prepares the model (cached afterwards).
- **macOS 14.4 (Sonoma) or newer is recommended** for the best AI speed on Apple-chip Macs; older versions work
  but may be slower.
- Still automatic: if Core ML can't be used, Broadcast uses the processor and says so. Windows is unchanged.

## 0.3.9-beta.1

- **Mac (Apple chip): Broadcast's AI now runs on Apple's Core ML** (Neural Engine / GPU) instead of only the
  processor, so Broadcast exports should be much faster on M-chip Macs. The **first** Broadcast export after
  installing is slower while macOS prepares the AI model; it is cached, so later exports start right away.
- If Core ML can't start or its results don't match, the app automatically uses the processor and says so:
  "AI acceleration isn't available on this Mac, so Broadcast uses the processor (slower)". Macs never mention a
  "graphics card" any more. Windows is unchanged.

## 0.3.8

- **Windows: HDR video no longer turns green/magenta on some graphics cards (e.g. Intel Arc).** Each colour
  conversion is now checked by its result when the app starts, and every prepared video is checked again; if
  the colours are off, the video is prepared again automatically with the next method. Existing matches: open
  the match and click **Re-prepare videos**.
- **Mac: "Read-only file system" when updating.** The app now offers to move itself to Applications so updates
  can install.
- Clear warning when the two videos may not be from the same match or half; the manual sync check can't be
  missed when the sound match is weak; a note when a file looks like a compressed copy.
- Update check retries once and says "Couldn't check for updates (no internet?)" instead of failing silently.
- Every build shows its real version (About, Settings, diagnostics, log).

## 0.3.7

- **Mac: fixed "Filter not found (zscale)" when adding iPhone HDR videos.** HDR footage is now converted with the
  same look as on Windows (BT.2390 tone-mapping, BT.709 output) on Apple-chip and Intel Macs.
- If a computer can't convert HDR at all, the app now says so clearly instead of showing an FFmpeg error.

## 0.3.3

- **No more dark wedges at the seam.** Every empty area is now filled, in the preview and in the export,
  including the top and bottom of the seam with Fit pitch + Panini.
- **Lens check for close calls.** When the left and right phones' lens guesses are close, the app tests the best
  three again on more frames, and Venue says "Lens uncertain, check it". If your venue was set up before 0.3.3,
  run the venue calibration again once.
- **Match clock counts recording time by default.** It shows the time since the first phone started recording;
  "Kick-off = 00:00" and "At this frame the clock reads..." are still there.

## 0.3.2

- **Mac app fixed: Mac users must download it again once.** Versions 0.1.0 - 0.3.1 closed straight away on every
  Mac and can't update themselves - download 0.3.2 by hand and drag it over the old app.
- **Projection choices fixed: Flat (cropped), Curved and Panini, each with tips.** They now work in every framing
  mode, the preview updates straight away, and a short alert appears only when the chosen look cuts off or bends
  the pitch noticeably.
- **The guided tour now waits for the preview.**
- **Simpler download links**: the same three links always give the newest version.

Technical notes: the Mac start-up crash was the hardened runtime on an ad-hoc signed app (library validation
refused the bundled FFmpeg libraries); the app is now signed inside-out without it, and every build is launched
on macOS (Apple chip and Intel) and Windows before it can be published. Panini is unchanged from 0.3.1.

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
