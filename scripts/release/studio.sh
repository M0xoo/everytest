#!/bin/sh
# Builds Studio for one system: `studio.sh linux-arm64` writes target/dist/everytest-studio-linux-arm64.tar.gz.
# The app for a Mac is signed only for this computer: sign.sh does the rest.
set -eu
cd "$(dirname "$0")/../.."
name=${1:?which system, such as macos-arm64}
triple=$(node scripts/release/workspace.mjs triple "$name")
[ -n "$triple" ] || { echo "there is no archive for $name" >&2; exit 1; }

folder=$PWD/target/dist/everytest-studio-$name
rm -rf "$folder"
mkdir -p "$folder"
# rustc and the linker of Windows know no paths such as /d/a.
native() { case $name in windows-*) cygpath -w "$1" ;; *) printf '%s' "$1" ;; esac; }
# Where it was built is nobody's business.
here=$(native "$PWD") cargo=$(native "${CARGO_HOME:-$HOME/.cargo}") home=$(native "$HOME")
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$here=everytest --remap-path-prefix=$cargo=cargo --remap-path-prefix=$home=home"
case $name in
  macos-*)
    export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$cargo=cargo -ffile-prefix-map=$here=everytest"
    studio/bundle.sh "$triple"
    mv "studio/target/EveryTest Studio.app" "$folder/"
    ;;
  linux-*)
    export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$cargo=cargo -ffile-prefix-map=$here=everytest"
    # It loads the libraries of the desktop as it runs, which a static program cannot. glibc 2.31 is that of Ubuntu 20.04.
    triple=$(echo "$triple" | sed 's/musl$/gnu/')
    (cd studio && cargo zigbuild --release --locked --target "$triple.2.31")
    cp "studio/target/$triple/release/everytest-studio" "$folder/"
    cp studio/icon.png "$folder/dev.everytest.studio.png"
    cp studio/dev.everytest.studio.desktop "$folder/"
    ;;
  windows-*)
    # Without this a computer needs the Visual C++ runtime, which a new one does not have.
    export RUSTFLAGS="$RUSTFLAGS -C target-feature=+crt-static"
    (cd studio && cargo build --release --locked --target "$triple")
    cp "studio/target/$triple/release/everytest-studio.exe" "$folder/"
    ;;
esac
for file in LICENSE NOTICE; do [ ! -f "$file" ] || cp "$file" "$folder/"; done
node scripts/release/workspace.mjs licenses "$triple" studio/Cargo.toml >"$folder/THIRD-PARTY-LICENSES"
scripts/release/pack.sh "$folder"
