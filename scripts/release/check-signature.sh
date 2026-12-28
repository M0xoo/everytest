#!/bin/sh
# Checks a Mac archive as macOS does after a download: `check-signature.sh target/dist/everytest-macos-arm64.tar.gz`.
# With --no-notarize it accepts programs that Apple has not seen.
set -eu
notarized=1
[ "${1:-}" != --no-notarize ] || { notarized=; shift; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -xzf "$1" -C "$work"
for program in "$work"/*/everytest*; do
  xattr -w com.apple.quarantine "0081;$(printf %x "$(date +%s)");Safari;" "$program"
  codesign --verify --strict -R='anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists' "$program"
  # Into a file: codesign would stop at a closed pipe.
  codesign -dv "$program" 2>"$work/said"
  grep -q 'flags=.*runtime' "$work/said"
  [ -z "$notarized" ] || codesign --verify --strict -R=notarized --check-notarization "$program"
  # An unknown program with this mark would make macOS ask the user.
  [ -z "$notarized" ] || [ "$(basename "$program")" != everytest ] || "$program" --version
  echo "$(basename "$program"): signed with a Developer ID, hardened${notarized:+, notarized}"
done
