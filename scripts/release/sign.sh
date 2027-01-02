#!/bin/sh
# Signs the programs of Mac archives with the Developer ID and has Apple notarize them:
# `sign.sh target/dist/everytest-macos-arm64.tar.gz …`.
#
#   SIGN_IDENTITY     the SHA-1 of the certificate; if not set, the "Developer ID Application" of the login keychain, or of
#                     the first other one that has any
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

certificates() { security find-identity -v -p codesigning "$1" 2>/dev/null | sed -n 's/.*\([0-9A-F]\{40\}\) "Developer ID Application.*/\1/p' | sort -u; }
# Asks macOS without opening anything: codesign would wait for somebody to type the password into a window.
locked() {
  osascript -l JavaScript -e 'ObjC.import("Security"); function run([file]) { const chain = Ref(), state = Ref();
    return !$.SecKeychainOpen(file, chain) && !$.SecKeychainGetStatus(chain[0], state) && !(state[0] & 1); }' "$1" | grep -q true
}
identity=${SIGN_IDENTITY:-} keychain=
while read -r file; do
  found=$(certificates "$file")
  [ -n "$found" ] || continue
  case $found in *"$identity"*) keychain=$file identity=${identity:-$found}; break ;; esac
done <<EOF
$HOME/Library/Keychains/login.keychain-db
$(security list-keychains | sed 's/^ *"\(.*\)"$/\1/')
EOF
[ "$(printf '%s' "$identity" | grep -c .)" = 1 ] || { echo "there must be one Developer ID Application certificate; or set SIGN_IDENTITY" >&2; exit 1; }
[ -z "$keychain" ] || ! locked "$keychain" || { echo "the keychain with the certificate is locked: security unlock-keychain '$keychain'" >&2; exit 1; }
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
  for program in "$work/programs/$name"/everytest* "$work/programs/$name"/*.app; do
    [ -e "$program" ] || continue
    codesign --force --options runtime --timestamp --sign "$identity" "$program" 2>"$work/said" || {
      cat "$work/said" >&2
      exit 1
    }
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
