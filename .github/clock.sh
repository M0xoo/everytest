#!/bin/bash
# What Maestro does with a row that is half in sight when all of it has to be.
set -uo pipefail
app=dev.everytest.effects
for part in 10 100; do
  printf 'appId: %s\n---\n- launchApp\n- scrollUntilVisible: {element: Row 28, visibilityPercentage: %s, timeout: 60000}\n' $app $part > "$RUNNER_TEMP/part$part.yaml"
  adb shell pm clear $app > /dev/null; adb logcat -c
  "$RUNNER_TEMP/maestro/cli/maestro/bin/maestro" --device emulator-5554 test "$RUNNER_TEMP/part$part.yaml" > /dev/null 2>&1
  echo "Maestro at $part: exit $?, $(adb logcat -d -v raw -s Effects:I | grep -o '"scrolled":[0-9]*' | tail -1)"
done
grep -rhE "Element bounds|Visibility Percent|PercentageNorm" ~/.maestro/tests --include=maestro.log | sort -u | tail -12
