#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI_DIR="$ROOT_DIR/src-tauri"
BIN_PATH="$TAURI_DIR/target/debug/aera"
APP_BUNDLE="$TAURI_DIR/target/debug/Aera Dev.app"
CONTENTS_DIR="$APP_BUNDLE/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
VITE_PID=""

cleanup() {
  if [[ -n "$VITE_PID" ]] && kill -0 "$VITE_PID" 2>/dev/null; then
    kill "$VITE_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT INT TERM

# 1. Start Vite dev server on http://localhost:1420 if not already running
if ! curl -sf http://localhost:1420 >/dev/null 2>&1; then
  echo "[AERA dev:app] Starting Vite dev server on http://localhost:1420..."
  (cd "$ROOT_DIR" && npm run dev) &
  VITE_PID=$!
  for _ in $(seq 1 40); do
    if curl -sf http://localhost:1420 >/dev/null 2>&1; then
      break
    fi
    sleep 0.25
  done
else
  echo "[AERA dev:app] Reusing running Vite dev server on http://localhost:1420"
fi

# 2. Build debug Tauri binary (with Vite devUrl enabled)
echo "[AERA dev:app] Building debug binary..."
cargo build --manifest-path "$TAURI_DIR/Cargo.toml"

# 3. Assemble lightweight macOS .app bundle so macOS TCC recognizes Aera Dev.app as its own responsible process
#    (enables real-time Apple SFSpeechRecognizer with 0ms latency while keeping Vite hot-reload!)
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"
cp -f "$BIN_PATH" "$MACOS_DIR/aera"
chmod +x "$MACOS_DIR/aera"

if [[ -f "$TAURI_DIR/icons/icon.icns" ]]; then
  cp -f "$TAURI_DIR/icons/icon.icns" "$RESOURCES_DIR/icon.icns"
fi

cat > "$CONTENTS_DIR/Info.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Aera Dev</string>
  <key>CFBundleExecutable</key>
  <string>aera</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>com.aera.desktop.dev</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Aera Dev</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>0.1.0</string>
  <key>CFBundleVersion</key>
  <string>0.1.0</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSCalendarsFullAccessUsageDescription</key>
  <string>AERA accesses your Apple Calendars only when you connect and select calendars to view or synchronize in the Unified Calendar.</string>
  <key>NSCalendarsUsageDescription</key>
  <string>AERA accesses your Apple Calendars only when you connect and select calendars to view or synchronize in the Unified Calendar.</string>
  <key>NSRemindersFullAccessUsageDescription</key>
  <string>AERA accesses your Apple Reminders only when you optionally connect Apple Reminders to import or synchronize tasks.</string>
  <key>NSRemindersUsageDescription</key>
  <string>AERA accesses your Apple Reminders only when you optionally connect Apple Reminders to import or synchronize tasks.</string>
  <key>NSMicrophoneUsageDescription</key>
  <string>AERA uses your microphone only while an active Floating Bar Voice session is listening.</string>
  <key>NSSpeechRecognitionUsageDescription</key>
  <string>AERA uses Apple Speech Recognition to transcribe your voice in real time during an active Voice Mode session.</string>
</dict>
</plist>
EOF

# Ad-hoc sign with stable bundle identifier so macOS TCC keeps Microphone & Speech permissions cleanly
codesign --force --deep --sign - --identifier "com.aera.desktop.dev" "$APP_BUNDLE" >/dev/null 2>&1 || true

echo "[AERA dev:app] Launching Aera Dev.app (Vite hot-reload + native Apple Speech enabled)..."
open -W -n "$APP_BUNDLE"
