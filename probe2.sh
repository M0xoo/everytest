set -euo pipefail
here=$(cygpath -m "$PWD"); cd trial
npm install --no-audit --no-fund --no-save @playwright/test@1.66.1; npx playwright install --only-shell chromium
shell=$(find "$(cygpath -m "$LOCALAPPDATA")/ms-playwright" -name chrome-headless-shell.exe -type f); echo "$shell"
netsh int ipv4 show dynamicport tcp
powershell -NoProfile -Command "Get-NetTCPSetting | Select SettingName,AutoReusePortRangeStartPort,AutoReusePortRangeNumberOfPorts | Format-Table"
node server.mjs & sleep 2
unset CI GITHUB_ACTIONS

if [ "$1" = 1 ]; then # the new test, each way
  cd "$here/compat/playwright/conformance"; npm install --ignore-scripts --no-audit --no-fund --no-package-lock > /dev/null
  for i in 1 2 3; do (cd features && npx playwright test local-ports --reporter=line 2>&1 | tail -8); done; echo "^ spec, playwright"
  for which in new old; do for i in 1 2 3; do (cd features && EVERYTEST_CHROMIUM=$shell "$here/$which/everytest.exe" check --no-session local-ports 2>&1 | head -12) || true; done; echo "^ spec, $which"; done
  cd "$here/trial"
fi
run() { # program, round
  export SAID=$here/said-$1.txt; local began=$SECONDS code=0
  EVERYTEST_CHROMIUM=$shell "$here/$1/everytest.exe" check --no-session -j 1 > "$here/out.txt" 2>&1 || code=$?
  [ $code = 0 ] || tail -c 1500 "$here/out.txt"
  echo "$1 $2: $((SECONDS - began)) s, code $code, waiting ports $(netstat -ano -p tcp | grep -c 'TIME_WAIT' || true), pages $(wc -l < "$SAID"), in use $(grep -c ADDRESS_IN_USE "$SAID" || true), not whole $(grep -vc '"12 ran, bad: "' "$SAID" || true)"
}
until [ $SECONDS -gt 840 ]; do round=$((${round:-0} + 1))
  if [ $((round % 2)) = 0 ]; then run old $round; run new $round; else run new $round; run old $round; fi
done
for which in new old; do echo "== $which"; grep -v '"12 ran, bad: "' "$here/said-$which.txt" | sort | uniq -c | sort -rn | head -20 || true; done
