set -u
cd "$GITHUB_WORKSPACE/compat/playwright/electron"
bin=$RUNNER_TEMP
only='hears when the app is closed|looks at the window itself'
for build in main both; do for time in 1 2; do
  echo "$build:"; "$bin/$build/everytest" check --no-session -c own.config.ts own/idle.spec.ts 2>&1 | grep -aE 'IDLE|passed|failed'
done; done
(while sleep 5; do echo "$(date +%T) $(uptime | sed 's/.*load/load/') $(ps -Aro %cpu,comm | sed -n 2,4p | awk '{n=split($2,p,"/"); printf "%s %s, ", $1, p[n]}')"; done > "$bin/busy.txt") & busy=$!
for round in 1 2 3 4; do for build in main both; do
  "$bin/$build/everytest" check --no-session --repeat-each=75 --workers=1 --grep "$only" tasks.spec.ts 2>&1 | perl -MPOSIX=strftime -ne 'BEGIN { $| = 1 } print strftime("%T ", localtime), $_' > ours.txt
  echo "SLOW $build: $(tail -1 ours.txt)"
  grep -aE ' [✓✗] .*(ms|s)$' ours.txt | awk '{t=$NF; m=(t ~ /ms$/)?1:1000; sub(/m?s$/,"",t); print t*m}' | sort -n | awk '{a[NR]=$1; s+=$1} END {print "  ms: least " a[1] ", median " a[int((NR+1)/2)] ", 90 % " a[int(NR*0.9)] ", most " a[NR] ", sum " s}'
  grep -aE ' [✓✗] .* ([3-9]|[0-9]{2,})(\.[0-9])?s$' ours.txt | head -40
done; done
kill $busy
awk 'NR % 12 == 1' "$bin/busy.txt"
