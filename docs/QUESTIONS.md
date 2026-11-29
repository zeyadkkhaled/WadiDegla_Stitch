# Open questions

Each item: the question, the default chosen so work could continue.

1. **Full-match footage location.** `test-footage/full/` is empty. I used the pair in
   `D:\wadi degla recordings\Pyramids FC match - 20 November 2026-...\` (1st half, left 1080p60 H.264,
   right 720p29.97 HEVC from an iPhone 14 Pro, rotated 180°) as the full-match test. `scripts/run_all`
   takes the full-match folder as a parameter (`PANO_FULL_DIR`) so it can point anywhere.
2. **Short clips are under 1 minute** (48 s and 45 s), not 2-5 min, and have unusual sizes
   (2548x1436, 2556x1438), which suggests they were exported/cropped. Default: used as-is; the 60 s baseline
   stitches cover the whole overlap.
3. **Phone model.** The brief says iPhone 13 (1x). The full-match right camera reports iPhone 14 Pro.
   Default: preset stays "iPhone 13, 1x main" and the app auto-suggests a profile from the
   `com.apple.quicktime.model` tag when present.
4. **FFmpeg 7 vs 8.** BtbN no longer publishes n7.1 builds; reco's `ffmpeg-next 8.1` builds against FFmpeg 8.1,
   so Windows uses the BtbN `n8.1` shared build. macOS uses Homebrew's current ffmpeg.
5. **Private repository vs. auto-update.** RESOLVED (2026-11-27): code stays private; installers, update feed and
   source zips are published to the public repo `zeyadkkhaled/WadiDegla_Stitch-releases`. Still to do by you: add the
   `RELEASES_TOKEN` secret (docs/RELEASE.md) so CI publishes there by itself; until then run `scripts/mirror-release.sh`.
6. **Branding.** Placeholder name "Panorama Studio", green accent, "PS" logo - all in `app/src/theme.ts`
   (+ `productName` / `identifier` in `app/src-tauri/tauri.conf.json` and `app/icon.svg` -> `npx tauri icon`).
7. **Disk clean-up on this machine** (D: had < 10 GB free). Safe to delete when no longer needed:
   `out/` (5.6 GB, end-to-end outputs + converted copies), `D:\PanoramaStudioTest\` (app test library and exports),
   `work/` (scratch), and the ~1 GB of AVIF test images cargo checked out with a reco dependency under
   `D:\dev\cargo\git\checkouts\mp4parse-rust-*\*\mp4parse\av1-avif` and `...\link-u-avif-sample-images`
   (a safety check stopped me from deleting those myself).

## Round 2 (v0.2)

8. **Club logo.** RESOLVED (v0.3): the official crest `app/assets/club-crest.png` is used in the sidebar, splash,
   Home, About and as the app / installer icon; the placeholder `club-logo.svg` is no longer used. (Was:
   `app/assets/club-logo.svg` is a placeholder shield ("WD" in club yellow). Please send the official
   Wadi Degla SC logo (SVG or a large PNG, square) - I did not download it. Replace the file and rebuild; it is used in
   the sidebar, Home, About and the splash screen.
9. **Club yellow.** RESOLVED (v0.3): `#FAD900` / `#100F08` from the crest (in `app/src/theme.ts`). (Was: sampled from
   the boards in the footage: `#E6E23C` (noted in `app/src/theme.ts`, also used by the
   match clock). If the club has an official colour code, put it there.
10. **Order of parts 6-8.** I finished Parts 7 (recording tips, footage checks) and 8 (look and usability) before
    tagging v0.2.0 (Part 6), so the installed v0.1.1 gets one update with everything instead of two.
11. **Broadcast: the ball.** The ball is detected in ~8 % of frames on the full match (never on the short pair):
    at panorama resolution it is only a few pixels. "Follow: Ball" therefore mostly follows the players. Tiled
    detection is in BACKLOG; tell me if ball-following matters more than speed.
12. **Default folders.** New installs put videos and working files on the drive with the most free space. Your
    existing settings are not changed: if your library is on C:, move it in Settings (Library folder) to D:.
13. **Frame rate 25 / 30.** Changing the frame rate uses one extra GPU encode pass after the render (same quality).

## Round 3 (v0.3)

14. **Mascot file name.** The brief said `app/assets/gazelle-gold.png`; the file in the folder is
    `app/assets/GoldenGazelle.png` (already transparent). It is used as is (untouched); a trimmed copy
    `gazelle-gold-trim.png` drives the watermark / loader.
15. **Four free frame edges.** With a fixed 32:9 output, setting left, right, top and bottom independently would
    stretch the picture. Left / right are independent (they set the zoom per end); top / bottom move the frame up
    or down. Default kept; tell me if you'd rather have free edges with bars added.
16. **Lens of the full-match left camera.** Its file was re-encoded with HandBrake (no metadata); Galaxy S23 Ultra and
    iPhone 11 main lenses fit equally well (49 %). If you know which phone filmed the left side, pick it once with
    "Change" in Venue setup.

## v0.3.2 - GitHub Actions blocked by billing (2026-11-29) - RESOLVED: repo made public
CI run 46255190764 (0.3.2-rc.3) was refused: "recent account payments have failed or your spending limit needs to
be increased". The first test run's Intel Mac smoke test hung for ~3 h before it had a time limit, which likely used
the private repo's macOS minutes (billed at 10x). **Needed from you:** raise the Actions spending limit (or fix the
payment) under GitHub > Settings > Billing and plans. Alternative: make the build repo public (Actions are free for
public repos). **Default until then:** nothing is published; v0.3.2 is committed and ready, and the release is one
`git tag v0.3.2 && git push origin v0.3.2` away once a CI run (Intel step included) passes.
