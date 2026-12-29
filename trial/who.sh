everytest=$1; out=$2
now() { perl -MTime::HiRes=time -e 'printf "%d", time*1000'; }
phase() { echo "WHO $(now) === $*" >> "$out/who.log"; }
run() { (cd examples/desktop && "$everytest" check --no-session "$@" 2>&1) | perl -MTime::HiRes=time -ne 'BEGIN{$|=1} printf "WHO %d     %s", time*1000, $_ if /^  (✓|✗)|passed|failed/' >> "$out/who.log"; }
crash() { phase "$1, [$ET_SET]"; run --workers=1 --grep 'notices a crash' notes.spec.ts; sleep "$2"; }
type=ApplicationType=UIElement; stay=allowedtobecomefrontmost=false
echo 0 > /tmp/stays
osascript -l JavaScript trial/who.js "$out" >> "$out/who.log" 2>&1 & watcher=$!
sleep 1
for ET_SET in "" "$type" "$stay" "$type $stay"; do
  export ET_SET; phase "Finder in front, one worker, [$ET_SET]"; run --workers=1 shown.spec.ts workbench.spec.ts; sleep 2
done
echo mine > "$RUNNER_TEMP/mine.txt"; open -a TextEdit "$RUNNER_TEMP/mine.txt"; sleep 3
export ET_SET=""; crash 'the first' 30
for ET_SET in "" "$type" "$stay" "$type $stay"; do
  export ET_SET; for i in 1 2 3 4; do crash "crash $i" 5; done
done
export ET_SET=""; crash 'again as it is' 6
for ET_SET in "$type" "$type $stay" ""; do
  export ET_SET; phase "all, TextEdit in front, [$ET_SET]"; run; sleep 4
done
phase 'the end'; kill $watcher || true
cat "$out/who.log"
sort /tmp/et-set.log | uniq -c | sort -rn | cut -c1-400 | head -60
