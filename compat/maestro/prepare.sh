#!/bin/bash
# Fetches Maestro, the flows it is tested with and the app they are for.
#   prepare.sh FOLDER [android|ios]
set -euo pipefail
version=2.14.0
source=2d18c68
mkdir -p "$1"
cd "$1"

fetch() {
  curl -fsSL --retry 3 -o "$2" "$1"
  echo "$3  $2" | shasum -a 256 -c -
}

fetch "https://github.com/mobile-dev-inc/Maestro/releases/download/cli-$version/maestro.zip" maestro.zip \
  8ec4d45b57d8fe1cabac5063fba93fe8badd1b0768a01918be2c192b28b96500
mkdir -p cli
unzip -qo maestro.zip -d cli
git clone -q --filter=blob:none --no-checkout https://github.com/mobile-dev-inc/Maestro.git source
git -C source sparse-checkout set e2e/workspaces
git -C source checkout -q "$source"

apps=https://storage.googleapis.com/mobile.dev/cli_e2e
case "${2:-}" in
  android) fetch "$apps/wikipedia.apk" wikipedia.apk eba82a0f77940d8a6be5bd2e53723675a59859a6c8a51be5e50bd034fc77101f ;;
  ios)
    fetch "$apps/wikipedia.zip" wikipedia.zip 8ee09a8e88e69b7495f8e065eb748c3e3e3250ad47f21a5697305e1aa6ce93cd
    unzip -qo wikipedia.zip -x '__MACOSX/*'
    ;;
esac
