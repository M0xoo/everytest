#!/bin/sh
# Builds companion.apk, which is kept in the repository so that only this needs the Android SDK.
set -eu
cd "$(dirname "$0")"
sdk=${ANDROID_HOME:?where the Android SDK is}
tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)
platform=$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
"$tools/aapt2" compile --dir res -o "$out/res.zip"
"$tools/aapt2" link -I "$platform/android.jar" --manifest AndroidManifest.xml -o "$out/companion.apk" "$out/res.zip"
javac -Xlint:-options --release 11 -cp "$platform/android.jar" -d "$out/classes" $(find src -name '*.java')
"$tools/d8" --release --min-api 26 --lib "$platform/android.jar" --output "$out" $(find "$out/classes" -name '*.class')
(cd "$out" && zip -q companion.apk classes.dex)
"$tools/zipalign" 4 "$out/companion.apk" "$out/aligned.apk"
# Nobody keeps the key: a phone that has another build of it gets this one in its place.
keytool -genkeypair -keystore "$out/key" -storepass android -alias companion -keyalg RSA -dname CN=EveryTest -validity 10000 2> /dev/null
"$tools/apksigner" sign --ks "$out/key" --ks-pass pass:android --out companion.apk "$out/aligned.apk"
rm -f companion.apk.idsig
