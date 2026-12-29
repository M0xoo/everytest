set -u
root=$GITHUB_WORKSPACE; bin=$RUNNER_TEMP; mkdir -p /tmp/et-events /tmp/et-samples
cd "$root/compat/playwright/electron"
stop() { echo "NOTHING TESTED: $1"; tail -30 "$2"; exit 1; }
EFFECTS= node compare.mjs "$bin/both/everytest" 0 | grep 'judged differently'
[ -f example/app/main.js ] || stop 'the example is not there' playwright.config.ts
cat "$root/trial/events.js" >> example/app/main.js
isMac=false; [ "$(uname)" = Darwin ] && isMac=true
$isMac && swiftc -o "$bin/screen" "$root/trial/screen.swift"
screen() { $isMac && "$bin/screen"; }
# what an app does that has not ended for more than 5 s
watch() {
  while sleep 1; do
    ps -Ao pid=,etime=,command= | grep 'example/app' | grep -v -e '--type=' -e grep -e everytest | while read -r pid time _; do
      seconds=$((10#${time##*:})); [ "$seconds" -ge 5 ] && [ ! -e "/tmp/et-samples/$pid" ] && [ "$(ls /tmp/et-samples | wc -l)" -lt 4 ] && sample "$pid" 1 -file "/tmp/et-samples/$pid" > /dev/null 2>&1
    done
  done
}
if $isMac; then watch & watcher=$!; fi
all() {
  echo "== $1, $(date +%T), $(screen)"
  for build in main window script both; do
    TIMES=$2 perl -e 'alarm 150; exec @ARGV' "$bin/$build/everytest" check --no-session -c own.config.ts own/ends.spec.ts > ours.txt 2>&1
    grep -aE 'CLOSE|passed|failed' ours.txt | sed "s/^/$build: /"
    grep -q CLOSE ours.txt || tail -15 ours.txt
    grep -q CLOSE ours.txt && ran=1
  done
}
ran=
all 'as it is' 5
if $isMac; then
  sudo pmset displaysleepnow; sleep 4; all 'display asleep' 5
  caffeinate -u -t 3; all 'awake again' 5
  open -a ScreenSaverEngine; sleep 4; all 'screen saver' 5
  killall ScreenSaverEngine; sleep 2; all 'without it' 3
  end=$((SECONDS + 720)); while [ $SECONDS -lt $end ]; do all 'time goes by' 5; done
  kill $watcher
fi
[ -n "$ran" ] || stop ends ours.txt
for file in $(ls -S /tmp/et-samples | head -3); do echo "== sample $file"; grep -n -A45 'Call graph' "/tmp/et-samples/$file" | cut -c1-190; echo "events:"; tail -60 "/tmp/et-events/$file.txt"; done
one=$(ls /tmp/et-events | head -1); echo "== events of an app: "; tail -20 "/tmp/et-events/$one"
exit 0
