set -u
root=$GITHUB_WORKSPACE; mkdir -p /tmp/et-events /tmp/et-samples
cd "$root/compat/playwright/electron"
stop() { echo "NOTHING TESTED: $1"; tail -30 "$2"; exit 1; }
bin=$RUNNER_TEMP/both/everytest; main=$RUNNER_TEMP/main/everytest
EFFECTS= node compare.mjs "$bin" 0 | grep 'judged differently'
[ -f example/app/main.js ] || stop 'the example is not there' playwright.config.ts
cat "$root/trial/events.js" >> example/app/main.js
isMac=false; [ "$(uname)" = Darwin ] && isMac=true
electron=node_modules/electron/dist/$(cat node_modules/electron/path.txt)
screen() { if $isMac; then "$RUNNER_TEMP/screen"; fi; }
$isMac && swiftc -o "$RUNNER_TEMP/screen" "$root/trial/screen.swift"
apps() { ps -Ao pid=,command= | grep "[e]xample/app" | grep -v -e '--type=' -e 'check --no-session' -e 'playwright test' -e perl | awk '{print $1}'; }
before() { local bin=$main; ours "$1"; }
owned() { for build in main both; do "$RUNNER_TEMP/$build/everytest" check --no-session -c own.config.ts own/ends.spec.ts > owned.txt 2>&1; echo "OWN $build: $(tail -1 owned.txt)"; grep -aE "✗|Expected|Received" owned.txt | head -6; done; }
kept() { for tool in "$main check --no-session" "$bin check --no-session" "node_modules/.bin/playwright test"; do $tool -c own.config.ts own/kept.spec.ts > kept.txt 2>&1; echo "$tool: $(grep -a KEPT kept.txt; grep -aE "passed|failed|✗|Error|Expected|Received" kept.txt | head -20)" | sed "s#$RUNNER_TEMP/##"; done; }
ours() { TIMES=$1 perl -e 'alarm 100; exec @ARGV' "$bin" check --no-session -c own.config.ts own/slow.spec.ts > ours.txt 2>&1; grep -aE 'CLOSE' ours.txt || tail -15 ours.txt; }
theirs() { TIMES=$1 perl -e 'alarm 100; exec @ARGV' node_modules/.bin/playwright test -c own.config.ts own/slow.spec.ts > theirs.txt 2>&1; grep -aE 'CLOSE' theirs.txt || tail -15 theirs.txt; }
alone() {
  for how in quit exit; do
    began=$(date +%s); LEAVE=$how perl -e 'alarm 45; exec @ARGV' "$electron" $($isMac || echo --no-sandbox) example/app > alone.txt 2>&1; echo "alone, app.$how(): code $?, $(($(date +%s) - began)) s"
  done
}
sampled() { for pid in $(apps); do echo "== sample $pid"; ps -o pid,stat,etime,command -p "$pid" | cut -c1-150; sample "$pid" 1 -file "/tmp/et-samples/$pid" > /dev/null 2>&1; grep -A"$1" 'Call graph' "/tmp/et-samples/$pid" | cut -c1-170; echo "events:"; cat "/tmp/et-events/$pid.txt"; return 0; done; return 1; }
ours 3 | tee first.txt; grep -q CLOSE first.txt || stop ours ours.txt
echo "playwright: $(theirs 3)"; alone; kept
$isMac || exit 0
# the recorder has to find an app that runs
"$PWD/$electron" "$PWD/example/app" --fast > alone.txt 2>&1 & running=$!; sleep 3; sampled 5 || { apps; ps -Ao pid,command | grep Electron | head -5; echo 'NOTHING RECORDED'; exit 1; }; kill $running
# every close of the line took 1.9 s or more
slow() { grep -a CLOSE | awk '{ n = 0; bad = 0; for (i = 2; i <= NF && $i ~ /^[0-9]+$/; i++) { n++; if ($i < 1900) bad = 1 } } END { exit !(n >= 2 && !bad) }'; }
seen=; launched=0
while [ $SECONDS -lt 2700 ]; do
  TIMES=3 perl -e 'alarm 200; exec @ARGV' "$main" check --no-session --workers=4 --fully-parallel --repeat-each=40 -c own.config.ts own/slow.spec.ts > many.txt 2>&1
  launched=$((launched + 123)); took=$(before 3)
  echo "$(date +%T) after $launched starts: $(tail -1 many.txt), slow in it: $(grep -aE 'CLOSE' many.txt | grep -cE ' (1[5-9]|[2-9][0-9]|1[0-9]{2})[0-9]{2} '); $took"
  if echo "$took" | slow && before 3 | slow; then seen=1; break; fi
done
[ -n "$seen" ] || { echo 'NEVER SLOW'; exit 1; }
echo "== in that state, $(date +%T)"
echo "main: $(before 3)"; echo "playwright: $(theirs 3)"
kept; kept
again=$(before 3); echo "main again: $again"
echo "$again" | slow || { echo "THE STATE WAS GONE AT THE END"; exit 1; }
exit 0
