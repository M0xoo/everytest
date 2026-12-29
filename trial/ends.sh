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
apps() { ps -Ao pid=,command= | grep "[e]xample/app" | grep -v -e '--type=' -e 'check --no-session' -e 'playwright test' -e perl | awk '{print $1}'; }
ours() { TIMES=$1 perl -e 'alarm 100; exec @ARGV' "$bin" check --no-session -c own.config.ts own/ends.spec.ts > ours.txt 2>&1; grep -aE 'CLOSE' ours.txt || tail -15 ours.txt; }
theirs() { TIMES=$1 perl -e 'alarm 100; exec @ARGV' node_modules/.bin/playwright test -c own.config.ts own/ends.spec.ts > theirs.txt 2>&1; grep -aE 'CLOSE' theirs.txt || tail -15 theirs.txt; }
alone() {
  for how in quit exit; do
    began=$(date +%s); LEAVE=$how perl -e 'alarm 45; exec @ARGV' "$electron" $($isMac || echo --no-sandbox) example/app > alone.txt 2>&1; echo "alone, app.$how(): code $?, $(($(date +%s) - began)) s"
  done
}
sampled() { for pid in $(apps); do echo "== sample $pid"; ps -o pid,stat,etime,command -p "$pid" | cut -c1-150; sample "$pid" 1 -file "/tmp/et-samples/$pid" > /dev/null 2>&1; grep -A"$1" 'Call graph' "/tmp/et-samples/$pid" | cut -c1-170; echo "events:"; cat "/tmp/et-events/$pid.txt"; return 0; done; return 1; }
ours 3 | tee first.txt; grep -q CLOSE first.txt || stop ours ours.txt
echo "playwright: $(theirs 3)"; alone
$isMac || exit 0
# the recorder has to find an app that runs
"$PWD/$electron" "$PWD/example/app" --fast > alone.txt 2>&1 & running=$!; sleep 3; sampled 5 || { apps; ps -Ao pid,command | grep Electron | head -5; echo 'NOTHING RECORDED'; exit 1; }; kill $running
slow() { grep -aqE 'CLOSE.* 10[0-9]{3} '; }
seen=; launched=0
while [ $SECONDS -lt 2700 ]; do
  TIMES=3 perl -e 'alarm 200; exec @ARGV' "$bin" check --no-session --workers=4 --fully-parallel --repeat-each=40 -c own.config.ts own/ends.spec.ts > many.txt 2>&1
  launched=$((launched + 123)); took=$(ours 3)
  echo "$(date +%T) after $launched starts: $(tail -1 many.txt), slow in it: $(grep -aE 'CLOSE' many.txt | grep -cE ' 10[0-9]{3} '); $took"
  if echo "$took" | slow || slow < many.txt; then seen=1; break; fi
done
[ -n "$seen" ] || { echo 'NEVER SLOW'; exit 0; }
echo "== in that state, $(date +%T)"
ours 2 > now.txt & sleep 5; sampled 90 || echo 'no app to sample'
wait $!; cat now.txt
echo "no size: $(NO_SIZE=1 ours 3)"
echo "playwright: $(theirs 3)"; alone
echo "again: $(ours 2)"
ls -t /tmp/et-events | head -40 | while read -r file; do tail -1 "/tmp/et-events/$file"; done | awk '{print $2, $3, $4}' | sort | uniq -c
echo "== others"; ps -Ao pcpu,etime,comm | sort -rn | head -8; ipcs -a | tail -5; ps -A | wc -l
log show --last 15s --style compact --predicate 'process == "Electron" OR process == "launchservicesd" OR process == "runningboardd"' 2>/dev/null | tail -60 | cut -c1-220
exit 0
