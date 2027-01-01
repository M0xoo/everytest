#!/bin/sh
# Ends a machine of machines.mjs for good once it has tests: lose.sh FOLDER NAME
until find "$1/$2/everytest" -name '*.tests' -size +0 2>/dev/null | grep -q .; do sleep 0.2; done
sleep 1
touch "$1/$2.gone"
# With what they started, such as the app under test.
all() { for one in "$@"; do echo "$one"; all $(pgrep -P "$one"); done; }
kill -KILL $(all $(pgrep -f "^$1/$2/")) 2>/dev/null
echo "$2 is lost"
