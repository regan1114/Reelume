#!/bin/sh
set -eu
REELUME_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
[ "$(uname -s)" = Darwin ] || { echo '此腳本僅供 macOS'; exit 1; }
"$REELUME_ROOT/scripts/native-rust.sh" build --release --locked
REELUME_OUTPUT="$REELUME_ROOT/release/native-preview"
REELUME_APP="$REELUME_OUTPUT/Reelume Native Preview.app"
mkdir -p "$REELUME_APP/Contents/MacOS" "$REELUME_APP/Contents/Resources"
cp "$REELUME_ROOT/native/target/release/reelume-native" "$REELUME_APP/Contents/MacOS/reelume-native"
cp "$REELUME_ROOT/resources/icon.icns" "$REELUME_APP/Contents/Resources/icon.icns"
cp "$REELUME_ROOT/public/fonts/notosanstc/OFL.txt" "$REELUME_APP/Contents/Resources/Font-License.txt"
cp "$REELUME_ROOT/native/README.md" "$REELUME_APP/Contents/Resources/README.md"
cat > "$REELUME_APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>reelume-native</string>
<key>CFBundleIdentifier</key><string>studio.reelume.native-preview</string>
<key>CFBundleName</key><string>Reelume Native Preview</string>
<key>CFBundleDisplayName</key><string>Reelume Native Preview</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleIconFile</key><string>icon.icns</string>
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$REELUME_APP"
codesign --verify --strict "$REELUME_APP"
printf '%s\n' "$REELUME_APP"
