set -u
say() { found=$(grep -aE '^ *[0-9]+ (passed|failed|flaky)|[0-9]+ failed, |[0-9]+ passed \(' "$2" | tr -s ' \n' ' '); echo "RESULT $1: $found"; [ -n "$found" ] || { tail -20 "$2"; exit 1; }
  grep -aE 'Error:|Expected:|Received:' "$2" | cut -c1-900 | sed 's/localhost:[0-9]*/site/g' | sort | uniq -c | sort -rn | head -6
  grep -aE '^ +✓ .*(ms|s)$' "$2" | awk '{t=$NF; m=(t ~ /ms$/)?1:1000; sub(/m?s$/,"",t); print t*m}' | sort -n | awk '{a[NR]=$1; s+=$1; if ($1>1000) l++} END {print "   ms: median " a[int((NR+1)/2)] ", 90 % " a[int(NR*0.9)] ", 99 % " a[int(NR*0.99)] ", most " a[NR] ", mean " int(s/NR) ", over 1 s: " l+0}'; }
log=$RUNNER_TEMP/log.txt
cd "$GITHUB_WORKSPACE/compat/playwright/conformance/features"
for round in 1 2; do for build in before fixed; do
  check() { "$RUNNER_TEMP/$build/everytest" check --no-session --reporter=list --retries=0 "$@" > "$log" 2>&1; }
  check har-more.spec.ts --grep 'plays back a' --workers=8 --repeat-each=300; say "$build, as it is, plays back" "$log"
done; done
cd "$GITHUB_WORKSPACE/selftest/core"
for build in before fixed; do
  other=before; [ $build = before ] && other=fixed
  EVERYTEST_UNDER_TEST=$RUNNER_TEMP/$build/everytest "$RUNNER_TEMP/$other/everytest" check --no-session --reporter=list --retries=0 --repeat-each=10 --grep 'an archive has' > "$log" 2>&1; say "$build, the self-test" "$log"
done
cd "$GITHUB_WORKSPACE/compat/playwright/conformance"; node features.mjs "$RUNNER_TEMP/fixed/everytest" | tail -5
exit 0
