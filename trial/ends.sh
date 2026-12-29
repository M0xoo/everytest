set -u
root=$GITHUB_WORKSPACE; mkdir -p /tmp/et-events /tmp/et-samples
cd "$root/compat/playwright/electron"
stop() { echo "NOTHING TESTED: $1"; tail -30 "$2"; exit 1; }
bin=$RUNNER_TEMP/both/everytest
EFFECTS= node compare.mjs "$bin" 0 | grep 'judged differently'
[ -f example/app/main.js ] || stop 'the example is not there' playwright.config.ts
cat "$root/trial/events.js" >> example/app/main.js
isMac=false; [ "$(uname)" = Darwin ] && isMac=true
electron=node_modules/electron/dist/$(cat node_modules/electron/path.txt)
screen() { if $isMac; then "$RUNNER_TEMP/screen"; fi; }
$isMac && swiftc -o "$RUNNER_TEMP/screen" "$root/trial/screen.swift"
apps() { ps -Ao pid=,command= | grep "[e]xample/app" | grep -v -e '--type=' -e 'check --no-session' -e playwright | awk '{print $1}'; }
ours() { TIMES=$1 perl -e 'alarm 100; exec @ARGV' "$bin" check --no-session -c own.config.ts own/ends.spec.ts > ours.txt 2>&1; grep -aE 'CLOSE' ours.txt || tail -15 ours.txt; }
theirs() { TIMES=$1 perl -e 'alarm 100; exec @ARGV' node_modules/.bin/playwright test -c own.config.ts own/ends.spec.ts > theirs.txt 2>&1; grep -aE 'CLOSE' theirs.txt || tail -15 theirs.txt; }
alone() {
  for how in quit exit; do
    began=$(date +%s); LEAVE=$how perl -e 'alarm 45; exec @ARGV' "$electron" $($isMac || echo --no-sandbox) example/app > alone.txt 2>&1; echo "alone, app.$how(): code $?, $(($(date +%s) - began)) s"
  done
}
ours 3 | tee first.txt; grep -q CLOSE first.txt || stop ours ours.txt
echo "playwright: $(theirs 3)"; alone
$isMac || exit 0
open -a ScreenSaverEngine; sleep 4; killall ScreenSaverEngine
seen=
while [ $SECONDS -lt 1800 ]; do
  took=$(ours 3); echo "$(date +%T) $(screen) $took"
  if echo "$took" | grep -qE 'CLOSE.* 10[0-9]{3} '; then seen=1; break; fi
  sleep 5
done
[ -n "$seen" ] || { echo 'NEVER SLOW'; exit 0; }
echo "== in that state, $(date +%T) $(screen)"
ours 2 > now.txt & sleep 4
for pid in $(apps); do echo "== sample $pid"; ps -o pid,stat,etime,command -p "$pid" | cut -c1-150; sample "$pid" 1 -file "/tmp/et-samples/$pid" > /dev/null 2>&1; grep -A70 'Call graph' "/tmp/et-samples/$pid" | cut -c1-170; echo "events:"; cat "/tmp/et-events/$pid.txt"; ps -Ao ppid=,pid=,stat=,command= | awk -v p="$pid" '$1 == p' | cut -c1-200; break; done
wait; cat now.txt
echo "playwright: $(theirs 3)"; alone
echo "== others"; ps -Ao pcpu,etime,comm | sort -rn | head -8
log show --last 20s --style compact --predicate 'process == "Electron" OR process == "loginwindow" OR process == "launchservicesd"' 2>/dev/null | tail -60 | cut -c1-220
exit 0
