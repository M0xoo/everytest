everytest="$GITHUB_WORKSPACE/target/release/everytest.exe"
try() {
  local began=$SECONDS code=0
  timeout -k 2 "$limit" "$everytest" "$@" > "$RUNNER_TEMP/said.txt" 2>&1 || code=$?
  echo "=== $code after $((SECONDS - began)) s: $*"
  [ $code = 0 ] || tail -c 700 "$RUNNER_TEMP/said.txt"
}
stacks() {
  "$everytest" "$@" > /dev/null 2>&1 & local pid=$!
  sleep 12
  local number; number=$(cat /proc/$pid/winpid)
  powershell -NoProfile -Command "Get-Process everytest* | Format-Table Id, Name, CPU, StartTime"
  local cdb='/c/Program Files (x86)/Windows Kits/10/Debuggers/x64/cdb.exe'
  ls "$cdb" && MSYS2_ARG_CONV_EXCL='*' timeout 60 "$cdb" -p "$number" -y "$(cygpath -w "$GITHUB_WORKSPACE/target/release")" -lines -c '.symfix+; ~*k 45; qd' | cut -c1-220 | grep -v '^ModLoad' | head -400
  kill $pid
}
cd "$GITHUB_WORKSPACE/compat/playwright/conformance"
limit=20
try check --list
stacks check --reporter=list
limit=12
for file in tests/*.spec.*; do try check "$file" --reporter=list; done
cd features && for file in *.spec.*; do try check "$file" --reporter=list; done
