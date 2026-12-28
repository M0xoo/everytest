#!/bin/sh
# Stands in for a browser that is driven through a pipe or a port, and has it record what it does from its start to its end.
# Without TIME_FOLDER it is the browser.
case " $* " in *" --remote-debugging-"*) ;; *) TIME_FOLDER= ;; esac
[ -n "$TIME_FOLDER" ] || exec "$0.real" "$@"
export TIME_NAME="$TIME_FOLDER/$(date +%s%N)-$$"
python3 -c 'import json, time; print(json.dumps({"wall": time.time() * 1000, "at": time.monotonic() * 1e6}))' > "$TIME_NAME.clock" &
# In a session of its own, as it has to write down what it knows when a tool kills its browser.
setsid sh -c '"$0" "$@"; : > "$TIME_NAME.done"' "$0.real" "--trace-startup=${TIME_CATEGORIES:-devtools.timeline,disabled-by-default-devtools.timeline,loading,blink.user_timing}" \
  --trace-startup-duration=0 "--trace-startup-file=$TIME_NAME.json" "$@" &
browser=$!
exec 3<&- 4>&-
wait $browser
