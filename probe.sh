set -euo pipefail
here=$(cygpath -m "$PWD"); cd trial
npm install --no-audit --no-fund --no-save @playwright/test@1.66.1; npx playwright install --only-shell chromium
shell=$(find "$(cygpath -m "$LOCALAPPDATA")/ms-playwright" -name chrome-headless-shell.exe -type f); echo "$shell"
netsh int ipv4 show dynamicport tcp
powershell -NoProfile -Command "Get-NetTCPSetting | Select SettingName,AutoReusePortRangeStartPort,AutoReusePortRangeNumberOfPorts | Format-Table"
node server.mjs & sleep 2
unset CI GITHUB_ACTIONS
run() { # tool, round
  export SAID=$here/said-$1.txt; local began=$SECONDS code=0
  if [ $1 = playwright ]; then npx playwright test --workers 1 --reporter=dot > "$here/out.txt" 2>&1 || code=$?
  else EVERYTEST_CHROMIUM=$shell "$here/target/release/everytest.exe" check --no-session -j 1 > "$here/out.txt" 2>&1 || code=$?; fi
  [ $code = 0 ] || tail -c 1500 "$here/out.txt"
  echo "$1 $2: $((SECONDS - began)) s, code $code, waiting ports $(netstat -ano -p tcp | grep -c 'TIME_WAIT' || true), pages $(wc -l < "$SAID"), in use $(grep -c ADDRESS_IN_USE "$SAID" || true), not whole $(grep -vc '"12 ran, bad: "' "$SAID" || true)"
}
until [ $SECONDS -gt 780 ]; do round=$((${round:-0} + 1))
  if [ $((round % 2)) = 0 ]; then run playwright $round; run everytest $round; else run everytest $round; run playwright $round; fi
done
for tool in everytest playwright; do echo "== $tool"; grep -v '"12 ran, bad: "' "$here/said-$tool.txt" | sort | uniq -c | sort -rn | head -20 || true; done
