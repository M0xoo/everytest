#!/bin/sh
# Checks that signing changed nothing else: `same-programs.sh <the signed archive> <the one that was built>`.
set -eu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/signed" "$work/built"
tar -xzf "$1" -C "$work/signed"
tar -xzf "$2" -C "$work/built"
# The same plain signature for both: a program without one still shows how long the last one was.
for program in "$work"/signed/*/everytest* "$work"/built/*/everytest* "$work"/signed/*/*.app "$work"/built/*/*.app; do
  [ -e "$program" ] || continue
  codesign --remove-signature "$program"
  codesign --force --sign - --identifier same "$program" 2>/dev/null
done
diff -r "$work/built" "$work/signed"
echo "apart from the signatures, $(basename "$1") is what was built"
