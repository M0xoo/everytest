set -u
cd "$GITHUB_WORKSPACE/compat/playwright/electron"
bin=$RUNNER_TEMP
only='hears when the app is closed|looks at the window itself'
EFFECTS= node compare.mjs "$bin/both/everytest" 0 | grep 'judged differently'
app=$PWD/node_modules/electron/dist/$(cat node_modules/electron/path.txt)
for round in 1 2 3; do for build in main both; do
  uptime | sed 's/.*load/load/'
  ALONE=1 perl -MTime::HiRes=time -e '$t=time; system @ARGV; printf "the app alone %.2f s\n", time-$t' "$app" "$PWD/example/app" 2> /dev/null | grep alone
  "$bin/$build/everytest" check --no-session --repeat-each=40 --workers=1 --grep "$only" tasks.spec.ts > ours.txt 2>&1
  echo "SLOW $build: $(tail -1 ours.txt)"
  grep -aE '^  [✓✗] .*(ms|s)$' ours.txt | awk '{t=$NF; m=(t ~ /ms$/)?1:1000; sub(/m?s$/,"",t); print t*m}' | sort -n | awk '{a[NR]=$1} END {print "  ms: least " a[1] ", median " a[int((NR+1)/2)] ", 90 % " a[int(NR*0.9)] ", most " a[NR]}'
  grep -aE '^  [✓✗] ' ours.txt | awk '{print $NF}' | tr '\n' ' ' | cut -c1-900; echo
done; done
