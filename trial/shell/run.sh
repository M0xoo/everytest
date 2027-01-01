set -u
root=$GITHUB_WORKSPACE; tool=$root/target/release/everytest
mkdir -p "$RUNNER_TEMP/watch"; cd "$RUNNER_TEMP/watch"
bash "$root/trial/shell/watch.sh" & watcher=$!
(cd "$root/trial/shell" && "$tool" check --no-session hold.spec.ts); sleep 14
cat seen-*.txt; grep -q -- '-- *[1-9][0-9]* calls' seen-*.txt && grep -q 'Thread_' seen-*.txt || { echo "the watcher sees nothing"; exit 1; }
mkdir control; mv seen-* fs-* sample-* control
# as in the job `over-ssh`: on this Mac over SSH, with another home directory
machine=$RUNNER_TEMP/machine; "$root/selftest/remote/machine.sh" start "$machine"
mkdir -p "$RUNNER_TEMP/bin"; printf '#!/bin/sh\nexec /usr/bin/ssh -F "%s" "$@"\n' "$machine/ssh_config" > "$RUNNER_TEMP/bin/ssh"; chmod +x "$RUNNER_TEMP/bin/ssh"
export PATH="$RUNNER_TEMP/bin:$PATH" EVERYTEST_RUNTIME=native
cd "$root/compat/playwright/conformance"; npm install --ignore-scripts --no-audit --no-fund --no-package-lock > /dev/null; cd features
end=$((SECONDS + 1800)); n=0; red=0
while [ $SECONDS -lt $end ] && [ $red -lt 3 ]; do
  n=$((n + 1)); "$tool" check --on ssh://box --reporter=list > "$RUNNER_TEMP/out.txt" 2>&1
  times=$(grep -aE '[✓✗] persistent' "$RUNNER_TEMP/out.txt" | grep -oE '[0-9.]+m?s$' | tr '\n' ' ')
  echo "round $n: $(grep -aE '[0-9]+ passed' "$RUNNER_TEMP/out.txt" | tail -1), persistent $times"
  [ $n = 1 ] && ! grep -qE '[0-9]{3} passed' "$RUNNER_TEMP/out.txt" && { tail -40 "$RUNNER_TEMP/out.txt"; exit 1; }
  grep -aqE '✗ persistent' "$RUNNER_TEMP/out.txt" && { red=$((red + 1)); grep -aE '✗ persistent' -A40 "$RUNNER_TEMP/out.txt" | tail -42; }
done
sleep 16; kill $watcher; "$root/selftest/remote/machine.sh" stop "$machine"; cd "$RUNNER_TEMP/watch"
echo "SUM $n rounds, $red with a red stored profile, $(ls seen-*.txt 2> /dev/null | wc -l) browsers older than 4 s"
for one in $(ls seen-*.txt 2> /dev/null | head -8); do cat "$one"; done
[ "$red" = 0 ]
