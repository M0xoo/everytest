set -u
cd "$GITHUB_WORKSPACE/compat/playwright/electron"
bin=$RUNNER_TEMP
only='hears when the app is closed|looks at the window itself'
# it copies the example first
EFFECTS= node compare.mjs "$bin/fixed/everytest" 0 | grep 'judged differently'
for build in main fixed; do
  "$bin/$build/everytest" check --no-session -c between.config.ts > between-$build.txt 2>&1; echo "BETWEEN $build: $(tail -1 between-$build.txt)"; grep -A3 'Expected' between-$build.txt | head -5
done
npx playwright test --reporter=list -c between.config.ts > between-theirs.txt 2>&1; echo "BETWEEN playwright: $(tail -1 between-theirs.txt)"; grep -A2 'Expected' between-theirs.txt | head -5
for workers in 4 1; do for build in main fixed; do
  "$bin/$build/everytest" check --no-session --repeat-each=75 --workers=$workers --grep "$only" tasks.spec.ts > ours-$build-$workers.txt 2>&1
  echo "OFTEN $build, $workers workers: $(tail -1 ours-$build-$workers.txt)"
  grep -aE '^    [A-Za-z.]*\(.*(: |failed)|^    Expected|^    Received' ours-$build-$workers.txt | sort | uniq -c | head
done; done
grep -h -A25 '^  ✗ .*›' ours-fixed-*.txt | grep -v 'ms$' | head -80
echo "TIMES before"; node compare.mjs "$bin/main/everytest" 6 | tail -30
echo "TIMES after"; node compare.mjs "$bin/fixed/everytest" 6 | tail -30
