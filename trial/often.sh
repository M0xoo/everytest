set -u
cd "$GITHUB_WORKSPACE/compat/playwright/electron"
bin=$RUNNER_TEMP
only='hears when the app is closed|looks at the window itself'
stop() { echo "NOTHING TESTED: $1"; tail -30 "$2"; exit 1; }
ran() { grep -qE '[0-9]+ passed' "$1" || stop "$2" "$1"; }
EFFECTS= node compare.mjs "$bin/both/everytest" 0 | grep 'judged differently'
[ -f example/tasks.spec.ts ] || stop 'the example is not there' playwright.config.ts
for build in main both; do for time in 1 2; do
  "$bin/$build/everytest" check --no-session -c own.config.ts own/idle.spec.ts > idle.txt 2>&1; grep -q IDLE idle.txt || stop idle idle.txt
  echo "$build:"; grep -aE 'IDLE|passed|failed' idle.txt
done; done
for build in main both; do
  "$bin/$build/everytest" check --no-session -c own.config.ts own/between.spec.ts own/windows.spec.ts > ours.txt 2>&1
  echo "OWN $build: $(tail -1 ours.txt)"
  "$bin/$build/everytest" check --no-session --workers=4 -c own.config.ts own/stays.spec.ts > ours.txt 2>&1; ran ours.txt stays
  echo "STAYS $build, 4 workers: $(tail -1 ours.txt)"
done
[ "$(uname)" = Linux ] && rounds=1 || rounds='1 2 3 4'
(while sleep 5; do echo "$(date +%T) $(uptime | sed 's/.*load/load/') $(ps -Ao pcpu,comm | sort -rn | head -3 | awk '{n=split($2,p,"/"); printf "%s %s, ", $1, p[n]}')"; done > "$bin/busy.txt") & busy=$!
for round in $rounds; do for build in main both; do
  "$bin/$build/everytest" check --no-session --repeat-each=75 --workers=1 --grep "$only" tasks.spec.ts 2>&1 | perl -MPOSIX=strftime -ne 'BEGIN { $| = 1 } print strftime("%T ", localtime), $_' > ours.txt; ran ours.txt often
  echo "SLOW $build: $(tail -1 ours.txt)"
  grep -aE ' [✓✗] .*(ms|s)$' ours.txt | awk '{t=$NF; m=(t ~ /ms$/)?1:1000; sub(/m?s$/,"",t); print t*m}' | sort -n | awk '{a[NR]=$1; s+=$1} END {print "  ms: least " a[1] ", median " a[int((NR+1)/2)] ", 90 % " a[int(NR*0.9)] ", most " a[NR] ", sum " s}'
  grep -aE ' [✓✗] .* ([3-9]|[0-9]{2,})(\.[0-9])?s$' ours.txt | head -40
done; done
kill $busy
awk 'NR % 12 == 1' "$bin/busy.txt"
exit 0
