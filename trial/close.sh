set -u
cd "$GITHUB_WORKSPACE/compat/playwright/conformance/features"
one() { "$@" > "$RUNNER_TEMP/log.txt" 2>&1; grep -q CLOSE "$RUNNER_TEMP/log.txt" || { echo "NOTHING TESTED"; tail -30 "$RUNNER_TEMP/log.txt"; exit 1; }; grep -aE 'CLOSE|passed|failed' "$RUNNER_TEMP/log.txt"; }
for round in 1 2 3; do
  for build in before fixed; do echo "$build:"; one "$RUNNER_TEMP/$build/everytest" check --no-session --reporter=list --workers=1 close-times.spec.ts; done
  echo "Playwright:"; one npx playwright test --reporter=list --workers=1 close-times
done
for build in before fixed before fixed; do
  start=$(date +%s.%N)
  "$RUNNER_TEMP/$build/everytest" check --no-session --reporter=list --retries=0 --workers=8 --repeat-each=300 --grep 'plays back a' har-more.spec.ts > "$RUNNER_TEMP/log.txt" 2>&1
  echo "BLOCK $build: $(tail -1 "$RUNNER_TEMP/log.txt")"
  for mark in ✓ ✗; do grep -aE "^ +$mark .*(ms|s)\$" "$RUNNER_TEMP/log.txt" | awk '{t=$NF; m=(t ~ /ms$/)?1:1000; sub(/m?s$/,"",t); print t*m}' | sort -n | awk -v mark=$mark '{a[NR]=$1; s+=$1; if ($1>1000) l++} END {if (NR) print "  " mark " " NR ": median " a[int((NR+1)/2)] ", 90 % " a[int(NR*0.9)] ", most " a[NR] ", mean " int(s/NR) ", over 1 s: " l+0}'; done
done
