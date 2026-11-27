# Installing Panorama Studio

Download the installer for your computer from https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/latest :

| Computer | File |
|---|---|
| Windows 10 / 11 (64-bit) | `Panorama-Studio_<version>_windows-x64-setup.exe` |
| Mac with Apple Silicon (M1/M2/M3/M4) | `Panorama-Studio_<version>_macos-arm64.dmg` |
| Mac with Intel processor | `Panorama-Studio_<version>_macos-x86_64.dmg` |

Not sure which Mac you have? Apple menu → **About This Mac**: "Chip: Apple M…" = Apple Silicon, "Processor: Intel" = Intel.

The app is not code-signed yet (that costs money and will be added later), so Windows and macOS warn the first time. This is expected.

## Windows

1. Double-click the `...setup.exe`.
2. If a blue **"Windows protected your PC"** box appears: click **More info**, then **Run anyway**.
3. The installer needs no administrator rights. It installs for the current user only, under `%LOCALAPPDATA%\Panorama Studio`.
4. Start **Panorama Studio** from the Start menu.

If the Start menu entry is blocked by antivirus, right-click the installer → **Properties** → tick **Unblock** → OK, and run it again.

## macOS

1. Open the `.dmg` and drag **Panorama Studio** into **Applications**.
2. The first time: in Applications, **right-click** (or Control-click) Panorama Studio → **Open** → **Open**.
   Double-clicking the first time shows "cannot be opened because the developer cannot be verified". Right-click → Open avoids that.
3. If macOS says the app is **"damaged"**, open **Terminal** and run:

   ```
   xattr -dr com.apple.quarantine "/Applications/Panorama Studio.app"
   ```

   Then open it normally.

## What the computer needs

- A graphics card from the last ~6 years (NVIDIA, AMD, Intel or Apple). The app does the stitching on the graphics card. Keep the graphics driver up to date.
- **Free disk space: at least 30 GB** while processing a full match (converted copies of both recordings + the finished video). The app warns at start-up when there is less.
- 8 GB of memory or more.

The app checks all of this at start-up (Settings → System check shows the details).

## Updates

The app checks for updates when it starts (can be switched off in Settings) and shows a **What's new** dialog. Click **Install and restart**. Settings → Update channel: **Stable** (default) or **Beta** (earlier access to new versions).

## Uninstall

- Windows: Settings → Apps → Panorama Studio → Uninstall.
- macOS: drag the app from Applications to the Bin.

Your match projects stay in `Documents/Panorama Studio` and exported videos in `Videos/Panorama Studio` (both can be changed in Settings). Delete these folders if you no longer need them.
