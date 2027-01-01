#!/bin/sh
# Keeps what EveryTest prints of each service: site/shots/services.sh <folder for the texts>
# EVERYTEST is the everytest it runs. It needs Docker and curl. Each test fails on purpose.
set -eu
out=$(mkdir -p "$1" && cd "$1" && pwd)
work=$(mktemp -d)
cp "$(dirname "$0")"/services/* "$work"
cd "$work"
for service in database redis mongodb rabbitmq kafka mail s3; do
  ! "$EVERYTEST" check --no-session --reporter=list --grep "$service\$" > "$out/$service.txt" 2>&1
  grep -q '1 failed' "$out/$service.txt"
done
