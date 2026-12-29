#!/bin/bash
# Reads one test file, in 20 s and 3 GB at most.
ulimit -v 3500000
SURVEY=$1 timeout 20 "$READER" --ignored --nocapture what_goes_to_node > "$OUT/$$.txt" 2>&1
code=$?
# the whole line, so that four of them do not mix
{ flock 9; grep -a 'GAPS {' "$OUT/$$.txt" >&9; [ $code = 0 ] || echo "STOPPED $code $1 $(grep -a -m1 'panicked\|memory allocation' -A1 "$OUT/$$.txt" | tail -1 | cut -c1-150)" >&9; } 9>>"$OUT/gaps.txt"
rm "$OUT/$$.txt"
