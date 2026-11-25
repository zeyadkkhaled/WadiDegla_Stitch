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
5. **Private repository vs. auto-update.** The updater and the "Source code" link download from GitHub
   Releases without logging in, which does not work for a private repo. Default: everything is wired to
   `zeyadkkhaled/WadiDegla_Stitch` releases (fixed `updater` release holds `latest.json` / `latest-beta.json`);
   it starts working the moment the repo (or a separate public releases repo) is public. See `docs/RELEASE.md`.
6. **Branding.** Placeholder name "Panorama Studio", green accent, "PS" logo - all in `app/src/theme.ts`
   (+ `productName` / `identifier` in `app/src-tauri/tauri.conf.json` and `app/icon.svg` -> `npx tauri icon`).
