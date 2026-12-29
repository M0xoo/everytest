set -u
cd "$GITHUB_WORKSPACE/compat/playwright/electron"
stop() { echo "NOTHING TESTED: $1"; tail -30 "$2"; exit 1; }
EFFECTS= node compare.mjs "$RUNNER_TEMP/now/everytest" 0 | grep 'judged differently'
[ -f example/tasks.spec.ts ] || stop 'the example is not there' playwright.config.ts
for build in main before now; do
  "$RUNNER_TEMP/$build/everytest" check --no-session -c own.config.ts > ours.txt 2>&1; echo "OWN $build: $(tail -1 ours.txt)"; grep -aE '✗|last:' ours.txt | head -5
done
# one round is what the comparison times: all tests of the example, one worker
round() { local began=$(perl -MTime::HiRes=time -e 'print time'); "$@" > round.txt 2>&1; grep -qE '[0-9]+ passed' round.txt || stop round round.txt; perl -MTime::HiRes=time -e 'printf "%.2f s", time - $ARGV[0]' "$began"; }
for turn in $(seq 40); do
  for build in main now; do
    took=$(round "$RUNNER_TEMP/$build/everytest" check --no-session --workers=1 tasks.spec.ts) || { echo "$took"; exit 1; }
    echo "ROUND $build $turn: $took $(tail -1 round.txt) $(grep -aE '^ *✗' round.txt | sed 's/.*› //' | tr '\n' ';')"
  done
  [ $((turn % 4)) = 0 ] && { took=$(round node_modules/.bin/playwright test --workers=1 tasks.spec.ts); echo "ROUND playwright $turn: $took $(grep -aE 'passed|failed|flaky' round.txt | tr -s ' \n' ' ')"; }
done
exit 0
