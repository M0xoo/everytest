#!/bin/sh
# Publishes the packages of target/dist/npm: `publish-npm.sh 0.1.0`. With --dry-run npm does all but send them.
set -eu
dry=
[ "${1:-}" != --dry-run ] || { dry=--dry-run; shift; }
version=${1:?which version}
cd "$(dirname "$0")/../../target/dist/npm"
if ! npm view everytest name >/dev/null 2>&1; then
  missing="npm trusts a workflow only for a package that exists: see \"The first release\" in scripts/release/README.md"
  [ -n "$dry" ] || { echo "::error::$missing"; exit 1; }
  echo "::notice::$missing"
fi
publish() {
  if npm view "everytest@$1" version 2>/dev/null | grep -q .; then echo "$1 is there already"; return; fi
  if [ -n "$dry" ]; then
    npm publish "./everytest-$1.tgz" --access public --tag "$2" --dry-run
  else
    npm publish "./everytest-$1.tgz" --access public --tag "$2" --provenance
  fi
}
# The programs first: nobody can install an `everytest` whose program is not there. Run again, it goes on where it stopped.
for system in darwin-arm64 darwin-x64 linux-arm64 linux-x64 win32-arm64 win32-x64; do publish "$version-$system" "$system"; done
case $version in *-*) publish "$version" next ;; *) publish "$version" latest ;; esac
