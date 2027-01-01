#!/bin/bash
# Builds effects.apk, without a project.
#   build.sh APK
set -euo pipefail
apk=$(realpath -m "$1")
cd "$(dirname "$0")"
sdk=${ANDROID_HOME:?}
tools=$(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 | sort -V | tail -1)
platform=$(find "$sdk/platforms" -name android.jar | sort -V | tail -1)
work=$(mktemp -d)
"$tools/aapt2" compile res/values/strings.xml -o "$work"
# Maestro gives an app no permission when its table of resources is empty.
"$tools/aapt2" link -I "$platform" --manifest AndroidManifest.xml -o "$work/bare.apk" "$work"/*.flat
javac -nowarn --release 17 -cp "$platform" -d "$work/classes" Effects.java
find "$work/classes" -name '*.class' -exec "$tools/d8" --lib "$platform" --min-api 26 --output "$work" {} +
(cd "$work" && zip -q bare.apk classes.dex)
"$tools/zipalign" -f 4 "$work/bare.apk" "$apk"
keytool -genkeypair -keystore "$work/key" -storepass effects -alias effects -keyalg RSA -validity 10000 -dname CN=effects 2> /dev/null
"$tools/apksigner" sign --ks "$work/key" --ks-pass pass:effects "$apk"
