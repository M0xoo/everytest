#!/bin/sh
# Builds one system's archive: `build.sh linux-arm64` writes target/dist/everytest-linux-arm64.tar.gz.
# Programs for Linux are built with zig (cargo-zigbuild), so that every computer can build them.
set -eu
cd "$(dirname "$0")/../.."
name=${1:?which system, such as macos-arm64}
triple=$(node scripts/release/workspace.mjs triple "$name")
[ -n "$triple" ] || { echo "there is no archive for $name" >&2; exit 1; }
programs=$(node scripts/release/workspace.mjs programs "${name%%-*}")

build=build
case $name in
  linux-*) build=zigbuild ;;
  macos-*) export MACOSX_DEPLOYMENT_TARGET=11.0 ;;
esac
# Where it was built is nobody's business.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=everytest --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$HOME=home"
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=${CARGO_HOME:-$HOME/.cargo}=cargo -ffile-prefix-map=$PWD=everytest"
# Such a build can get those for other systems from its release.
export EVERYTEST_RELEASE=1
# shellcheck disable=SC2046,SC2086 # one option per program
cargo "$build" --release --locked --target "$triple" $(printf -- '-p %s ' $programs)

folder=target/dist/everytest-$name
rm -rf "$folder"
mkdir -p "$folder"
for program in $programs; do cp "target/$triple/release/$program" "$folder/"; done
for file in LICENSE NOTICE; do [ ! -f "$file" ] || cp "$file" "$folder/"; done
node scripts/release/workspace.mjs licenses "$triple" >"$folder/THIRD-PARTY-LICENSES"
scripts/release/pack.sh "$folder"
