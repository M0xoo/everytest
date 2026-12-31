#!/bin/bash
node trial/slow.mjs > /tmp/proxy.txt & P=$!
mkdir -p /tmp/one; printf 'sandbox:\n  machine: vm\n' > /tmp/one/everytest.yml
printf "import { test } from 'everytest';\ntest('one', () => {});\n" > /tmp/one/a.spec.ts
for which in before after; do
  rm -rf /tmp/cache-$which; s=$(date +%s)
  (cd /tmp/one; HTTPS_PROXY=http://127.0.0.1:8899 XDG_CACHE_HOME=/tmp/cache-$which /tmp/$which/everytest check) >/tmp/$which.txt 2>&1; is=$?
  echo "SLOW $which: exit $is after $(($(date +%s) - s)) s"; cat /tmp/$which.txt
done
tail -2 /tmp/proxy.txt; kill $P
echo "LEFT:"; pgrep -a "firecracker|everytest-vm"; exit $is
