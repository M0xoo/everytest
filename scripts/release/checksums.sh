#!/bin/sh
# Writes the checksums of all archives to target/dist/SHA256SUMS.
set -eu
cd "$(dirname "$0")/../../target/dist"
if command -v sha256sum >/dev/null; then sha256sum everytest-*.tar.gz; else shasum -a 256 everytest-*.tar.gz; fi >SHA256SUMS
cat SHA256SUMS
