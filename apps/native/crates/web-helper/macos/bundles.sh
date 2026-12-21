#!/bin/bash
# The helper as macOS wants a program that starts CEF from inside an app: an app bundle of its own, and beside it one
# for each kind of subprocess Chromium starts by another name (renderer, GPU, plugin, alerts), each a copy of the same
# program. Chromium finds them by the first one's name: `<folder>/Althar Web Helper.app` starts
# `<folder>/Althar Web Helper (Renderer).app` and the rest. In Althar's own bundle the folder is `Contents/Frameworks`.
#
#   bundles.sh <the built althar-web-helper> <folder> [hardened|strict]
#
# Each bundle is signed ad hoc, which is what CI can do; `hardened` signs with the hardened runtime and the
# entitlements beside this script, as a notarized app's helpers are signed (with Althar's identity in place of `-`),
# and `strict` with the hardened runtime and no entitlement, which shows what they are for. It prints the program to
# start.
set -euo pipefail

program="$1"
folder="$2"
hardened="${3:-}"
here="$(cd "$(dirname "$0")" && pwd)"
name="Althar Web Helper"

mkdir -p "$folder"
for kind in "" " (Renderer)" " (GPU)" " (Plugin)" " (Alerts)"; do
  bundle="$folder/$name$kind.app"
  rm -rf "$bundle"
  mkdir -p "$bundle/Contents/MacOS"
  cp "$program" "$bundle/Contents/MacOS/$name$kind"
  suffix="$(echo "$kind" | tr -d ' ()' | tr '[:upper:]' '[:lower:]')"
  cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>$name$kind</string>
  <key>CFBundleIdentifier</key><string>com.althar.web.helper${suffix:+.$suffix}</string>
  <key>CFBundleName</key><string>$name$kind</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>0.0.0</string>
  <key>CFBundleShortVersionString</key><string>0.0.0</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSUIElement</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST
  if [ "$hardened" = "hardened" ]; then
    codesign --force --sign - --options runtime --entitlements "$here/helper.entitlements" "$bundle" >&2
  elif [ "$hardened" = "strict" ]; then
    codesign --force --sign - --options runtime "$bundle" >&2
  else
    codesign --force --sign - "$bundle" >&2
  fi
done
echo "$folder/$name.app/Contents/MacOS/$name"
