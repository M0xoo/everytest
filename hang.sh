#!/bin/bash
# What the phone does while the start of an app does not come back.
said=$1
logs() { while sleep 1; do adb wait-for-device; adb logcat -b all -v threadtime >> "$said/logcat.txt" 2> /dev/null; done; }
logs &
dumps=0
ask() { perl -e 'alarm 30; exec @ARGV' adb shell "$@"; }
while sleep 3; do
  now=$(date -u +%T)
  busy=$(ask 'ps -A -o PID,ETIME,ARGS' | grep -E 'cmd activity start|pm clear|pm grant|cmd package' | grep -v grep)
  [ -z "$busy" ] && continue
  sed "s/^/$now /" <<< "$busy" >> "$said/busy.txt"
  long=$(awk '{n=split($2,t,":"); s=t[n-1]*60+t[n]; if (n>2) s+=3600; if (s>=20) print s}' <<< "$busy" | sort -n | tail -1)
  if [ -n "$long" ] && [ $dumps -lt 12 ]; then
    dumps=$((dumps + 1))
    {
      echo "== $now, for $long s"; echo "$busy"
      ask 'dumpsys activity activities; dumpsys activity processes | grep -A30 asks; dumpsys activity starter; dumpsys window | grep -iE "mCurrentFocus|mFocusedApp|transition|asleep"; dumpsys activity broadcasts | head -60; cat /proc/loadavg'
      ask 'su 0 debuggerd -b $(pidof system_server)'
    } > "$said/stuck-$dumps.txt" 2>&1
    perl -e 'alarm 20; exec @ARGV' adb exec-out screencap -p > "$said/stuck-$dumps.png"
    sleep $((dumps * 8))
  fi
done
