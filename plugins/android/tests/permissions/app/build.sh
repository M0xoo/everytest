#!/bin/bash
# Builds asks.apk, without a project.
set -euo pipefail
cd "$(dirname "$0")"
sdk=${ANDROID_HOME:?}
tools=$(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 | sort -V | tail -1)
platform=$(find "$sdk/platforms" -name android.jar | sort -V | tail -1)
rm -rf build
mkdir build
"$tools/aapt2" link -I "$platform" --manifest AndroidManifest.xml -o build/bare.apk
javac -nowarn --release 17 -cp "$platform" -d build/classes Asks.java
find build/classes -name '*.class' -exec "$tools/d8" --lib "$platform" --min-api 26 --output build {} +
(cd build && zip -q bare.apk classes.dex)
"$tools/zipalign" -f 4 build/bare.apk build/asks.apk
keytool -genkeypair -keystore build/key -storepass everytest -alias asks -keyalg RSA -validity 10000 -dname CN=asks 2> /dev/null
"$tools/apksigner" sign --ks build/key --ks-pass pass:everytest build/asks.apk
