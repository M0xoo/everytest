#!/bin/sh
# Takes the pictures of the profiler: site/shots/profiler.sh <folder for the PNG files>
# EVERYTEST is the everytest it runs. The pictures show what it prints about a real run of the tests in shop/ and profiler/.
set -eu
out=$(mkdir -p "$1" && cd "$1" && pwd)
cd "$(dirname "$0")"
work=$(mktemp -d) shop=$work/tinmug
cp -R shop "$shop"
cp profiler/orders.spec.ts "$shop"
mkdir "$work/picture"
cp profiler/picture.spec.ts "$work/picture"
cd "$shop"
# The shop takes its time to answer an order.
ANSWER=700 BUTTON='Place order' "$EVERYTEST" check --no-session --workers 2
"$EVERYTEST" profile | tee "$out/profile.txt"
cd "$work/picture"
OUT="$out" PROFILE="$out/profile.txt" "$EVERYTEST" check --no-session
