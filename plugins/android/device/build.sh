#!/bin/sh
# Builds what runs on the device: device.dex, which is kept in the repository so that only this needs the Android SDK.
set -eu
cd "$(dirname "$0")"
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)
platform=$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
"${JAVA_HOME:+$JAVA_HOME/bin/}javac" -Xlint:-options --release 11 -cp "$platform/android.jar" -d "$out" everytest/Device.java
"$tools/d8" --release --min-api 26 --lib "$platform/android.jar" --output "$out" "$out"/everytest/*.class
mv "$out/classes.dex" device.dex
