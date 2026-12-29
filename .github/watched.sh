# usage: watched.sh <seconds> <command...>: what it says goes to said.txt; if it does not end, tells what runs
limit=$1; shift
"$@" > said.txt 2> errors.txt & pid=$!
for ((at = 0; at < limit; at++)); do kill -0 $pid 2> /dev/null || break; sleep 1; done
if kill -0 $pid 2> /dev/null; then
  echo "STILL RUNNING after $limit s"
  powershell -NoProfile -Command "Get-CimInstance Win32_Process | Where-Object { \$_.CommandLine -match 'everytest|playwright|server.mjs|chrome|node' } | ForEach-Object { '{0} < {1} {2} {3}' -f \$_.ProcessId, \$_.ParentProcessId, \$_.CreationDate, \$_.CommandLine }" | cut -c1-300
  kill $pid; code=124
else
  wait $pid; code=$?
fi
echo "ended with $code after $at s"; tail -c 3000 said.txt; echo; tail -c 3000 errors.txt
exit $code
