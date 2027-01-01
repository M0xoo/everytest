#!/bin/bash
# When the app was touched and what its screen showed meanwhile, with both tools.
set -uo pipefail
out=$PWD/clock; mkdir -p "$out/flows"
app=dev.everytest.effects
adb install -r "$RUNNER_TEMP/effects.apk" > /dev/null
adb logcat -G 4M
for mode in flashes ticks; do
  adb shell am force-stop $app; adb shell am start -W -n $app/.Effects --es $mode yes > /dev/null
  sleep 2
  for i in 1 2 3 4 5 6 7 8; do adb exec-out screencap -p > "$out/$mode-$i.png"; echo "$mode $i $(date +%s.%N | cut -c1-14) $(md5sum < "$out/$mode-$i.png")"; done
  adb shell dumpsys gfxinfo $app | grep -E 'Total frames|Janky frames:'
done | tee "$out/screens.txt"
head="appId: $app
---"
launch() { printf -- '- launchApp: {arguments: {%s: "yes"}}\n' "$1"; }
{ echo "$head"; launch ticks; printf -- '- swipe: {start: "50%%,50%%", end: "50%%,60%%", waitToSettleTimeoutMs: 29000}\n- tapOn: Tap me\n'; } > "$out/flows/swipe.yaml"
{ echo "$head"; launch ticks; printf -- '- tapOn: Tap me\n- waitForAnimationToEnd: {timeout: 40000}\n- tapOn: Tap me\n'; } > "$out/flows/still.yaml"
{ echo "$head"; launch flashes; printf -- '- tapOn: Tap me\n- waitForAnimationToEnd: {timeout: 40000}\n- tapOn: Tap me\n'; } > "$out/flows/picture.yaml"
for part in 10 100; do
  { echo "$head"; printf -- '- launchApp\n- scrollUntilVisible: {element: Row 25, visibilityPercentage: %s, timeout: 60000}\n' $part; } > "$out/flows/part$part.yaml"
done
for flow in swipe still picture part10 part100; do
  for tool in Maestro EveryTest; do
    adb shell pm clear $app > /dev/null; adb shell input keyevent KEYCODE_HOME; adb logcat -c
    began=$(date +%s)
    if [ $tool = Maestro ]; then "$RUNNER_TEMP/maestro/cli/maestro/bin/maestro" --device emulator-5554 test "$out/flows/$flow.yaml" > "$out/$flow-$tool.txt" 2>&1
    else target/release/everytest check --no-session --platform android --device emulator-5554 "$out/flows/$flow.yaml" > "$out/$flow-$tool.txt" 2>&1; fi
    echo "=== $flow $tool: exit $?, $(($(date +%s) - began)) s"
    adb logcat -d -v time -s Effects:I | grep -v '^---' | sed -E 's/^([^ ]+ [^ ]+).*(\{.*)$/\1 \2/' | tee "$out/$flow-$tool.log" |
      /usr/bin/python3 -c "
import json,sys
last={}
for line in sys.stdin:
    day,at,said=line.split(' ',2)
    try: now=json.loads(said)
    except ValueError: continue
    new={k:v for k,v in now.items() if last.get(k)!=v and k in ('waited','taps','touches','scrolled','starts','arguments')}
    print(at,new); last=now" | tail -30
  done
done
cp -r ~/.maestro/tests "$out/maestro" 2> /dev/null
tail -5 "$out"/*-EveryTest.txt
