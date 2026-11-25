#!/bin/sh
# Builds dist/Scribe.app and dist/Scribe.dmg (macOS only).
set -e
cd "$(dirname "$0")"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo build --release
rm -rf dist && mkdir -p dist/Scribe.app/Contents/MacOS dist/Scribe.app/Contents/Resources dist/icon.iconset
cp target/release/scribe dist/Scribe.app/Contents/MacOS/Scribe
target/release/scribe --write-icon dist/icon.png
for s in 16 32 128 256; do
  sips -z $s $s dist/icon.png --out dist/icon.iconset/icon_${s}x${s}.png >/dev/null
  sips -z $((s*2)) $((s*2)) dist/icon.png --out dist/icon.iconset/icon_${s}x${s}@2x.png >/dev/null
done
iconutil -c icns dist/icon.iconset -o dist/Scribe.app/Contents/Resources/Scribe.icns
cat > dist/Scribe.app/Contents/Info.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Scribe</string>
<key>CFBundleDisplayName</key><string>Scribe</string>
<key>CFBundleIdentifier</key><string>com.jaredforth.scribe</string>
<key>CFBundleExecutable</key><string>Scribe</string>
<key>CFBundleIconFile</key><string>Scribe</string>
<key>CFBundleVersion</key><string>$VERSION</string>
<key>CFBundleShortVersionString</key><string>$VERSION</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSMicrophoneUsageDescription</key><string>Scribe plays audio through your output device.</string>
</dict></plist>
PLIST
rm -rf dist/icon.iconset dist/icon.png
hdiutil create -quiet -volname Scribe -srcfolder dist/Scribe.app -ov -format UDZO dist/Scribe.dmg
echo "Built dist/Scribe.app and dist/Scribe.dmg"
