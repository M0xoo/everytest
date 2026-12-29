set -u
cd "$(dirname "$0")/.."
osascript -l JavaScript selftest/desktop/screen.js 1100 > "$RUNNER_TEMP/seen" 2>&1 &
run() { # build, folder, what
  build=$1 folder=$2; shift 2
  (cd "$folder" && NO_COLOR=1 "$RUNNER_TEMP/$build/everytest" check --no-session "$@") > "$RUNNER_TEMP/out" 2>&1
  [ $build = main ] && ! [ -e "$RUNNER_TEMP/first" ] && cp "$RUNNER_TEMP/out" "$RUNNER_TEMP/first" && head -90 "$RUNNER_TEMP/first"
  echo "RESULT $build $* | $(grep -aE ' (passed|failed) ?\(|^  [0-9]+ (passed|failed)' "$RUNNER_TEMP/out" | tail -1)"
  grep -aE 'still going|TimeoutError|focused\]|did not|takes the focus|error|Error' "$RUNNER_TEMP/out" | sort | uniq -c | head -12
}
for round in 1 2 3; do for build in main fixed; do run $build selftest/desktop/suites front.spec.ts --repeat-each=5 --workers=1; done; done
cat "$RUNNER_TEMP/out"
echo "FRONT"; grep -a -o '"front":"[^"]*"' "$RUNNER_TEMP/seen" | uniq | sort | uniq -c
grep -aq 'Workbench.app: ' "$RUNNER_TEMP/out" && { cat "$RUNNER_TEMP/out"; exit 1; }
exit 0
