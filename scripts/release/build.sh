#!/bin/sh
# Builds one system's archive: `build.sh linux-arm64` writes target/dist/everytest-linux-arm64.tar.gz.
# Programs for Linux are built with zig (cargo-zigbuild), so that every computer can build them.
set -eu
cd "$(dirname "$0")/../.."
name=${1:?which system, such as macos-arm64}
triple=$(node scripts/release/workspace.mjs triple "$name")
[ -n "$triple" ] || { echo "there is no archive for $name" >&2; exit 1; }
programs=$(node scripts/release/workspace.mjs programs "${name%%-*}")

build=build exe='' flags=''
# rustc and the linker of Windows know no paths such as /d/a.
native() { if [ -n "$exe" ]; then cygpath -w "$1"; else printf '%s' "$1"; fi; }
case $name in
  linux-*) build=zigbuild ;;
  macos-*) export MACOSX_DEPLOYMENT_TARGET=11.0 ;;
  # Without this a computer needs the Visual C++ runtime, which a new one does not have.
  windows-*) exe=.exe flags='-C target-feature=+crt-static' ;;
esac
# Where it was built is nobody's business.
here=$(native "$PWD") cargo=$(native "${CARGO_HOME:-$HOME/.cargo}") home=$(native "$HOME")
export RUSTFLAGS="${RUSTFLAGS:-} $flags --remap-path-prefix=$here=everytest --remap-path-prefix=$cargo=cargo --remap-path-prefix=$home=home"
[ -n "$exe" ] || export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$cargo=cargo -ffile-prefix-map=$here=everytest"
# Such a build can get those for other systems from its release. Without a tag it is a preview of its commit.
version=$(node scripts/release/workspace.mjs version)
if [ "${GITHUB_REF_NAME:-}" != "v$version" ] && ! git tag --points-at HEAD | grep -qx "v$version"; then
  version=$version-preview.$(git rev-parse HEAD | cut -c 1-8)
fi
export EVERYTEST_RELEASE="$version"
# shellcheck disable=SC2046,SC2086 # one option per program
cargo "$build" --release --locked --target "$triple" $(printf -- '--bin %s ' $programs)

folder=target/dist/everytest-$name
rm -rf "$folder"
mkdir -p "$folder"
for program in $programs; do cp "target/$triple/release/$program$exe" "$folder/"; done
for file in LICENSE NOTICE; do [ ! -f "$file" ] || cp "$file" "$folder/"; done
node scripts/release/workspace.mjs licenses "$triple" >"$folder/THIRD-PARTY-LICENSES"
scripts/release/pack.sh "$folder"
