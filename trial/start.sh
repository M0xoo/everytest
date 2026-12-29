set -u
cd "$(dirname "$0")/.."
apps=$PWD/examples/desktop/app/build
clang -fobjc-arc -framework AppKit -framework ApplicationServices trial/start.m -o "$RUNNER_TEMP/start"
stub=$RUNNER_TEMP/Stub.app; mkdir -p "$stub/Contents/MacOS"; cp "$RUNNER_TEMP/start" "$stub/Contents/MacOS/Stub"
sed 's/Notes/Stub/g; s/notes/stub/g' examples/desktop/app/Info.plist > "$stub/Contents/Info.plist"; codesign --force --sign - "$stub"
echo mine > "$RUNNER_TEMP/mine.txt"
for round in 1 2 3 4 5; do for way in spawn hide stub; do for app in Notes Workbench; do
  open -a TextEdit "$RUNNER_TEMP/mine.txt"; sleep 1
  "$RUNNER_TEMP/start" $way "$apps/$app.app" "$stub"; cat /tmp/stub.log 2> /dev/null; : > /tmp/stub.log
done; done; done
for way in spawn stub open; do "$RUNNER_TEMP/start" $way /System/Applications/Calculator.app "$stub"; done
for round in 1 2 3; do
  osascript -e 'tell application "System Events" to tell process "UserNotificationCenter" to click button "Ignore" of window 1' > /dev/null 2>&1
  open -a TextEdit "$RUNNER_TEMP/mine.txt"; sleep 2
  "$RUNNER_TEMP/start" open "$apps/Notes.app"
done
