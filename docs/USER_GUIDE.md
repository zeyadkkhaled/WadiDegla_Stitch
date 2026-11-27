# Panorama Studio - user guide (v0.3)

Two phones film the match: one sees the **left half** of the pitch, the other the **right half**.
Panorama Studio turns the two recordings into **one wide video of the whole pitch**, and optionally a
**Broadcast** video where an AI camera follows play. Everything runs on your computer; nothing is uploaded.

![Home](screenshots/v0.3/home.jpg)

**Home** has a big **New match** button, your recent matches, and how much disk space is free.

## Guided tour

The first time you open the app, a short tour highlights one part of the screen at a time (the rest is dimmed) and
explains it. **Next** (or → / Enter) moves on, **Back** (or ←) goes back, **Skip tour** (or Esc) stops it. Each step
of a match - Videos, Sync, Venue, Framing, Trim, Export - shows its own 3-5 tips the first time you reach it.
Everything can be shown again from **Help** in the sidebar: **Take the tour** and **Show the step tips again**
(also in Settings). Screenshots of every step: `docs/tour/`.

## Before the match: Recording tips

Open **Recording tips** (sidebar or Home). The short version: same settings on both phones (1080p 30 fps,
1x lens), HDR off, landscape, both phones see the centre circle, start them together and clap once, don't touch
them during the half. Printable one-pager: `docs/RECORDING_GUIDE.md`.

![Recording tips](screenshots/v0.3/tips.jpg)

## 1. Videos

**New match** → drop the left phone's file(s) on **Left camera** and the right phone's on **Right camera**
(or click *choose files*). Split recordings are joined in the right order. Fill in teams and date →
**Prepare videos**.

As soon as both sides are added the app tells you what it noticed (HDR, different settings, 0.5x lens, low
disk space...). Nothing to fix - it handles it - but it helps next time.

![Videos](screenshots/v0.3/videos.jpg)

Preparation runs in the background (about 15 minutes for a half with HDR iPhone footage). It converts the videos
to a common format when needed (HDR is converted properly to normal colours), lines them up by sound and looks
for kick-off and the final whistle.

## 2. Sync

Shows how far apart the phones were started and how sure the app is. Check a moment where a player crosses the
halfway line: they should appear at the same time on both pictures. If not, use **±1 / ±10 frames**.
**Looks right** continues.

![Sync](screenshots/v0.3/sync.jpg)

## 3. Venue and framing

![Venue](screenshots/v0.3/venue.jpg)

The first time at a pitch:

1. **Phones and lenses**: each camera is identified on its own - from the video file when the phone wrote its model
   ("iPhone 14 Pro, 1x (from file metadata)"), otherwise during Auto-calibrate by testing likely lenses ("best
   match iPhone 11, 1x (auto-detected, 95 % confidence)"). **Change** picks one by hand.
2. **Field outline**: **Find the pitch automatically**, then correct it: drag points, click **+** on an edge to add
   one, **Delete** removes the selected point, **Move** (or Alt + drag) moves the whole outline, **Ctrl+Z / Ctrl+Y**
   undo / redo, mouse wheel zooms, arrow keys nudge, **Snap** sticks points to the edge of the grass. After
   calibration, changes update the framing straight away.
3. **Auto-calibrate** (about 1-2 minutes, including the lens check).
4. **Framing - is the whole pitch visible?**
   - *Fit pitch* (default): the whole outline in the picture, each end of the pitch framed on its own (the near
     side doesn't zoom out for the far corner).
   - *No empty areas*: the widest picture without fill (may cut the ends).
   - *Manual*: an overview of the whole panorama with your outline (green) and the picture (yellow): drag the left
     and right handles to move each end, the top / bottom handle to move the picture; or use Pan / Tilt / Width.
   - **Projection**: *Panini* (usually best: verticals straight, little stretching), *Curved* (no stretching, lines
     bend), *Flat*. *Auto* picks the best; the strip shows all three fitted to your outline.
   - **Empty areas** (never black): *Smart* (sky continues above, soft blur elsewhere), *Blur*, *Solid colour*,
     *Crop to content*.
   - A warning appears when part of the pitch wasn't filmed (usually a near corner behind the railing).
   - **Advanced**: per camera horizon (roll), exposure, brightness, contrast, saturation, white balance; seam
     position and blend. **Reset to automatic** undoes all of it.
   Answer **Yes, looks right** or **No, adjust by hand**.

Next time at the same pitch, choose **Use a saved venue** and skip all of this.

In the preview: **Play** or **space** plays, **← / →** step one frame.

![Framing](screenshots/v0.3/framing.jpg)

## 4. Trim

The app suggests where play starts and ends. Drag the markers or **type the times** (e.g. `47:30` or
`1:02:15`). If one recording covers both halves, **Add half-time cut**. **Extra clips** adds moments to export as
well (goals, chances); in Export you choose one joined video or a file per clip.

![Trim](screenshots/v0.3/trim.jpg)

## 5. Export

![Export](screenshots/v0.3/export.jpg)

- **Full pitch**: 3840 x 1080 recommended; also 5120 x 1440, 2560 x 720, 1920 x 540, 16:9 TV sizes with bars, or a
  custom width.
- **Broadcast (AI camera)**: 1920 x 1080 recommended, 4K or 720p. **Follow**: Balanced / Ball / Players.
  **Camera speed**: Calm / Normal / Fast. **30-second broadcast preview** shows how it moves before you make the
  whole thing. If the AI can't use the graphics card you see a warning with the expected time.
- **Quality**: Draft (~1 GB per half), **Standard** (~1.7 GB, looks like the original), High (~3.4 GB), Archive
  (~9 GB). *Advanced* gives a slider.
- **Video format**: HEVC (recommended, half the size), H.264 (plays everywhere), AV1 when your graphics card can.
- **Frame rate**: as recorded, 30 or 25. **Sound**: keep or mute.
- **Match clock** (off by default): a TV-style clock with team names and score in the video. 00:00 at kick-off or
  set by hand ("at video time 12:00 the clock reads 10:30"), second half restarts at 45:00, added time shows as
  `45:00 +2`. Choose position, size and opacity; **Show preview** shows it on a real frame.

![Match clock and size](screenshots/v0.3/export2.jpg)

- **Predict size and time** makes a 10-second test and tells you the file size, the time it takes and whether it
  fits on the disk.

**Start export** → progress under **Jobs** (speed and time left). A notification tells you when it's ready, and
**Finished videos** lists every file with its size.

## Disk space

- The converted **working files** of a match (10-30 GB) are **deleted automatically after export** and re-created
  if you export again or open the previews (*Re-create working files*). Settings → *Keep working files after
  export* turns this off.
- **Library** shows per match how much space the working files and videos use, with a **Clean up** button.
- Your original recordings are never changed or deleted.

## Library, settings, help

- **Library**: all matches. *Export again*, *Clean up*, *Delete*.
- **Settings**: folders, default quality, video encoder, appearance (dark / light), updates (Stable / Beta),
  keep working files, system check.
- Something went wrong? The message says what to do. **Copy details** puts the technical details on the clipboard.
  **Settings → Export diagnostics** creates a zip (logs, no videos) to send to support.

![Library](screenshots/v0.3/library.jpg)
