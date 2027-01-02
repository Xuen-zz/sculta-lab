#!/bin/bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="${1:-$ROOT/dist/macos}"
APP_NAME="Sculta Lab"
APP="$OUT/${APP_NAME}.app"
LAB="$APP/Contents/Resources/lab"
STAGE="$OUT/Sculta Lab"

cd "$ROOT"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "This script must run on macOS so it can emit Mach-O binaries." >&2
  exit 1
fi

if [[ ! -x vendor/sculta/target/release/sculta ]]; then
  echo "Missing vendor/sculta/target/release/sculta. Build the pinned engine first." >&2
  exit 1
fi

WASM="vendor/sculta/target/wasm32-unknown-unknown/wasm-release/sculta_wasm.wasm"
if [[ ! -f "$WASM" ]]; then
  echo "Missing $WASM. Build sculta-wasm first." >&2
  exit 1
fi

cargo build --release --workspace

HOST_ARCH="$(uname -m)"
OTHER_TARGET=""
if [[ "$HOST_ARCH" == "arm64" ]]; then
  OTHER_TARGET="x86_64-apple-darwin"
elif [[ "$HOST_ARCH" == "x86_64" ]]; then
  OTHER_TARGET="aarch64-apple-darwin"
fi

VIEWER_BIN="$ROOT/target/release/sculta-viewer"
CLI_BIN="$ROOT/target/release/game-sculta"
SCULTA_BIN="$ROOT/vendor/sculta/target/release/sculta"
if [[ ! -x "$VIEWER_BIN" || ! -x "$CLI_BIN" || ! -x "$SCULTA_BIN" ]]; then
  echo "Failed to build sculta-viewer, game-sculta, or sculta." >&2
  exit 1
fi

require_macho() {
  local path="$1"
  if ! file "$path" | grep -q "Mach-O"; then
    echo "Refusing to package a non-Mach-O binary as a Mac app: $path" >&2
    file "$path" >&2
    exit 1
  fi
}

require_macho "$VIEWER_BIN"
require_macho "$CLI_BIN"
require_macho "$SCULTA_BIN"

UNIVERSAL_DIR="$ROOT/dist/universal-bins"
rm -rf "$UNIVERSAL_DIR"
mkdir -p "$UNIVERSAL_DIR"

make_universal() {
  local host_bin="$1"
  local other_bin="$2"
  local out_bin="$3"
  if [[ -n "$OTHER_TARGET" && -x "$other_bin" ]]; then
    require_macho "$other_bin"
    lipo -create "$host_bin" "$other_bin" -output "$out_bin"
  else
    cp "$host_bin" "$out_bin"
  fi
  require_macho "$out_bin"
  chmod +x "$out_bin"
}

if [[ -n "$OTHER_TARGET" ]]; then
  if rustup target list --installed | grep -qx "$OTHER_TARGET"; then
    cargo build --release --workspace --target "$OTHER_TARGET" || true
    (
      cd vendor/sculta
      cargo build --release --locked --target "$OTHER_TARGET" || true
    )
  fi
fi

make_universal "$VIEWER_BIN" "$ROOT/target/${OTHER_TARGET:-none}/release/sculta-viewer" "$UNIVERSAL_DIR/sculta-viewer"
make_universal "$CLI_BIN" "$ROOT/target/${OTHER_TARGET:-none}/release/game-sculta" "$UNIVERSAL_DIR/game-sculta"
make_universal "$SCULTA_BIN" "$ROOT/vendor/sculta/target/${OTHER_TARGET:-none}/release/sculta" "$UNIVERSAL_DIR/sculta"

rm -rf "$OUT"
mkdir -p "$APP/Contents/MacOS" "$LAB/bin" "$LAB/target/release" "$LAB/vendor/sculta/target/release" \
  "$LAB/vendor/sculta/target/wasm32-unknown-unknown/wasm-release" \
  "$LAB/vendor/sculta/lib" "$LAB/viewer"

cp packaging/macos/Info.plist "$APP/Contents/Info.plist"
SDK="$(xcrun --show-sdk-path)"
LAUNCHER_TMP="$ROOT/dist/launcher-bins"
rm -rf "$LAUNCHER_TMP"
mkdir -p "$LAUNCHER_TMP"
swiftc -O -sdk "$SDK" -target arm64-apple-macos12.0 \
  -framework Cocoa -framework WebKit \
  -o "$LAUNCHER_TMP/sculta-lab-arm64" packaging/macos/launcher.swift
swiftc -O -sdk "$SDK" -target x86_64-apple-macos12.0 \
  -framework Cocoa -framework WebKit \
  -o "$LAUNCHER_TMP/sculta-lab-x86_64" packaging/macos/launcher.swift
lipo -create "$LAUNCHER_TMP/sculta-lab-arm64" "$LAUNCHER_TMP/sculta-lab-x86_64" \
  -output "$APP/Contents/MacOS/sculta-lab"
file "$APP/Contents/MacOS/sculta-lab" | grep -q "Mach-O" || {
  echo "The app launcher is not a Mach-O binary." >&2
  exit 1
}

cp "$UNIVERSAL_DIR/sculta-viewer" "$LAB/bin/sculta-viewer"
cp "$UNIVERSAL_DIR/game-sculta" "$LAB/bin/game-sculta"
# AGENTS.md runs ./target/release/game-sculta from the lab root.
cp "$UNIVERSAL_DIR/game-sculta" "$LAB/target/release/game-sculta"
cp "$UNIVERSAL_DIR/sculta" "$LAB/bin/sculta"
cp "$UNIVERSAL_DIR/sculta" "$LAB/vendor/sculta/target/release/sculta"
cp "$WASM" "$LAB/vendor/sculta/target/wasm32-unknown-unknown/wasm-release/sculta_wasm.wasm"
cp "$WASM" "$LAB/sculta.wasm"
cp vendor/sculta/lib/edge.mjs "$LAB/vendor/sculta/lib/edge.mjs"
cp vendor/sculta/lib/edge.mjs "$LAB/sculta-edge.mjs"
cp vendor/SCULTA_PIN.md "$LAB/vendor/SCULTA_PIN.md"
cp -R viewer/web "$LAB/viewer/web"
cp -R models "$LAB/models"
# game-sculta build reads assets/game_prelude.sculta at run time.
cp -R assets "$LAB/assets"
cp AGENTS.md AGENT_GUIDE.md ROADMAP.md "$LAB/"

{
  echo "sculta-lab-macos"
  echo "built=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "host=$(uname -s) $(uname -m)"
  echo "viewer=$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
} > "$LAB/PACKAGE_ID"

chmod +x "$LAB/bin/"* "$LAB/target/release/game-sculta"

rm -rf "$STAGE"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
cp packaging/macos/README.md "$STAGE/README.md"

ARCHIVE="$OUT/sculta-lab-macos.zip"
rm -f "$ARCHIVE"
(
  cd "$OUT"
  /usr/bin/ditto -c -k --keepParent "Sculta Lab" "sculta-lab-macos.zip"
)

echo "Wrote $ARCHIVE"
ls -l "$ARCHIVE"
file "$APP/Contents/MacOS/sculta-lab" "$LAB/bin/sculta-viewer" "$LAB/bin/game-sculta" "$LAB/bin/sculta"
lipo -info "$APP/Contents/MacOS/sculta-lab" "$LAB/bin/sculta-viewer" "$LAB/bin/game-sculta" "$LAB/bin/sculta"
ls -l "$APP/Contents/MacOS/sculta-lab" "$LAB/bin/sculta-viewer" "$LAB/bin/game-sculta" "$LAB/bin/sculta" "$LAB/sculta.wasm"
