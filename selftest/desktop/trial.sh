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
  grep -E 'Error|Received|Expected|cannot tell' /tmp/said.log | sort | uniq -c | head -8
  if grep -q '✗' /tmp/said.log; then
    echo "  events of one that failed, and of one that passed:"
    for number in $(cut -d' ' -f1 /tmp/workbench-events.log | sort | uniq -c | sort -n | awk '{print $2}' | sed -n '1p;$p'); do grep "^$number " /tmp/workbench-events.log | head -16; echo; done
    cut -d' ' -f1 /tmp/workbench-events.log | sort | uniq -c | awk '{print $1}' | sort | uniq -c | sed 's/^/  apps by number of events:/'
  fi
}
started=$SECONDS
double='double clicks'
drags='drags to one place'
for wake in main active key 'active settle' 'active alone' 'active key settle'; do
  WAKE=$wake run "idle, told: $wake, double click" "$double" 6
done
for drag in never once 'once rest'; do
  WAKE='active settle' DRAG=$drag run "idle, active, waits: $drag, drag" "$drags" 6
  WAKE='' DRAG=$drag run "idle, as it is, waits: $drag, drag" "$drags" 6
done
WAKE='active settle' DRAG=once run "idle, active, everything" '.' 4
WAKE='active settle' WORKERS=1 run "idle, active, nothing over it" "$double" 30
WAKE='active settle' WORKERS=4 run "idle, active, four apps over each other" "$double" 40
for _ in 1 2 3 4; do yes > /dev/null & done
WAKE='active settle' DRAG=once run "busy, active, everything" '.' 6
run "busy, as it is, a crash" 'notices a crash' 100 notes.spec.ts
ALIVE=1 run "busy, asks whether the app still answers, a crash" 'notices a crash' 100 notes.spec.ts
kill $(jobs -p) 2> /dev/null
echo "all of it took $((SECONDS - started)) s"
true
