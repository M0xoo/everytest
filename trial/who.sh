new=$1; old=$2; out=$3
echo mine > "$RUNNER_TEMP/mine.txt"; open -a TextEdit "$RUNNER_TEMP/mine.txt"; sleep 3
osascript -l JavaScript selftest/desktop/screen.js 600 > "$out/seen.log" 2>&1 & watcher=$!
sleep 1
crashes() {
  from=$(wc -l < "$out/seen.log"); before=$(ls ~/Library/Logs/DiagnosticReports | grep -c '^Notes')
  (cd examples/desktop && "$2" check --no-session --workers="$4" --repeat-each="$3" --grep 'notices a crash' notes.spec.ts | tail -1)
  for i in $(seq 60); do [ "$(ls ~/Library/Logs/DiagnosticReports | grep -c '^Notes')" -gt "$before" ] && break; sleep 1; done; sleep 8
  python3 - "$1" "$out/seen.log" "$from" "$(($(ls ~/Library/Logs/DiagnosticReports | grep -c '^Notes') - before))" <<'P'
import json, sys
name, file, first, reports = sys.argv[1:]
seen = [json.loads(line[5:]) for line in open(file).readlines()[int(first):] if line.startswith('SEEN ')]
lost, since, shown = [], None, 0
for one in seen:
    away = one['front'] != 'TextEdit'
    if away and since is None: since = one['at']
    if not away and since is not None: lost.append(one['at'] - since); since = None
    shown += any(window['owner'] == 'UserNotificationCenter' for window in one['shown'])
print(f'RESULT {name}: {reports} reports, the front lost {len(lost)} times for {lost} ms{", and not given back" if since else ""}; the dialog in {shown} of {len(seen)} records; it is still there: {any(w["owner"] == "UserNotificationCenter" for w in seen[-1]["shown"]) if seen else "?"}')
P
}
crashes 'new, the first crash of this Mac' "$new" 1 1
crashes 'new, one after another' "$new" 12 1
crashes 'new, four at once' "$new" 12 4
ps -axo etime,command | grep '[i]gnore-crash-of' | head -30 | sed 's/^/HELPER /'
sleep 62; echo "HELPERS after a minute: $(pgrep -f 'ignore-crash-of' | wc -l)"
crashes 'main, one after another' "$old" 4 1
osascript -e 'tell application "System Events" to tell process "UserNotificationCenter" to click button "Ignore" of windows' || true
kill $watcher
