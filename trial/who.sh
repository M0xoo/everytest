everytest=$1; out=$2; apps=$PWD/examples/desktop/app/build
now() { perl -MTime::HiRes=time -e 'printf "%d", time*1000'; }
phase() { echo "WHO $(now) === $*" >> "$out/who.log"; echo "=== $*"; }
pids() { pgrep -x Notes; }
type() { lsappinfo info -app "$1" | grep -oE 'type="[A-Za-z]*"|\(in front\)|hidden' | tr '\n' ' '; echo; }
crash() { kill -TRAP "$1"; sleep "${2:-6}"; }
echo 0 > /tmp/stays
osascript -l JavaScript trial/who.js "$out" >> "$out/who.log" 2>&1 & watcher=$!
sleep 1
tests() { phase "$1"; (cd examples/desktop && "$everytest" check --no-session --workers=1 --grep 'double clicks|answers dialogs' shown.spec.ts workbench.spec.ts | tail -1); sleep 2; }
tests 'Finder as it is after the start'
osascript -e 'tell application "Finder" to activate'; sleep 1
tests 'Finder made active, no window'
open "$RUNNER_TEMP"; sleep 2
tests 'Finder with a window'
echo mine > "$RUNNER_TEMP/mine.txt"; open -a TextEdit "$RUNNER_TEMP/mine.txt"; sleep 3
phase 'control: open -n -g -j, then a crash'
open -n -g -j "$apps/Notes.app"; sleep 2; pid=$(pids); type "$pid"; crash "$pid" 30
for how in '-app PID applicationtype=UIElement' 'PID applicationtype=UIElement' 'PID -uielement' '-app PID LSApplicationTypeKey=UIElement' 'PID kLSApplicationTypeKey=UIElement' 'PID allowedtobecomefrontmost=false'; do
  phase "setinfo $how"
  open -n -g -j "$apps/Notes.app"; sleep 2; pid=$(pids)
  lsappinfo setinfo ${how//PID/$pid}; echo "answers $?"; type "$pid"; crash "$pid"
done
phase 'setinfo as root'
open -n -g -j "$apps/Notes.app"; sleep 2; pid=$(pids); sudo lsappinfo setinfo "$pid" applicationtype=UIElement; echo "answers $?"; type "$pid"; crash "$pid"
exe=$apps/Notes.app/Contents/MacOS/Notes
for how in "-uielement launchedhidden=true" "applicationtype=UIElement" "kLSApplicationTypeKey=UIElement kLSLaunchModifierLaunchedHiddenKey=true" "kLSLaunchModifierDoNotMakeFrontmostWhenReadyKey=true launchedhidden=true"; do
  phase "launch $how"
  lsappinfo launch $how execpath="$exe" "$apps/Notes.app"; echo "answers $?"; sleep 3; pid=$(pids)
  if [ -n "$pid" ]; then type "$pid"; crash "$pid"; else echo 'it does not run'; fi
done
kill $watcher; sleep 1
phase 'answered by a native program'
"$out/../fast" 32 & fast=$!; sleep 1
for i in 1 2 3 4; do open -n -g -j "$apps/Notes.app"; sleep 2; crash "$(pids)" 5; done
wait $fast
cat "$out/who.log"
