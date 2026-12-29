#!/bin/sh
# Builds the apps, without a project.
set -eu
cd "$(dirname "$0")"
[ -d "$(xcode-select -p)/Platforms" ] || export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}
for app in Notes Workbench; do
  mkdir -p build/$app.app/Contents/MacOS
  xcrun -sdk macosx swiftc -parse-as-library $app.swift Effects.swift -o build/$app.app/Contents/MacOS/$app
  sed "s/Notes/$app/g; s/notes/$(echo $app | tr '[:upper:]' '[:lower:]')/g" Info.plist > build/$app.app/Contents/Info.plist
  codesign --force --sign - build/$app.app
done
