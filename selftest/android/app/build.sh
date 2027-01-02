#!/bin/sh
# Builds address.apk into the folder that is given, signed with a key that is made for it.
set -eu
out=$1
cd "$(dirname "$0")"
sdk=${ANDROID_HOME:-$HOME/Library/Android/sdk}
tools=$(ls -d "$sdk"/build-tools/* | sort -V | tail -1)
platform=$(ls -d "$sdk"/platforms/android-* | sort -V | tail -1)
java=${JAVA_HOME:+$JAVA_HOME/bin/}
"$tools/aapt2" link --manifest AndroidManifest.xml -I "$platform/android.jar" -o "$out/address.apk"
"${java}javac" -Xlint:-options --release 11 -cp "$platform/android.jar" -d "$out" Main.java
"$tools/d8" --min-api 26 --lib "$platform/android.jar" --output "$out" "$out"/org/example/address/*.class
(cd "$out" && zip -q address.apk classes.dex)
"$tools/zipalign" -f 4 "$out/address.apk" "$out/aligned.apk"
"${java}keytool" -genkeypair -keystore "$out/key" -storepass example -alias example -keyalg RSA -dname CN=example 2> /dev/null
"$tools/apksigner" sign --ks "$out/key" --ks-pass pass:example --out "$out/address.apk" "$out/aligned.apk"
