#!/bin/sh
# Builds "EveryTest Studio.app" for this Mac, or for the one that is named, such as x86_64-apple-darwin.
set -e
cd "$(dirname "$0")"
export MACOSX_DEPLOYMENT_TARGET=13.0
cargo build --release --locked ${1:+--target "$1"}
version=$(node ../scripts/release/workspace.mjs version)
app="target/EveryTest Studio.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp icon.icns "$app/Contents/Resources/icon.icns"
cp "target/${1:+$1/}release/everytest-studio" "$app/Contents/MacOS/everytest-studio"
cat > "$app/Contents/Info.plist" <<P
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>everytest-studio</string>
<key>CFBundleIconFile</key><string>icon</string>
<key>CFBundleIdentifier</key><string>dev.everytest.studio</string>
<key>CFBundleName</key><string>EveryTest Studio</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>${version%%-*}</string>
<key>CFBundleVersion</key><string>${version%%-*}</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
P
codesign --force --sign - "$app"
echo "studio/$app"
