#!/bin/sh
# Builds Shop.app for the simulator, without a project.
set -eu
cd "$(dirname "$0")"
# The command line tools alone have no simulators.
[ -d "$(xcode-select -p)/Platforms" ] || export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}
mkdir -p build/Shop.app
xcrun -sdk iphonesimulator swiftc -parse-as-library -target arm64-apple-ios17.0-simulator Shop.swift -o build/Shop.app/Shop
cp Info.plist build/Shop.app/
codesign --force --sign - build/Shop.app
