#!/bin/sh
# Builds "EveryTest Studio.app" for this Mac.
set -e
cd "$(dirname "$0")"
cargo build --release
app="target/EveryTest Studio.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp icon.icns "$app/Contents/Resources/icon.icns"
cp target/release/everytest-studio "$app/Contents/MacOS/everytest-studio"
cat > "$app/Contents/Info.plist" <<'P'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>everytest-studio</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundleIdentifier</key><string>dev.everytest.studio</string>
<key>CFBundleName</key><string>EveryTest Studio</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.0.1</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
codesign --force --sign - "$app"
echo "studio/$app"
