#!/bin/bash
# Trial only: when a double click gets lost, and where the windows of a shown app lie.
everytest=$1
cd "$(dirname "$0")/../../examples/desktop"
run() {
  local name=$1 grep=$2 times=$3 file=${4:-shown.spec.ts}
  rm -f /tmp/workbench-events.log
  osascript -l JavaScript ../../selftest/desktop/screen.js 600 > /tmp/seen.log & local watcher=$!
  sleep 1
  "$everytest" check --no-session --reporter=list --repeat-each="$times" --workers="${WORKERS:-2}" --grep="$grep" "$file" > /tmp/said.log 2>&1
  kill $watcher
  echo "=== $name: $(tail -5 /tmp/said.log | grep -E 'passed|failed' | tail -1)"
  python3 - <<'P'
import json
from collections import Counter
order, fronts, mice = Counter(), Counter(), set()
for line in open('/tmp/seen.log'):
    if not line.startswith('SEEN '): continue
    try: seen = json.loads(line[5:])
    except ValueError: continue
    fronts[seen['front']] += 1; mice.add(tuple(seen['mouse']))
    owners = [w['owner'] for w in seen['shown'] if w['level'] == 0 and w['owner'] in ('Workbench', 'TextEdit')]
    if 'Workbench' in owners: order['above' if owners[0] == 'Workbench' else 'behind'] += 1
print('  window of the app:', dict(order), '| in front:', dict(fronts), '| places of the mouse:', len(mice))
P
  grep -E 'Error|Received|Expected' /tmp/said.log | sort | uniq -c | head -8
  if grep -q '✗' /tmp/said.log; then
    echo "  events of one that failed, and of one that passed:"
    for number in $(cut -d' ' -f1 /tmp/workbench-events.log | sort | uniq -c | sort -n | awk '{print $2}' | sed -n '1p;$p'); do grep "^$number " /tmp/workbench-events.log | head -12; echo; done
    cut -d' ' -f1 /tmp/workbench-events.log | sort | uniq -c | awk '{print $1}' | sort | uniq -c | sed 's/^/  apps by number of events:/'
  fi
}
for load in idle busy; do
  if [ $load = busy ]; then for _ in 1 2 3 4; do yes > /dev/null & done; fi
  run "$load, as it is, double click" 'double clicks' 20
  SETTLE=1 run "$load, waits for the window to wake, double click" 'double clicks' 20
  SETTLE=1 UNHIDE=1 run "$load, hidden first and then shown, double click" 'double clicks' 20
  SETTLE=1 run "$load, everything, menus and drags repaired" '.' 4
  WORKERS=1 run "$load, nothing over it, double click" 'double clicks' 40
  WORKERS=4 run "$load, four apps over each other, double click" 'double clicks' 40
  run "$load, as it is, a crash" 'notices a crash' 100 notes.spec.ts
  ALIVE=1 run "$load, asks whether the app still answers, a crash" 'notices a crash' 100 notes.spec.ts
done
kill $(jobs -p) 2> /dev/null
true
