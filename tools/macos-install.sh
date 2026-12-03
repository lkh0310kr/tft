#!/usr/bin/env bash
# Build TFT.app (release), install it over the previous copy, and relaunch.
#
#   tools/macos-install.sh                 # release build -> /Applications/TFT.app -> open
#   tools/macos-install.sh --no-launch     # install without opening it again
#   TFT_APP_DIR="$HOME/Applications" tools/macos-install.sh
#   TFT_BUNDLE_ID=com.example.tft tools/macos-install.sh
#   TFT_KEEP_RUNNING=1 tools/macos-install.sh   # do not close other running TFTs
#   CEF_PATH=<cef-dir> tools/macos-install.sh   # Browser, when not in ~/.local/share/cef156
#
# The binary is ad-hoc signed with the hardened runtime. Apple Color Emoji is
# painted through CoreText, which SIGBUSes on Apple Silicon when that flag is
# missing (see tools/macos-run.sh).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_NAME="TFT"
BIN_NAME="tft"
BUNDLE_ID="${TFT_BUNDLE_ID:-com.github.lkh0310kr.tft}"
APP_DIR="${TFT_APP_DIR:-/Applications}"
APP_BUNDLE="$APP_DIR/$APP_NAME.app"
STAGE="$ROOT/target/macos/$APP_NAME.app"
LAUNCH=1

for arg in "$@"; do
  case "$arg" in
    --no-launch) LAUNCH=0 ;;
    --help|-h)
      sed -n '2,12p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      printf 'Unknown argument: %s\n' "$arg" >&2
      exit 2
      ;;
  esac
done

if [ "$(uname -s)" != "Darwin" ]; then
  printf 'macos-install.sh only runs on macOS.\n' >&2
  exit 1
fi

VERSION="$(awk '
  /^\[workspace.package\]/ { section = 1; next }
  /^\[/ { section = 0 }
  section && $1 == "version" { gsub(/"/, "", $3); print $3; exit }
' "$ROOT/Cargo.toml")"
if [ -z "$VERSION" ]; then
  printf 'Could not read the workspace version from Cargo.toml.\n' >&2
  exit 1
fi
BUILD_NUMBER="$(git -C "$ROOT" rev-list --count HEAD 2>/dev/null || date +%Y%m%d%H%M)"

if [ "${TFT_SKIP_BUILD:-0}" = "1" ]; then
  TARGET_DIR="$(cargo metadata --format-version 1 --no-deps --manifest-path "$ROOT/Cargo.toml" \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
  BIN="$TARGET_DIR/release/$BIN_NAME"
else
  printf '==> Building %s %s (release)\n' "$APP_NAME" "$VERSION"
  BUILD_JSON="$(mktemp -t tft-build.XXXXXX)"
  trap 'rm -f "$BUILD_JSON"' EXIT
  cargo build --manifest-path "$ROOT/Cargo.toml" --release -p desktop --bin "$BIN_NAME" \
    --message-format=json-render-diagnostics >"$BUILD_JSON"
  BIN="$(python3 - "$BUILD_JSON" <<'PY'
import json
import sys

path = ""
for line in open(sys.argv[1], encoding="utf-8"):
    try:
        message = json.loads(line)
    except json.JSONDecodeError:
        continue
    if (
        message.get("reason") == "compiler-artifact"
        and message.get("target", {}).get("name") == "tft"
        and message.get("executable")
    ):
        path = message["executable"]
print(path)
PY
)"
fi
if [ ! -x "$BIN" ]; then
  printf 'Release binary not found: %s\n' "$BIN" >&2
  exit 1
fi

printf '==> Assembling %s\n' "$STAGE"
rm -rf "$STAGE"
mkdir -p "$STAGE/Contents/MacOS" "$STAGE/Contents/Resources"
cp "$BIN" "$STAGE/Contents/MacOS/$BIN_NAME"

cat >"$STAGE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleExecutable</key><string>$BIN_NAME</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$BUILD_NUMBER</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSDocumentsFolderUsageDescription</key><string>TFT opens the Markdown vault you choose.</string>
  <key>NSDownloadsFolderUsageDescription</key><string>TFT opens the Markdown vault you choose.</string>
  <key>NSDesktopFolderUsageDescription</key><string>TFT opens the Markdown vault you choose.</string>
</dict>
</plist>
PLIST
plutil -lint "$STAGE/Contents/Info.plist" >/dev/null

# Browser: Chromium lives in its own `tft-cef-host` process. Its helper apps
# must be named for that executable, not for TFT; `bundle-cef-app` generates
# the framework and `tft-cef-host Helper*` apps for us.
CEF_ROOT="${TFT_CEF_PATH:-${CEF_PATH:-}}"
if [ -z "$CEF_ROOT" ]; then
  # The local CEF download this repo develops against. A release machine can
  # still point CEF_PATH or TFT_CEF_PATH elsewhere.
  for candidate in "$HOME/.local/share/cef156" "$HOME/.local/share/cef"; do
    if [ -d "$candidate/Chromium Embedded Framework.framework" ]; then
      CEF_ROOT="$candidate"
      break
    fi
  done
fi
if [ "${TFT_BROWSER:-1}" = "1" ] && [ -n "$CEF_ROOT" ] \
  && command -v bundle-cef-app >/dev/null 2>&1; then
  printf '==> Bundling the CEF browser host\n'
  if [ "${TFT_SKIP_BUILD:-0}" != "1" ]; then
    cargo build --manifest-path "$ROOT/Cargo.toml" --release -p cef-host --bin tft-cef-host
  fi
  HOST_TARGET_DIR="$(cargo metadata --format-version 1 --no-deps --manifest-path "$ROOT/Cargo.toml" \
    | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')"
  HOST_BIN="$HOST_TARGET_DIR/release/tft-cef-host"
  if [ -x "$HOST_BIN" ]; then
    HOST_BUNDLE_DIR="$ROOT/target/browser-bundle"
    rm -rf "$HOST_BUNDLE_DIR"
    # bundle-cef-app runs `cargo build` for the host, so it must run at the
    # workspace root (the script may have been invoked by an absolute path).
    (cd "$ROOT" && CEF_PATH="$CEF_ROOT" bundle-cef-app tft-cef-host \
      -o "$HOST_BUNDLE_DIR" -i "$BUNDLE_ID.browser" -d "TFT Browser" >/dev/null)
    HOST_APP="$HOST_BUNDLE_DIR/tft-cef-host.app"
    mkdir -p "$STAGE/Contents/Frameworks"
    cp "$HOST_BIN" "$STAGE/Contents/MacOS/tft-cef-host"
    # `ditto src dst_dir/` merges src's *contents* into dst_dir, which would
    # flatten the framework and helper bundles. Name each destination.
    cp -R "$HOST_APP/Contents/Frameworks/Chromium Embedded Framework.framework" \
      "$STAGE/Contents/Frameworks/"
    for helper in "$HOST_APP"/Contents/Frameworks/tft-cef-host\ Helper*.app; do
      [ -d "$helper" ] && cp -R "$helper" "$STAGE/Contents/Frameworks/"
    done
  else
    printf 'Browser host binary missing: %s\n' "$HOST_BIN" >&2
  fi
else
  printf '==> Browser host skipped (set CEF_PATH and install bundle-cef-app)\n'
fi

printf '==> Signing (ad-hoc)\n'
# Sign inside out. The CEF framework, the host, and its helpers stay without
# the hardened runtime: with it, the host's library validation rejects the
# ad-hoc framework ("different Team IDs"). The outer app gets the runtime
# because CoreText SIGBUSes while painting Apple Color Emoji without it (see
# tools/macos-run.sh).
codesign --force --deep --sign - --timestamp=none "$STAGE" >/dev/null
codesign --force --sign - --options runtime --timestamp=none "$STAGE" >/dev/null
codesign --verify --deep --strict "$STAGE" >/dev/null
SIGN_INFO="$(codesign -dv --verbose=2 "$STAGE" 2>&1 || true)"
case "$SIGN_INFO" in
  *flags=*runtime*) ;;
  *)
    printf 'Signed app is missing the hardened runtime flag:\n%s\n' "$SIGN_INFO" >&2
    exit 1
    ;;
