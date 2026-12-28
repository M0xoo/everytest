#!/bin/sh
# Checks a Mac archive as macOS does after a download: `check-signature.sh target/dist/everytest-macos-arm64.tar.gz`. With a
# second archive, the one that was built, also that signing changed nothing else.
# With --no-notarize it accepts programs that Apple has not seen.
set -eu
# The SHA-1 of our certificate, as `security find-identity -v -p codesigning` shows it. A new certificate changes it.
ours=F99BD564CF4DD5ABB4D6F280DF18DB0893F8A328
notarized=1
[ "${1:-}" != --no-notarize ] || { notarized=; shift; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/signed" "$work/built"
tar -xzf "$1" -C "$work/signed"
for program in "$work"/signed/*/everytest*; do
  xattr -w com.apple.quarantine "0081;$(printf %x "$(date +%s)");Safari;" "$program"
  codesign --verify --strict -R="anchor apple generic and certificate leaf = H\"$ours\" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists" "$program"
  # Into a file: codesign would stop at a closed pipe.
  codesign -dv "$program" 2>"$work/said"
  grep -q 'flags=.*runtime' "$work/said"
  if [ -n "$notarized" ]; then
    codesign --verify --strict -R=notarized --check-notarization "$program"
    spctl --assess --type install -v "$program" 2>"$work/said" || { cat "$work/said" >&2; exit 1; }
    # Where Gatekeeper is off, as on some machines of GitHub, it accepts everything and names no source.
    grep -q 'source=Notarized Developer ID' "$work/said" || spctl --status 2>&1 | grep -q disabled || { cat "$work/said" >&2; exit 1; }
    # An unknown program with this mark would make macOS ask the user.
    [ "$(basename "$program")" != everytest ] || "$program" --version
  fi
  echo "$(basename "$program"): signed with our Developer ID, hardened${notarized:+, notarized}"
done
[ -n "${2:-}" ] || exit 0

tar -xzf "$2" -C "$work/built"
# The same plain signature for both: a program without one still shows how long the last one was.
for program in "$work"/signed/*/everytest* "$work"/built/*/everytest*; do
  codesign --remove-signature "$program"
  codesign --force --sign - --identifier same "$program" 2>/dev/null
done
diff -r "$work/built" "$work/signed"
echo "apart from the signatures, it is what was built"
