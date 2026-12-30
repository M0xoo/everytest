# Looks at every browser with a stored profile that lives for longer than 4 s: what its threads do, and what it asks the disk for.
seen=" "
while sleep 0.5; do
  ps -Ao pid=,etime=,command= | grep -E 'chrome-headless-shell.*user-data-dir=[^ ]*profile-' | grep -v -e '--type=' -e grep | while read -r pid time _; do
    [ "$(echo "$time" | awk -F: '{print $(NF-1) * 60 + $NF}')" -ge 4 ] && echo "$pid"
  done > old.txt
  for pid in $(cat old.txt); do
    case "$seen" in *" $pid "*) continue ;; esac
    seen="$seen$pid "
    (
      echo "== $pid at $(date +%T), load $(sysctl -n vm.loadavg)"
      ps -Ao pid=,ppid=,stat=,etime=,time=,command= | awk -v p="$pid" '$1 == p || $2 == p' | cut -c1-170
      sudo fs_usage -w -t 3 -f filesys "$pid" > "fs-$pid.txt" 2>&1 &
      sample "$pid" 2 -file "sample-$pid.txt" > /dev/null 2>&1
      wait
      for i in 1 2 3 4 5 6 7 8 9 10 11 12; do kill -0 "$pid" 2> /dev/null || break; sleep 1; done
      echo "gone or 12 s later: $(date +%T)"
      echo "-- slowest calls to the disk"; awk '{ for (i = NF; i > 1; i--) if ($i ~ /^[0-9]+\.[0-9]+$/) { print $i, $0; break } }' "fs-$pid.txt" | sort -rn | head -12 | cut -c1-220
      echo "-- $(wc -l < "fs-$pid.txt") calls, last:"; tail -4 "fs-$pid.txt" | cut -c1-200
      echo "-- threads"; grep -E '^    [0-9]+ Thread_' "sample-$pid.txt" | head -40
      grep -oE '(fsync|fcntl|write|pwrite|unlink|rename|__psynch_[a-z]+|semaphore_[a-z_]+|mach_msg2_trap|kevent64|read|open|close|flock|__[a-z_0-9]+)  \(in libsystem_kernel' "sample-$pid.txt" | sort | uniq -c | sort -rn | head
    ) > "seen-$pid.txt" 2>&1 &
  done
done
