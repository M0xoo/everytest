#!/bin/sh
# Builds shop.apk with nothing but the Android SDK.
set -eu
cd "$(dirname "$0")"
sdk=${ANDROID_HOME:?where the Android SDK is}
tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)
platform=$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
"$tools/aapt2" compile --dir res -o "$out/res.zip"
"$tools/aapt2" link -I "$platform/android.jar" --manifest AndroidManifest.xml --java "$out" -o "$out/shop.apk" "$out/res.zip"
javac -Xlint:-options --release 11 -cp "$platform/android.jar" -d "$out/classes" $(find src "$out/org" -name '*.java')
"$tools/d8" --release --min-api 26 --lib "$platform/android.jar" --output "$out" $(find "$out/classes" -name '*.class')
(cd "$out" && zip -q shop.apk classes.dex)
"$tools/zipalign" 4 "$out/shop.apk" "$out/aligned.apk"
keytool -genkeypair -keystore "$out/key" -storepass android -alias test -keyalg RSA -dname CN=test -validity 10000 2> /dev/null
"$tools/apksigner" sign --ks "$out/key" --ks-pass pass:android --out shop.apk "$out/aligned.apk"
rm -f shop.apk.idsig
