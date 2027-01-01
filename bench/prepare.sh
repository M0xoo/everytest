#!/bin/sh
# Makes one copy of the suite per tool, all driving the same browser build.
# usage: prepare.sh <empty folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"
cd "$1"
for tool in playwright flashwright everytest; do
  mkdir "$tool"
  cp -R "$here/todomvc/tests" "$here/todomvc/bench.config.ts" "$tool"
  echo '{ "private": true }' > "$tool/package.json"
done
(cd playwright && npm install --ignore-scripts --no-audit --no-fund -D @playwright/test@1.66.1)
(cd flashwright && npm install --ignore-scripts --no-audit --no-fund -D @playwright/test@npm:flashwright-test@1.64.1-flashwright.20)
(cd playwright && npx playwright install --with-deps --only-shell chromium)

# Flashwright expects an older build; the same browser for everyone keeps the comparison fair.
builds=$(cd playwright && node -p "require('@playwright/test').chromium.executablePath().replace(/.chromium-.*/, '')")
shell=$(find "$builds" -type f -name chrome-headless-shell | sort | tail -n 1)
sed "s#\.\.\.devices\['Desktop Chrome'\]#&, launchOptions: { executablePath: '$shell' }#" \
  "$here/todomvc/bench.config.ts" > flashwright/bench.config.ts
# Its warm session belongs to a folder and one isolation mode; sharing the folder would restart it every time.
cp -R flashwright flashwright-strict
