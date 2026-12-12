#!/usr/bin/env bash
# Development only: wraps the debug window binary in a small app bundle (target/debug/CORTEX Dev.app,
# bundle id app.cortex.desktop.dev) so accessibility tools can find and drive the window. The binary
# stays under target/ (spec 23's dev-identity rule) and loads the interface from Vite (devUrl).
# Starts it on CORTEX_HOME (default .dev-home/demo: the demo profile with the test password).
#   scripts/dev-app.sh [--build-only]
set -euo pipefail
cd "$(dirname "$0")/.."
APP="target/debug/CORTEX Dev.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/debug/cortex-app "$APP/Contents/MacOS/cortex-app"
cp app/src-tauri/icons/icon.icns "$APP/Contents/Resources/icon.icns" 2>/dev/null || true
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>app.cortex.desktop.dev</string>
  <key>CFBundleName</key><string>CORTEX Dev</string>
  <key>CFBundleDisplayName</key><string>CORTEX Dev</string>
  <key>CFBundleExecutable</key><string>cortex-app</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>0.1.0</string>
  <key>CFBundleShortVersionString</key><string>0.1.0</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$APP" >/dev/null 2>&1
[ "${1:-}" = --build-only ] && exit 0
CORTEX_HOME="${CORTEX_HOME:-$PWD/.dev-home/demo}" nohup "$APP/Contents/MacOS/cortex-app" >.dev-home/app.log 2>&1 &
echo "started $APP"
