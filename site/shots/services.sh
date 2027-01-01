#!/bin/sh
# Keeps what EveryTest prints of each service when a check fails: site/shots/services.sh <folder for the texts>
# EVERYTEST is the everytest it runs. It needs Docker and curl. Each test fails on purpose.
set -eu
out=$(mkdir -p "$1" && cd "$1" && pwd)
work=$(mktemp -d)
cp "$(dirname "$0")"/services/* "$work"
cd "$work"
for service in database redis mongodb rabbitmq kafka mail s3; do
  ! "$EVERYTEST" check --no-session --reporter=list --grep "$service\$" > whole.txt 2>&1
  cat whole.txt
  grep -q '1 failed' whole.txt
  # From the check that failed to the line that says where.
  sed -n '/Error: expect(/,/^    at /p' whole.txt | sed -e '/^    at /d' -e 's/^    //' -e 's/^TimeoutError: //' -e 's/ *$//' -e '/./!d' > "$out/$service.txt"
  test -s "$out/$service.txt"
done
