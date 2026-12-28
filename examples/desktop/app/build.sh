#!/bin/sh
# Builds Notes.app, without a project.
set -eu
cd "$(dirname "$0")"
[ -d "$(xcode-select -p)/Platforms" ] || export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}
mkdir -p build/Notes.app/Contents/MacOS
xcrun -sdk macosx swiftc -parse-as-library Notes.swift -o build/Notes.app/Contents/MacOS/Notes
cp Info.plist build/Notes.app/Contents/
codesign --force --sign - build/Notes.app
