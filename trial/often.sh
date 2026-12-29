set -u
cd "$GITHUB_WORKSPACE/compat/playwright/electron"
bin=$RUNNER_TEMP
only='hears when the app is closed|looks at the window itself'
if [ "$1" = times ]; then
  for round in 1 2; do for build in main both; do echo "TIMES $build"; node compare.mjs "$bin/$build/everytest" 5 | tail -30; done; done
  exit 0
fi
EFFECTS= node compare.mjs "$bin/both/everytest" 0 | grep 'judged differently'
why() { grep -aE "^    [A-Za-z.]*\(.*(: |failed)|^    Expected|^    Received|at own.*:[0-9]+:|^    Error" "$1" | sort | uniq -c | head; }
for build in main window both; do
  "$bin/$build/everytest" check --no-session -c own.config.ts own/between.spec.ts own/windows.spec.ts > own.txt 2>&1; echo "OWN $build: $(tail -1 own.txt)"; grep -a '✓\|✗' own.txt | sort -u; why own.txt
done
for build in main window both; do
  "$bin/$build/everytest" check --no-session --workers=4 -c own.config.ts own/stays.spec.ts > stays.txt 2>&1; echo "STAYS $build, 4 workers: $(tail -1 stays.txt)"; why stays.txt
done
for workers in 4 1; do for build in main window both; do
  "$bin/$build/everytest" check --no-session --repeat-each=75 --workers=$workers --grep "$only" tasks.spec.ts > ours.txt 2>&1
  echo "OFTEN $build, $workers workers: $(tail -1 ours.txt)"; why ours.txt
done; done
