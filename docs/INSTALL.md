# Installing Panorama Studio

Download the installer for your computer (these links always give the newest version):

| Computer | Download |
|---|---|
| Windows 10 / 11 (64-bit) | [PanoramaStudio-Windows-Setup.exe](https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/latest/download/PanoramaStudio-Windows-Setup.exe) |
| Mac with an Apple chip (M1/M2/M3/M4) | [PanoramaStudio-Mac-AppleSilicon.dmg](https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/latest/download/PanoramaStudio-Mac-AppleSilicon.dmg) |
| Mac with an Intel chip | [PanoramaStudio-Mac-Intel.dmg](https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/latest/download/PanoramaStudio-Mac-Intel.dmg) |

All versions: https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases

Not sure which Mac you have? Apple menu → **About This Mac**: "Chip: Apple M…" = Apple Silicon, "Processor: Intel" = Intel.

The app is not code-signed yet (that costs money and will be added later), so Windows and macOS warn the first time. This is expected.

## Windows

1. Double-click `PanoramaStudio-Windows-Setup.exe`.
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

### "Read-only file system (os error 30)" when updating

macOS runs an app opened straight from **Downloads** or the **disk image** from a hidden, read-only copy ("App
Translocation"), so updates can't replace it. From 0.3.8 the app shows **"Move Panorama Studio to your Applications
folder so updates can install"** with a **Move and restart** button that does it for you. By hand:

1. Quit Panorama Studio.
2. In Finder, drag **Panorama Studio** from Downloads (or the disk image) into **Applications**.
3. Eject the Panorama Studio disk image if it is still mounted (Finder sidebar ⏏).
4. In Terminal: `xattr -dr com.apple.quarantine "/Applications/Panorama Studio.app"`
5. Open Panorama Studio **from Applications** and run the update again.

### If the Mac app doesn't open

**Versions 0.1.0 - 0.3.1 crashed on every Mac at start-up** (a signing setting stopped macOS from loading the
app's own video libraries). Fixed in 0.3.2. A broken copy can't update itself, so **download 0.3.2 once by hand**
and drag it over the old one in Applications.

If 0.3.2 or later still doesn't open:

1. **"Cannot be opened because the developer cannot be verified" / "Apple could not verify..."**: the app isn't
   signed with a paid Apple certificate yet. Right-click (Control-click) Panorama Studio in Applications > **Open** >
   **Open**. On macOS 15 and later: try to open it once, then **System Settings > Privacy & Security**, scroll down
   to "Panorama Studio was blocked" > **Open Anyway**.
2. **"is damaged and can't be opened"**: in Terminal run
   `xattr -dr com.apple.quarantine "/Applications/Panorama Studio.app"` and open it again.
3. **It starts and closes straight away, or "quit unexpectedly"**: please send a crash report.
   - In the "Panorama Studio quit unexpectedly" dialog click **Report...**, then copy all the text in the window
     (Cmd+A, Cmd+C) and send it to us; or
   - open the **Console** app > **Crash Reports** (left side) > the newest `panorama-studio` entry > copy the text.
   - Also helpful: in Terminal run
     `"/Applications/Panorama Studio.app/Contents/MacOS/panorama-studio" --self-check ~/Desktop/panorama-check.txt`
     and send the file `panorama-check.txt` from your Desktop. It checks the video libraries, the AI and the
     graphics card without opening the window.

## What the computer needs

- A graphics card from the last ~6 years (NVIDIA, AMD, Intel or Apple). The app does the stitching on the graphics card. Keep the graphics driver up to date.
- **Free disk space: about 30 GB** while preparing a full half (converted copies of both recordings). They are deleted
  after export; a finished half at Standard quality is about 1.7 GB. The app warns when space is low and, on a new
  install, puts its folders on the drive with the most free space.
- 8 GB of memory or more.

The app checks all of this at start-up (Settings → System check shows the details).

## Updates

The app checks for updates when it starts (can be switched off in Settings) and shows a **What's new** dialog. Click **Install and restart**. Settings → Update channel: **Stable** (default) or **Beta** (earlier access to new versions).

## Uninstall

- Windows: Settings → Apps → Panorama Studio → Uninstall.
- macOS: drag the app from Applications to the Bin.

Your match projects and exported videos stay where Settings shows them (by default `Documents/Panorama Studio` and
`Videos/Panorama Studio`, or `<drive>:\Panorama Studio\Library` and `...\Videos` on the drive with the most free
space). Delete these folders if you no longer need them.
