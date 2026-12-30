#!/bin/sh
# Stands in for a browser, see relay.mjs. Without TIME_FOLDER it is the browser.
# Switches of a trial; the last of two of the same name counts.
set -- "$@" $BROWSER_ADD
case " $* " in *" --remote-debugging-pipe "*) ;; *) TIME_FOLDER= ;; esac
[ -n "$TIME_FOLDER" ] || exec "$0.real" "$@"
# In a session of its own, as it has to write down what it knows when a tool kills its browser.
setsid 'NODE' 'RELAY' "$0.real" "$@" &
exec 3<&- 4>&-
wait $!
