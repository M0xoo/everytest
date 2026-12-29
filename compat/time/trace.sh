#!/bin/sh
# Stands in for a browser that is driven through a pipe or a port, and has it record what it does from its start to its end.
# Without TIME_FOLDER it is the browser.
case " $* " in *" --remote-debugging-"*) ;; *) TIME_FOLDER= ;; esac
[ -n "$TIME_FOLDER" ] || exec "$0.real" "$@"
export TIME_NAME="$TIME_FOLDER/$(date +%s%N)-$$" TIME_TOOL=$$
mkdir "$TIME_NAME"
python3 -c 'import json, time; print(json.dumps({"wall": time.time() * 1000, "at": time.monotonic() * 1e6}))' > "$TIME_NAME.clock" &
# In a session of its own, as it has to write down what it knows when a tool kills its browser. That kill only reaches this
# script, so the browser is then asked to close through its port: one that is killed keeps the last seconds of its pages to
# itself.
# One that is driven through a pipe gets a port as well, for this alone.
case " $* " in *" --remote-debugging-port"*) ;; *) set -- --remote-debugging-port=0 "$@" ;; esac
for given; do case $given in --user-data-dir=*) export TIME_PROFILE="${given#*=}" ;; esac; done
export TIME_CLOSE='
  const [port, path] = require("fs").readFileSync(process.env.TIME_NAME + ".port", "utf8").split("\n");
  const browser = new WebSocket(`ws://127.0.0.1:${port}${path}`);
  let asked = false;
  browser.onopen = () => { asked = true; browser.send(JSON.stringify({ id: 1, method: "Browser.close" })); };
  browser.onclose = () => process.exit(asked ? 0 : 1);
  setTimeout(() => process.exit(1), 10000);
'
setsid sh -c '
  "$0" "$@" &
  browser=$!
  exec 3<&- 4>&-
  (while kill -0 $TIME_TOOL; do
      [ -s "$TIME_NAME.port" ] || cp "$TIME_PROFILE/DevToolsActivePort" "$TIME_NAME.port"
      sleep 0.1
    done 2> /dev/null
    node -e "$TIME_CLOSE" 2> "$TIME_NAME.close" || { sleep 3; kill -TERM $browser; }) &
  wait $browser
  # A browser gives the file its name when it ends by itself. Until then it is a hidden one beside it.
  ls -A "$TIME_NAME" > "$TIME_NAME.named"
  find "$TIME_NAME" -type f -exec mv {} "$TIME_NAME.pftrace" ";"
  rmdir "$TIME_NAME"
  python3 -c "import time; print(time.monotonic() * 1e6)" > "$TIME_NAME.ended"
  mv "$TIME_NAME.ended" "$TIME_NAME.done"
' "$0.real" "--trace-startup=${TIME_CATEGORIES:-devtools.timeline,disabled-by-default-devtools.timeline,loading,blink.user_timing}" \
  --trace-startup-duration=0 --trace-startup-format=proto "--trace-startup-file=$TIME_NAME/browser" "$@" &
browser=$!
exec 3<&- 4>&-
wait $browser
