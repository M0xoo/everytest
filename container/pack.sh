#!/bin/sh
# Takes what the server needs out of the archives that scripts/release/build.sh wrote for Linux, for the Dockerfile beside it.
set -eu
cd "$(dirname "$0")"
rm -rf programs
(cd ../target/dist && sha256sum --check --ignore-missing SHA256SUMS)
for archive in ../target/dist/everytest-linux-*.tar.gz; do
  name=$(basename "$archive" .tar.gz)
  case $name in *-x86_64) processor=amd64 ;; *) processor=arm64 ;; esac
  mkdir -p "programs/$processor"
  for program in everytest everytest-storage everytest-oauth everytest-oidc; do
    tar -xzf "$archive" -C "programs/$processor" --strip-components=1 "$name/$program"
  done
done
