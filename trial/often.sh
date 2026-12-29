set -u
cd "$GITHUB_WORKSPACE/compat/playwright/electron"
EFFECTS= node compare.mjs "$RUNNER_TEMP/fixed/everytest" 0 | grep 'judged differently'
for workers in 4 1; do
  "$RUNNER_TEMP/fixed/everytest" check --no-session -c between.config.ts --repeat-each=100 --workers=$workers > saw-$workers.txt 2>&1
  tail -1 saw-$workers.txt
  echo "COUNT $workers workers: asked true $(grep -c 'SAW true' saw-$workers.txt), false $(grep -c 'SAW false' saw-$workers.txt), at the end false $(grep -c 'END false' saw-$workers.txt)"
  grep 'SAW false' saw-$workers.txt | head -25
  grep 'END false' saw-$workers.txt | grep -v 'SAW false' | head -8
  echo "GOOD ONES"; grep 'SAW true' saw-$workers.txt | grep -v 'END false' | head -8
done
