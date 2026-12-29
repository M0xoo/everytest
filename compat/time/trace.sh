#!/bin/sh
# Stands in for a browser that is driven through a pipe or a port, and has it record what it does from its start to its end.
# Without TIME_FOLDER it is the browser.
case " $* " in *" --remote-debugging-"*) ;; *) TIME_FOLDER= ;; esac
[ -n "$TIME_FOLDER" ] || exec "$0.real" "$@"
export TIME_NAME="$TIME_FOLDER/$(date +%s%N)-$$" TIME_TOOL=$$
mkdir "$TIME_NAME"
python3 -c 'import json, time; print(json.dumps({"wall": time.time() * 1000, "at": time.monotonic() * 1e6}))' > "$TIME_NAME.clock" &
# In a session of its own, as it has to write down what it knows when a tool kills its browser. That kill only reaches this
# script, so the browser is then asked to end.
setsid sh -c '
  "$0" "$@" &
  browser=$!
  exec 3<&- 4>&-
  (while kill -0 $TIME_TOOL; do sleep 0.1; done; sleep 1; kill -TERM $browser) 2> /dev/null &
  wait $browser
  # A browser gives the file its name when it ends by itself. Until then it is a hidden one beside it.
  find "$TIME_NAME" -type f -exec mv {} "$TIME_NAME.pftrace" ";"
  rmdir "$TIME_NAME"
  python3 -c "import time; print(time.monotonic() * 1e6)" > "$TIME_NAME.ended"
  mv "$TIME_NAME.ended" "$TIME_NAME.done"
' "$0.real" "--trace-startup=${TIME_CATEGORIES:-devtools.timeline,disabled-by-default-devtools.timeline,loading,blink.user_timing}" \
  --trace-startup-duration=0 --trace-startup-format=proto "--trace-startup-file=$TIME_NAME/browser" "$@" &
browser=$!
exec 3<&- 4>&-
wait $browser
