# Panorama Studio - user guide (v0.2)

Two phones film the match: one sees the **left half** of the pitch, the other the **right half**.
Panorama Studio turns the two recordings into **one wide video of the whole pitch**, and optionally a
**Broadcast** video where an AI camera follows play. Everything runs on your computer; nothing is uploaded.

![Home](screenshots/v0.2/home.jpg)

**Home** has a big **New match** button, your recent matches, and how much disk space is free.

## Before the match: Recording tips

Open **Recording tips** (sidebar or Home). The short version: same settings on both phones (1080p 30 fps,
1x lens), HDR off, landscape, both phones see the centre circle, start them together and clap once, don't touch
them during the half. Printable one-pager: `docs/RECORDING_GUIDE.md`.

![Recording tips](screenshots/v0.2/tips.jpg)

## 1. Videos

**New match** → drop the left phone's file(s) on **Left camera** and the right phone's on **Right camera**
(or click *choose files*). Split recordings are joined in the right order. Fill in teams and date →
**Prepare videos**.

As soon as both sides are added the app tells you what it noticed (HDR, different settings, 0.5x lens, low
disk space...). Nothing to fix - it handles it - but it helps next time.

![Videos](screenshots/v0.2/videos.jpg)

Preparation runs in the background (about 15 minutes for a half with HDR iPhone footage). It converts the videos
to a common format when needed (HDR is converted properly to normal colours), lines them up by sound and looks
for kick-off and the final whistle.

## 2. Sync

Shows how far apart the phones were started and how sure the app is. Check a moment where a player crosses the
halfway line: they should appear at the same time on both pictures. If not, use **±1 / ±10 frames**.
**Looks right** continues.

![Sync](screenshots/v0.2/sync.jpg)

## 3. Venue and framing

The first time at a pitch:

1. Check the **lens** (default *iPhone 13 - 1x*).
2. **Auto-calibrate** (under a minute). The app also finds the **pitch outline** automatically (you can redraw it
   by clicking around the playing area).
3. **Framing - is the whole pitch visible?** The preview shows the result with the outline in green.
   - *Fit pitch* (default): the whole outlined pitch stays in the picture; corners no camera saw get a soft blur.
   - *No empty areas*: the widest picture without any blur (may cut the far corners).
   - *Manual*: pan, tilt and zoom by hand.
   - *Curved* (default) shows about 155 degrees of pitch without stretching; *Flat* is a normal perspective view.
   Answer **Yes, looks right** or **No, adjust by hand**.

Next time at the same pitch, choose **Use a saved venue** and skip all of this.

In the preview: **Play** or **space** plays, **← / →** step one frame.

![Framing](screenshots/v0.2/framing.jpg)

## 4. Trim

The app suggests where play starts and ends. Drag the markers or **type the times** (e.g. `47:30` or
`1:02:15`). If one recording covers both halves, **Add half-time cut**. **Extra clips** adds moments to export as
well (goals, chances); in Export you choose one joined video or a file per clip.

![Trim](screenshots/v0.2/trim.jpg)

## 5. Export

![Export](screenshots/v0.2/export1.jpg)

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

![Match clock and size](screenshots/v0.2/export2.jpg)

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

![Library (light theme)](screenshots/v0.2/library_light.jpg)
