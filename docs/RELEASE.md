# How to publish an update

## Workflow: dev → beta → stable (8 steps)

`main` = what stable users have. All work happens on `dev`.

1. Work and commit on `dev`; `git push origin dev`. CI (Actions → **Release**) builds Windows, macOS arm64 and
   macOS Intel and runs the real-job tests. Nothing is published.
2. Test installers: open that Actions run → **Artifacts** (bottom of the summary page) → `build-windows-x86_64`,
   `build-macos-arm64`, `build-macos-x86_64` (zip with the installer; needs a GitHub login). These builds show
   `0.3.8-dev+<sha>` in About, Settings, diagnostics and the log.
3. Beta: add `## 0.3.8-beta.1` to `CHANGELOG.md` on `dev`, then `git tag v0.3.8-beta.1 && git push origin v0.3.8-beta.1`.
   It is published to the releases repo as a **pre-release** and updates only `latest-beta.json`; stable users and
   the permanent `/releases/latest/download/...` links don't see it.
4. Testers switch to Beta: **Settings → Updates → Channel: Beta → Save**, then **Check now** →
   **Install and restart**. (Back to Stable: choose Stable; they get the next stable release when it is newer.)
5. Fix → push `dev` → tag `v0.3.8-beta.2`, ... until the testers are happy.
6. Stable: add `## 0.3.8` to `CHANGELOG.md`, `git checkout main && git merge --ff-only dev && git push origin main`.
7. `git tag v0.3.8 && git push origin v0.3.8` (from `main`): publishes as before - `latest.json`,
   `latest-beta.json` and the permanent download links.
8. Bump the version in `app/src-tauri/tauri.conf.json`, `app/package.json` and both `Cargo.toml` on `dev`
   (e.g. `0.3.9`) so dev builds show the next version.

## Quick version (6 steps)

1. Add a `## X.Y.Z` section at the top of `CHANGELOG.md` (these lines are the app's "What's new").
2. `git commit -am "Release X.Y.Z"` and `git push`.
3. `git tag vX.Y.Z` and `git push origin vX.Y.Z` (use `vX.Y.Z-beta.1` for the Beta channel only).
4. Wait ~25 min: GitHub → Actions → **Release** must turn green.
5. Check https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases - the new version with `.exe`, `.dmg`
   and `latest.json`. (If the build log warns "RELEASES_TOKEN not set": `bash scripts/mirror-release.sh vX.Y.Z`.)
6. Start the installed app: "Update available" appears within seconds → **Install and restart**.

The details of each step follow.

Releases are built by GitHub Actions (`.github/workflows/release.yml`) when you push a version tag.
You never build installers by hand.

## 1. Write the release notes

Add a section at the top of `CHANGELOG.md`:

```markdown
## 0.1.2

- Fixed ...
- New: ...
```

These lines appear in the app's "What's new" dialog.

## 2. Tag and push

```powershell
git checkout main
git pull
git add CHANGELOG.md
git commit -m "Release 0.1.2"
git tag v0.1.2
git push origin main v0.1.2
```

- `vX.Y.Z` = **stable** release: every user gets it.
- `vX.Y.Z-beta.N` (or `-rc.N`) = **beta**: only users who chose the Beta channel in Settings get it.

The version number in the app is taken from the tag automatically.

## 3. Wait for the build (about 20-30 minutes)

GitHub → repository → **Actions** → "Release". It builds Windows, macOS Apple Silicon and macOS Intel, then:

- creates the GitHub Release `vX.Y.Z` (archive copy in the private repo) with the installers (`.exe`, `.dmg`), the signed updater files, `latest.json` and a source-code zip (required by the AGPL);
- publishes the same files to the public `WadiDegla_Stitch-releases` repo and updates its release named **`updater`** (do not delete it): `latest-beta.json` always, `latest.json` only for stable tags. The app polls these two files.

If a build fails, fix it, then re-run: Actions → Release → **Run workflow** → enter the tag.

## 4. Check

- Open the release page, download the Windows installer and install it over the previous version, or
- keep an older version installed, start it: the "Update available" dialog should appear within a few seconds.

## The signing key (important)

Updates are signed so the app only installs genuine updates.

- Private key: `C:\Users\zkhal\.panorama-studio-keys\updater.key` (password in `updater.key.password` next to it).
- Public key: inside `app/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`).
- Both private key and password are stored as GitHub secrets `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.

**Back up the `.panorama-studio-keys` folder** (password manager or an encrypted USB stick). If the private key is lost, installed apps can no longer be updated automatically; users would have to reinstall manually once with a new key.

## Where releases go (public downloads)

The code stays private in `zeyadkkhaled/WadiDegla_Stitch`. Installers, update files and the AGPL source zip are
published to the **public** repo `zeyadkkhaled/WadiDegla_Stitch-releases`, because the app downloads updates without
logging in. Users download from https://github.com/zeyadkkhaled/WadiDegla_Stitch-releases/releases/latest.

The workflow always keeps an archive copy in the private repo. To publish to the public repo it needs one secret,
set once:

1. GitHub → your avatar → **Settings → Developer settings → Personal access tokens → Fine-grained tokens →
   Generate new token**. Repository access: **Only select repositories → WadiDegla_Stitch-releases**.
   Permissions: **Contents: Read and write**. Expiration: up to 1 year (set a reminder to renew).
2. Copy the token, then in PowerShell (paste it when asked):

   ```powershell
   gh secret set RELEASES_TOKEN --repo zeyadkkhaled/WadiDegla_Stitch
   ```

Without that secret the build still succeeds (with a warning) and you publish with one command on this PC:

```powershell
bash scripts/mirror-release.sh v0.1.2
```

## Turning on code signing later

The workflow already has the hooks; add these repository secrets and the next release is signed:

| Platform | Secrets |
|---|---|
| Windows (Authenticode) | `WINDOWS_CERTIFICATE` (base64 of the `.pfx`), `WINDOWS_CERTIFICATE_PASSWORD` |
| macOS (Developer ID + notarisation) | `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (app-specific password), `APPLE_TEAM_ID` |

Once signed, remove the "Run anyway / right-click → Open" sections from `docs/INSTALL.md`.

## Pulling engine (reco) updates

```powershell
git subtree pull --prefix engine https://github.com/reco-project/video-stitcher.git main --squash
```

Then re-apply the patches listed in `docs/ENGINE_PATCHES.md` (search for `PANORAMA PATCH`), build, run `scripts/run_all.ps1`, and release.
