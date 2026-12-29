new=$1; old=$2; out=$3
reports() { ls ~/Library/Logs/DiagnosticReports | grep -c '^Notes'; }
echo mine > "$RUNNER_TEMP/mine.txt"; open -a TextEdit "$RUNNER_TEMP/mine.txt"; sleep 3
osascript -l JavaScript selftest/desktop/screen.js 900 > "$out/seen.log" 2>&1 & watcher=$!
sleep 1
begins() { name=$1; from=$(wc -l < "$out/seen.log"); before=$(reports); }
ends() {
  sleep "$1"
  python3 - "$name" "$out/seen.log" "$from" "$(($(reports) - before))" <<'P'
import json, sys
name, file, first, reports = sys.argv[1:]
seen = [json.loads(line[5:]) for line in open(file).readlines()[max(0, int(first) - 1):] if line.startswith('SEEN ')]
lost, since = [], None
for one in seen:
    away = one['front'] != 'TextEdit'
    if away and since is None: since, who = one['at'], one['front']
    if not away and since is not None: lost.append((one['at'] - since, who)); since = None
print(f'RESULT {name}: {reports} reports, the front lost {len(lost)} times: {lost} ms{", and not given back" if since else ""}')
for before, one in zip(seen, seen[1:]):
    if before['front'] != one['front']: print('  FRONT', one['at'], one['front'])
P
}
crashes() { (cd examples/desktop && "$1" check --no-session --workers=1 --repeat-each="$2" --grep 'notices a crash' notes.spec.ts | tail -1); }
export DIALOG_TRACE=$out/helper.log
begins 'new, the first crash of this Mac'; crashes "$new" 1; ends 45
for i in 1 2 3; do begins "new, alone $i"; crashes "$new" 1; ends 8; done
begins 'new, six in a row'; crashes "$new" 6; ends 12
cat "$out/helper.log" | sed 's/^/HELPER /' | head -200
sleep 50
notes=$PWD/examples/desktop/app/build/Notes.app/Contents/MacOS/Notes
cc -o "$RUNNER_TEMP/caught" trial/caught.c
begins 'the program itself, not by open'; "$notes" & pid=$!; sleep 4; ends 0
begins 'the same crashes'; kill -TRAP $pid; ends 8
begins 'the program itself, its crash comes to us'; "$RUNNER_TEMP/caught" "$notes" & sleep 4; ends 0
begins 'that crashes'; pkill -TRAP -x Notes; ends 8
begins 'main, alone'; crashes "$old" 1; ends 8
kill $watcher
