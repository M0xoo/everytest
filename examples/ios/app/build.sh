#!/bin/sh
# Builds Shopping.app for the simulator, without a project.
set -eu
cd "$(dirname "$0")"
# The command line tools alone have no simulators.
[ -d "$(xcode-select -p)/Platforms" ] || export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}
mkdir -p build/Shopping.app
xcrun -sdk iphonesimulator swiftc -parse-as-library -target arm64-apple-ios17.0-simulator Shopping.swift -o build/Shopping.app/Shopping
cp Info.plist build/Shopping.app/
codesign --force --sign - build/Shopping.app
