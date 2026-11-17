#!/bin/sh
set -eu
REELUME_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
[ "$(uname -s)" = Darwin ] || { echo '此腳本僅供 macOS'; exit 1; }
"$REELUME_ROOT/scripts/native-rust.sh" build --release --locked --offline --workspace
REELUME_BUILDER="$REELUME_ROOT/native/target/release/reelume-build"
"$REELUME_BUILDER" check-resources
REELUME_OUTPUT="$REELUME_ROOT/release/mac"
REELUME_FINAL="$REELUME_OUTPUT/Reelume.app"
REELUME_APP="$REELUME_OUTPUT/.ReelumeNativeBuild-$$.app"
mkdir -p "$REELUME_APP/Contents/MacOS" "$REELUME_APP/Contents/Resources"
cp "$REELUME_ROOT/native/target/release/reelume-native" "$REELUME_APP/Contents/MacOS/reelume-native"
cp "$REELUME_ROOT/resources/icon.icns" "$REELUME_APP/Contents/Resources/icon.icns"
cp "$REELUME_ROOT/resources/fonts/notosanstc/OFL.txt" "$REELUME_APP/Contents/Resources/Font-License.txt"
cp "$REELUME_ROOT/resources/fonts/inter/OFL.txt" "$REELUME_APP/Contents/Resources/Inter-License.txt"
mkdir -p "$REELUME_APP/Contents/Resources/OpenCC-Licenses"
cp "$REELUME_ROOT/native/assets/opencc/LICENSE" "$REELUME_ROOT/native/assets/opencc/Apache-2.0.txt" "$REELUME_ROOT/native/assets/opencc/THIRD_PARTY_LICENSES.md" "$REELUME_APP/Contents/Resources/OpenCC-Licenses/"
cp "$REELUME_ROOT/native/assets/icons/LICENSE" "$REELUME_APP/Contents/Resources/Lucide-License.txt"
mkdir -p "$REELUME_APP/Contents/Resources/runtime" "$REELUME_APP/Contents/Resources/fonts"
cp -R "$REELUME_ROOT/resources/fonts/" "$REELUME_APP/Contents/Resources/fonts/"
case "$(uname -m)" in
  arm64) REELUME_PLATFORM=darwin-arm64 ;;
  *) REELUME_PLATFORM=darwin-x64 ;;
esac
cp -R "$REELUME_ROOT/resources/runtime/$REELUME_PLATFORM/" "$REELUME_APP/Contents/Resources/runtime/"
for REELUME_ENGINE in speech vocal-separation lyrics-alignment; do
  REELUME_SOURCE="$REELUME_ROOT/resources/$REELUME_ENGINE"
  REELUME_DEST="$REELUME_APP/Contents/Resources/engines/$REELUME_ENGINE"
  test -d "$REELUME_SOURCE/$REELUME_PLATFORM"
  mkdir -p "$REELUME_DEST"
  rsync -a --exclude='darwin-*' --exclude='win32-*' --exclude='linux-*' "$REELUME_SOURCE/" "$REELUME_DEST/"
  rsync -a "$REELUME_SOURCE/$REELUME_PLATFORM" "$REELUME_DEST/"
done
test -f "$REELUME_APP/Contents/Resources/engines/speech/ggml-small-q5_1.bin"
test -f "$REELUME_APP/Contents/Resources/engines/vocal-separation/models/955717e8-8726e21a.th"
test -f "$REELUME_APP/Contents/Resources/engines/lyrics-alignment/models/small.pt"

cp "$REELUME_ROOT/THIRD_PARTY_NOTICES.md" "$REELUME_APP/Contents/Resources/THIRD_PARTY_NOTICES.md"
chmod +x "$REELUME_APP/Contents/Resources/runtime/ffmpeg" "$REELUME_APP/Contents/Resources/runtime/ffprobe"
cp "$REELUME_ROOT/release/使用說明.txt" "$REELUME_APP/Contents/Resources/README.txt"
cp "$REELUME_ROOT/migration-parity.json" "$REELUME_APP/Contents/Resources/migration-parity.json"
"$REELUME_ROOT/scripts/native-rust.sh" run --release --offline --locked -p reelume-build -- licenses "$REELUME_APP/Contents/Resources/Dependency-Licenses"
cat > "$REELUME_APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>reelume-native</string>
<key>CFBundleIdentifier</key><string>studio.reelume.native</string>
<key>CFBundleName</key><string>Reelume</string>
<key>CFBundleDisplayName</key><string>Reelume</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.5.4</string>
<key>CFBundleVersion</key><string>14</string>
<key>CFBundleIconFile</key><string>icon.icns</string>
<key>LSMinimumSystemVersion</key><string>14.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSMicrophoneUsageDescription</key><string>錄製旁白並加入您的剪輯專案。</string>
</dict></plist>
PLIST
codesign --force --sign - "$REELUME_APP/Contents/Resources/runtime/ffmpeg"
codesign --force --sign - "$REELUME_APP/Contents/Resources/runtime/ffprobe"
"$REELUME_BUILDER" sign-engines "$REELUME_APP/Contents/Resources/engines"
"$REELUME_BUILDER" runtime-manifest "$REELUME_APP/Contents/Resources/runtime"
codesign --force --sign - "$REELUME_APP"
codesign --verify --deep --strict "$REELUME_APP"
"$REELUME_APP/Contents/MacOS/reelume-native" --verify-resources
if [ -d "$REELUME_FINAL" ]; then mv "$REELUME_FINAL" "$REELUME_ROOT/.build-tools/legacy-backup/Reelume-Previous-$$.app"; fi
mv "$REELUME_APP" "$REELUME_FINAL"
printf '%s\n' "$REELUME_FINAL"
