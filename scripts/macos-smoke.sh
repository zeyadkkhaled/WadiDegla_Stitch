#!/usr/bin/env bash
# Smoke-test a packaged macOS DMG the way a user gets it (CI, after packaging).
#   macos-smoke.sh <path/to.dmg>
# 1. mount the DMG, copy the app to a temp folder
# 2. static checks: every dependency inside the bundle, every signature valid
# 3. launch the real binary headless (--self-check) with DYLD_PRINT_LIBRARIES=1:
#    FFmpeg + ONNX Runtime + GPU must load, libraries must come from the bundle
# 4. add the quarantine attribute a browser download gets, show what
#    Gatekeeper says, and launch again
set -euo pipefail
dmg="$1"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
mnt="$work/mnt"
mkdir -p "$mnt"
hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$dmg" >/dev/null
ditto "$mnt/Panorama Studio.app" "$work/Panorama Studio.app"
hdiutil detach "$mnt" >/dev/null
app="$work/Panorama Studio.app"
bin="$app/Contents/MacOS/panorama-studio"
# Run with a time limit (macOS has no `timeout`): a hang fails the test.
limit() { perl -e 'alarm shift; exec @ARGV' "$@"; }

echo "== static checks"
python3 "$root/scripts/macho-deps.py" "$app"
python3 "$root/scripts/macho-sigcheck.py" "$app" --strict | tail -3
codesign --verify --strict --verbose=2 "$app"

echo "== bundled ffmpeg tool"
# Run it on its own first; if it doesn't answer in 20 s, show where it is stuck.
DYLD_FALLBACK_LIBRARY_PATH="$app/Contents/Frameworks" "$app/Contents/Resources/ffmpeg" -hide_banner -version >"$work/ff.txt" 2>&1 &
ffpid=$!
for i in $(seq 1 40); do kill -0 $ffpid 2>/dev/null || break; sleep 0.5; done
if kill -0 $ffpid 2>/dev/null; then
  echo "::warning::bundled ffmpeg -version gave no answer in 20 s; stack sample:"
  sample $ffpid 3 -mayDie 2>/dev/null | grep -E "^ *[0-9+!:| ]+ [0-9]+ " | head -60 || true
  ps -o pid,stat,etime,command -p $ffpid || true
  kill -9 $ffpid 2>/dev/null || true
  echo "::error::the bundled ffmpeg hangs"; exit 1
else
  head -1 "$work/ff.txt"
fi

echo "== launch (headless self-check)"
set +e
limit 300 /usr/bin/env DYLD_PRINT_LIBRARIES=1 "$bin" --self-check "$work/report.txt" >"$work/stdout.txt" 2>"$work/dyld.txt"
code=$?
set -e
cat "$work/report.txt" 2>/dev/null || cat "$work/stdout.txt"
echo "-- libraries loaded from the bundle:"
grep -c "Panorama Studio.app" "$work/dyld.txt" || true
echo "-- libraries loaded from outside /System, /usr/lib and the bundle (must be none):"
outside=$(grep -E "^dyld(\[[0-9]+\])?: <" "$work/dyld.txt" | grep -v -E "/System/|/usr/lib/|/usr/bin/env|/bin/kill|Panorama Studio.app" || true)
echo "${outside:-none}"
if [ "$code" -ne 0 ]; then
  echo "::error::self-check failed (exit $code; 142 = killed after 300 s)"
  echo "-- its output (the last line shows where it stopped):"
  cat "$work/stdout.txt"
  tail -30 "$work/dyld.txt"
  exit 1
fi
if [ -n "$outside" ]; then
  echo "::error::the app loaded libraries from outside its bundle"
  exit 1
fi
# Apple-chip build: Broadcast AI must run on Core ML (passed its check vs the CPU).
if [ "${EXPECT_COREML:-}" = "1" ]; then
  if grep -q 'providers \["CoreML", "CPU"\]' "$work/report.txt"; then
    echo "-- Core ML: ok"
  else
    echo "::error::self-check does not report providers [\"CoreML\", \"CPU\"]"
    exit 1
  fi
fi

echo "== as downloaded (quarantine attribute)"
xattr -r -w com.apple.quarantine "0081;$(printf %x "$(date +%s)");Safari;" "$app"
limit 60 spctl --assess --type execute -vv "$app" 2>&1 || true
set +e
limit 120 "$bin" --self-check "$work/report2.txt" >/dev/null 2>&1
code2=$?
set -e
if [ "$code2" -eq 0 ]; then
  echo "quarantined launch: OK"
elif [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then
  echo "::error::quarantined launch failed (exit $code2) although the app is Developer ID signed"
  exit 1
else
  echo "::warning::quarantined launch exit $code2 - expected for an unsigned app: users must allow it once (right-click > Open, or System Settings > Privacy & Security > Open Anyway). See docs/INSTALL.md."
fi
rm -rf "$work"
echo "macOS smoke test passed"
