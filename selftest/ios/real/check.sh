#!/bin/bash
# Runs the tests of examples/ios on a real iPhone or iPad, and looks whether they leave anything behind there.
# usage: selftest/ios/real/check.sh "<its name>"     TEAM=... if this Mac signs for several teams
set -euo pipefail
name=${1:?'say which phone, by the name in Settings > General > About'}
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
everytest=${EVERYTEST_UNDER_TEST:-$root/target/release/everytest}
[ -x "$everytest" ] || { echo "$everytest is not there: cargo build --release"; exit 1; }
[ -d "$(xcode-select -p)/Platforms" ] || export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}

if [ -z "${TEAM:-}" ]; then
  each='{ print | "openssl x509 -noout -subject" } /END/ { close("openssl x509 -noout -subject") }'
  TEAM=$(security find-certificate -a -c 'Apple Development' -p | awk "$each" | sed -nE 's/.*OU ?= ?([A-Z0-9]+).*/\1/p' | sort -u)
  [ "$(echo "$TEAM" | grep -c .)" = 1 ] || { echo "Say which team signs, as TEAM=...; this Mac has: ${TEAM:-none. Add your Apple account in Xcode > Settings > Accounts}"; exit 1; }
fi
suffix=$(echo "$TEAM" | tr '[:upper:]' '[:lower:]')
app=org.everytest.shopping.$suffix
helper=dev.everytest.helper.$suffix.xctrunner

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
has() {
  xcrun devicectl device info apps --device "$name" --bundle-id "$1" --json-output "$work/apps.json" > /dev/null
  grep -q "\"$1\"" "$work/apps.json"
}
nothing_is_left() {
  for _ in $(seq 45); do has "$app" || has "$helper" || return 0; sleep 2; done
  echo "✗ $1: the app or the helper is still on the phone"
  exit 1
}

echo '1/4 build and sign the example app'
cp -R "$here/Shopping.xcodeproj" "$root/examples/ios/app/Shopping.swift" "$root/examples/ios/app/Info.plist" "$work"
plutil -replace CFBundleIdentifier -string "$app" "$work/Info.plist"
if ! (cd "$work" && xcodebuild -project Shopping.xcodeproj -target Shopping -configuration Debug -allowProvisioningUpdates \
  SYMROOT="$work/built" OBJROOT="$work/objects" DEVELOPMENT_TEAM="$TEAM" PRODUCT_BUNDLE_IDENTIFIER="$app" build > build.log 2>&1); then
  grep -E 'error:' "$work/build.log" || tail -20 "$work/build.log"
  exit 1
fi
if has "$app"; then echo "$app is on the phone already: delete Shopping there first"; exit 1; fi

echo '2/4 run its tests'
mkdir "$work/tests"
NAME=$name APP=$work/built/Debug-iphoneos/Shopping.app node - "$root/examples/ios/shopping.spec.ts" "$work/tests" <<'JS'
const { readFileSync, writeFileSync } = require('node:fs');
const [spec, folder] = process.argv.slice(2);
const options = `app: ${JSON.stringify(process.env.APP)}, udid: ${JSON.stringify(process.env.NAME)}`;
writeFileSync(`${folder}/shopping.spec.ts`, readFileSync(spec, 'utf8').replaceAll("app: 'app/build/Shopping.app'", options));
writeFileSync(`${folder}/everytest.config.ts`, `export default { timeout: 120_000, use: { iosOptions: { ${options} } } };\n`);
JS
cd "$work/tests"
"$everytest" check --no-session

echo '3/4 look whether something is left'
nothing_is_left 'after the run'

echo '4/4 the same after a run that is killed'
"$everytest" check --no-session > killed.log 2>&1 &
run=$!
for _ in $(seq 60); do has "$app" && break; kill -0 $run 2> /dev/null || break; sleep 1; done
has "$app" || { cat killed.log; exit 1; }
pkill -9 -P $run || true
kill -9 $run
wait $run 2> /dev/null || true
nothing_is_left 'after a killed run'
echo '✓ all of it works on this phone, and nothing is left on it'
