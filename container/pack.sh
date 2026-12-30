#!/bin/sh
# Takes what the server needs out of the archives that scripts/release/build.sh wrote for Linux, for the Dockerfile beside it.
set -eu
cd "$(dirname "$0")"
rm -rf programs
(cd ../target/dist && sha256sum --check --ignore-missing SHA256SUMS)
for archive in ../target/dist/everytest-linux-*.tar.gz; do
  name=$(basename "$archive" .tar.gz)
  case $name in *-x86_64) processor=amd64 ;; *) processor=arm64 ;; esac
  to=programs/$processor
  mkdir -p "$to/bin" "$to/licenses"
  for program in everytest everytest-storage everytest-oauth everytest-oidc; do
    tar -xzf "$archive" -C "$to/bin" --strip-components=1 "$name/$program"
  done
  for file in LICENSE NOTICE THIRD-PARTY-LICENSES; do tar -xzf "$archive" -C "$to/licenses" --strip-components=1 "$name/$file"; done
done
