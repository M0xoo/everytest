#!/bin/sh
# Writes the checksums of all archives to SHA256SUMS, in target/dist or in $EVERYTEST_DIST.
set -eu
cd "${EVERYTEST_DIST:-$(dirname "$0")/../../target/dist}"
if command -v sha256sum >/dev/null; then sha256sum everytest-*.tar.gz; else shasum -a 256 everytest-*.tar.gz; fi >SHA256SUMS
cat SHA256SUMS
