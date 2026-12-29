#!/bin/sh
# Signs the programs of Mac archives with the Developer ID and has Apple notarize them:
# `sign.sh target/dist/everytest-macos-arm64.tar.gz …`.
#
#   SIGN_IDENTITY     the certificate; the only "Developer ID Application" of the keychain if not set
#   NOTARY_PROFILE    what `xcrun notarytool store-credentials` saved, or
#   NOTARY_KEY, NOTARY_KEY_ID, NOTARY_ISSUER    the file of an App Store Connect key, its id and its issuer
#
# With --no-notarize it only signs. A program alone cannot carry the ticket of the notarization (stapling): macOS asks Apple
# for it the first time the program runs.
set -eu
notarize=1
[ "${1:-}" != --no-notarize ] || { notarize=; shift; }
[ $# -gt 0 ] || { echo "which archives?" >&2; exit 1; }
here=$(cd "$(dirname "$0")" && pwd)

identity=${SIGN_IDENTITY:-$(security find-identity -v -p codesigning | sed -n 's/.*\([0-9A-F]\{40\}\) "Developer ID Application.*/\1/p')}
[ "$(printf '%s' "$identity" | grep -c .)" = 1 ] || { echo "there must be one Developer ID Application certificate; or set SIGN_IDENTITY" >&2; exit 1; }
if [ -n "$notarize" ]; then
  if [ -n "${NOTARY_PROFILE:-}" ]; then
    set -- "$@" -- --keychain-profile "$NOTARY_PROFILE"
  else
    set -- "$@" -- --key "${NOTARY_KEY:?set NOTARY_PROFILE, or NOTARY_KEY with NOTARY_KEY_ID and NOTARY_ISSUER}" \
      --key-id "${NOTARY_KEY_ID:?}" --issuer "${NOTARY_ISSUER:?}"
  fi
else
  set -- "$@" --
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/programs"
while [ "$1" != -- ]; do
  tar -xzf "$1" -C "$work/programs"
  name=$(basename "$1" .tar.gz)
  for program in "$work/programs/$name"/everytest*; do
    codesign --force --options runtime --timestamp --sign "$identity" "$program" 2>/dev/null
    codesign --verify --strict "$program"
  done
  "$here/pack.sh" "$work/programs/$name"
  mv "$work/programs/$name.tar.gz" "$1"
  echo "signed $1"
  shift
done
shift
[ -n "$notarize" ] || exit 0

ditto -c -k "$work/programs" "$work/programs.zip"
xcrun notarytool submit "$work/programs.zip" "$@" --wait --timeout 45m --output-format json >"$work/answer.json"
answer() { plutil -extract "$1" raw -o - "$work/answer.json"; }
echo "notarization $(answer id): $(answer status)"
if [ "$(answer status)" != Accepted ]; then
  xcrun notarytool log "$(answer id)" "$@"
  exit 1
fi
