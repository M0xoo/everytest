#!/bin/sh
# Builds Effects.app for the simulator, without a project.
#   build.sh APP
set -eu
mkdir -p "$1"
app=$(cd "$1" && pwd)
cd "$(dirname "$0")"
# A simulator only lets an app into the keychain that has its entitlements in the program itself.
xcrun -sdk iphonesimulator swiftc -parse-as-library -target arm64-apple-ios17.0-simulator Effects.swift -o "$app/Effects" \
  -Xlinker -sectcreate -Xlinker __TEXT -Xlinker __entitlements -Xlinker Entitlements.plist
cp Info.plist "$app/"
codesign --force --sign - "$app"
