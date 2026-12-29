everytest=$1; out=$2
now() { perl -MTime::HiRes=time -e 'printf "%d", time*1000'; }
phase() { echo "WHO $(now) === $*" >> "$out/who.log"; }
crash() { phase "$1"; (cd examples/desktop && "$everytest" check --no-session --workers=1 --repeat-each="$2" --grep 'notices a crash' notes.spec.ts | tail -1); sleep 6; }
sw_vers -productVersion
echo "DialogType: $(defaults read com.apple.CrashReporter DialogType 2>&1 | tail -1)"
echo 2000 > /tmp/stays
osascript -l JavaScript trial/who.js "$out" >> "$out/who.log" 2>&1 & watcher=$!
sleep 1
phase 'nothing of ours has run yet'; sleep 15
phase 'the tests without the crash'
(cd examples/desktop && "$everytest" check --no-session --grep-invert 'notices a crash' | tail -1); sleep 10
phase 'TextEdit opens'
echo mine > "$RUNNER_TEMP/mine.txt"; open -a TextEdit "$RUNNER_TEMP/mine.txt"; sleep 10
for i in 1 2 3 4; do crash "crash $i, TextEdit in front" 1; done
echo 0 > /tmp/stays
for i in 5 6 7 8; do crash "crash $i, answered at once" 1; done
phase 'four crashes in a row'; crash 'in a row' 4
phase 'the end'; kill $watcher || true
cat "$out/who.log"
echo '--- what the system says'
log show --last boot --style compact --predicate '(process == "ReportCrash" AND (eventMessage CONTAINS "user visible" OR eventMessage CONTAINS "shouldDisplay" OR eventMessage CONTAINS "DialogMode")) OR process == "UserNotificationCenter"' 2>/dev/null | cut -c1-260 | tail -120
ls ~/Library/Logs/DiagnosticReports | tail -30
