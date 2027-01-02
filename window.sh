# Studio as a user gets it: installed with EVERYTEST_STUDIO=1, opened by `everytest check --ui`, a run by its key. Pictures go to pictures/.
set -euo pipefail
unset CI
work=$(mktemp -d); dist=$PWD/target/dist; repo=$PWD; pictures=$PWD/pictures
mkdir -p "$pictures" "$work/releases/download/preview" "$work/shop/tests"
cp "$dist"/everytest-*.tar.gz "$work/releases/download/preview"
{ echo "# This is a preview of commit $TRIED of today, not a release: things will change."; cat "$dist/SHA256SUMS"; } >"$work/releases/download/preview/SHA256SUMS"
awk '/^```ts tests\/hello.spec.ts/ { on = 1; next } /^```/ { on = 0 } on' site/docs/getting-started.md >"$work/shop/tests/hello.spec.ts"
echo '{ "name": "shop", "private": true }' >"$work/shop/package.json"
case $(uname) in
  MINGW* | MSYS*)
    home=$(cygpath "$USERPROFILE"); ps=$(cygpath -w "$repo/window.ps1")
    powershell -NoProfile -Command "Get-Process WWAHost, UserOOBEBroker, CloudExperienceHost* -ErrorAction SilentlyContinue | Stop-Process -Force" || true
    EVERYTEST_STUDIO=1 EVERYTEST_DOWNLOADS=$(cygpath -w "$work/releases") powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$repo/install.ps1")"
    look() { powershell -NoProfile -ExecutionPolicy Bypass -File "$ps" look "$(cygpath -w "$pictures/$1.png")"; }
    run() { powershell -NoProfile -ExecutionPolicy Bypass -File "$ps" run; }
    alive() { tasklist | grep -i everytest-studio; } ;;
  *)
    home=$HOME
    sudo apt-get -qq update; sudo apt-get -qq install -y xvfb openbox xdotool imagemagick mesa-vulkan-drivers libvulkan1 libxkbcommon-x11-0 >/dev/null
    EVERYTEST_STUDIO=1 EVERYTEST_DOWNLOADS=$work/releases sh "$repo/install.sh"
    export DISPLAY=:7; unset WAYLAND_DISPLAY
    Xvfb :7 -screen 0 1400x900x24 >/dev/null 2>&1 & sleep 2; openbox >/dev/null 2>&1 & sleep 1
    look() { xdotool search --name . getwindowname %@ 2>/dev/null | sort -u || true; import -window root "$pictures/$1.png"; }
    run() { xdotool key ctrl+r; }
    alive() { pgrep -fl everytest-studio; } ;;
esac
everytest=$home/.everytest/bin/everytest; cd "$work/shop"
[ -z "${OWN:-}" ] || cp "$repo/$OWN" "$everytest.exe"
"$everytest" check || { npx --yes playwright install --with-deps chromium-headless-shell >/dev/null; "$everytest" check; }
"$everytest" check --ui >"$pictures/said.txt" 2>&1 &
sleep 15; alive || { echo '::error::Studio is not running'; cat "$pictures/said.txt"; look gone; exit 1; }
look open; run; sleep 15; look run
alive || { echo '::error::Studio ended during the run'; cat "$pictures/said.txt"; exit 1; }
cat "$pictures/said.txt"; ls .everytest 2>/dev/null || true
