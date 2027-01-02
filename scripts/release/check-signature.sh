#!/bin/sh
# Checks a Mac archive as macOS does after a download: `check-signature.sh target/dist/everytest-macos-arm64.tar.gz`. With a
# second archive, the one that was built, also that signing changed nothing else.
# With --no-notarize it accepts programs that Apple has not seen.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
# The SHA-1 of our certificate, as `security find-identity -v -p codesigning` shows it. A new certificate changes it.
ours=9661224DD9AD49CC538E192E6023C6F5BE74F4DC
notarized=1
[ "${1:-}" != --no-notarize ] || { notarized=; shift; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -xzf "$1" -C "$work"
for program in "$work"/*/everytest* "$work"/*/*.app; do
  [ -e "$program" ] || continue
  kind=install
  [ ! -d "$program" ] || kind=execute
  xattr -w com.apple.quarantine "0081;$(printf %x "$(date +%s)");Safari;" "$program"
  codesign --verify --strict -R="anchor apple generic and certificate leaf = H\"$ours\" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists" "$program"
  # Into a file: codesign would stop at a closed pipe.
  codesign -dv "$program" 2>"$work/said"
  grep -q 'flags=.*runtime' "$work/said"
  if [ -n "$notarized" ]; then
    codesign --verify --strict -R=notarized --check-notarization "$program"
    spctl --assess --type "$kind" -v "$program" 2>"$work/said" || { cat "$work/said" >&2; exit 1; }
    # Where Gatekeeper is off, as on some machines of GitHub, it accepts everything and names no source.
    grep -q 'source=Notarized Developer ID' "$work/said" || spctl --status 2>&1 | grep -q disabled || { cat "$work/said" >&2; exit 1; }
    # An unknown program with this mark would make macOS ask the user.
    [ "$(basename "$program")" != everytest ] || "$program" --version
  fi
  echo "$(basename "$program"): signed with our Developer ID, hardened${notarized:+, notarized}"
done
[ -z "${2:-}" ] || "$here/same-programs.sh" "$1" "$2"