esac

mkdir -p "$APP_DIR"
if [ ! -w "$APP_DIR" ]; then
  printf 'Cannot write to %s. Set TFT_APP_DIR to a writable Applications folder.\n' "$APP_DIR" >&2
  exit 1
fi

if [ -d "$APP_BUNDLE" ]; then
  printf '==> Quitting the running copy\n'
  osascript -e "tell application id \"$BUNDLE_ID\" to quit" >/dev/null 2>&1 || true
  for _ in $(seq 1 25); do
    if ! pgrep -f "$APP_BUNDLE/Contents/MacOS/$BIN_NAME" >/dev/null 2>&1; then
      break
    fi
    sleep 0.2
  done
  pkill -f "$APP_BUNDLE/Contents/MacOS/$BIN_NAME" >/dev/null 2>&1 || true
  sleep 0.5
  rm -rf "$APP_BUNDLE"
fi

printf '==> Installing %s\n' "$APP_BUNDLE"
ditto "$STAGE" "$APP_BUNDLE"
xattr -dr com.apple.quarantine "$APP_BUNDLE" >/dev/null 2>&1 || true

# A second TFT (a dev build, for example) holding the last vault answers the
# new launch's handover socket and the updated app exits with no window.
# Close those instances so the bundle just installed is the one that opens.
if [ "${TFT_KEEP_RUNNING:-0}" != "1" ]; then
  # A dev build started as `target/debug/tft` has that path as its process
  # name, so `pgrep -x tft` misses it; match the target directories too.
  running_tfts() {
    {
      pgrep -x "$BIN_NAME" 2>/dev/null || true
      pgrep -f "target/debug/$BIN_NAME" 2>/dev/null || true
      pgrep -f "target/release/$BIN_NAME" 2>/dev/null || true
    } | sort -u
  }
  for pid in $(running_tfts); do
    printf '==> Closing the other running TFT (pid %s)\n' "$pid"
    kill -TERM "$pid" >/dev/null 2>&1 || true
  done
  for _ in $(seq 1 20); do
    if [ -z "$(running_tfts)" ]; then
      break
    fi
    sleep 0.1
  done
  pkill -x "$BIN_NAME" >/dev/null 2>&1 || true
  pkill -f "target/debug/$BIN_NAME" >/dev/null 2>&1 || true
  pkill -f "target/release/$BIN_NAME" >/dev/null 2>&1 || true
fi

if [ "$LAUNCH" = "1" ]; then
  printf '==> Launching\n'
  # --new-window skips the single-instance handover, so the launch cannot be
  # taken over by an older TFT (for example a dev build) still running.
  open -n "$APP_BUNDLE" --args --new-window
fi
printf 'Installed %s %s (%s) at %s\n' "$APP_NAME" "$VERSION" "$BUILD_NUMBER" "$APP_BUNDLE"
