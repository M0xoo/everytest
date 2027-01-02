# As a user: preview 3 by the public line, an update to the build under trial, the first test of the guide, and back.
set -euo pipefail
work=$(mktemp -d); dist=$PWD/target/dist; repo=$PWD
mkdir -p "$work/releases/download/preview" "$work/shop/tests"
cp "$dist"/everytest-*.tar.gz "$work/releases/download/preview"
{ echo "# This is a preview of commit $TRIED of today, not a release: things will change."; cat "$dist/SHA256SUMS"; } >"$work/releases/download/preview/SHA256SUMS"
case $(uname) in
  MINGW* | MSYS*)
    home=$(cygpath "$USERPROFILE"); ours=$(cygpath -w "$work/releases"); script=$(cygpath -w "$repo/install.ps1")
    public() { powershell -NoProfile -ExecutionPolicy Bypass -Command 'irm https://everytest.dev/install.ps1 | iex'; }
    tried() { EVERYTEST_STUDIO=1 EVERYTEST_DOWNLOADS=$ours powershell -NoProfile -ExecutionPolicy Bypass -File "$script"; } ;;
  *)
    home=$HOME
    public() { curl -fsSL https://everytest.dev/install.sh | sh; }
    tried() { EVERYTEST_STUDIO=1 EVERYTEST_DOWNLOADS=$work/releases sh "$repo/install.sh"; } ;;
esac
everytest=$home/.everytest/bin/everytest
# The test, as the guide has it.
awk '/^```ts tests\/hello.spec.ts/ { on = 1; next } /^```/ { on = 0 } on' site/docs/getting-started.md >"$work/shop/tests/hello.spec.ts"
cat "$work/shop/tests/hello.spec.ts"; cd "$work/shop"; echo '{ "name": "shop", "private": true }' >package.json
check() {
  "$everytest" --version | tee version; grep -q "$1" version || { echo "::error::$1 is not what is installed"; exit 1; }
  "$everytest" check | tee said || true
  if told=$(grep -oE 'npx playwright install [^`]*' said | head -1); then
    echo "the guide's way to a browser: $told"; ${told/npx/npx --yes}; "$everytest" check | tee said
  fi
  grep -q ' 2 passed' said || { echo "::error::the first test of the guide failed with $1"; exit 1; }
}
echo '=== preview 3'; public; check 47cef057
echo '=== the update'; tried; check "$TRIED"
echo '=== and back'; public; check 47cef057
echo '=== and the update again'; tried; check "$TRIED"
"$everytest" stop --all
echo "all good on $(uname -m)"
