#!/bin/bash
# What the phone is busy with, and where its system waits when a command takes longer than 30 s.
said=$1
adb wait-for-device
adb logcat -v threadtime > "$said/logcat.txt" &
dumps=0
while sleep 5; do
  now=$(date -u +%T)
  busy=$(perl -e 'alarm 10; exec @ARGV' adb shell 'ps -A -o PID,ETIME,ARGS' | grep -E ' (am|pm|cmd|dumpsys|settings|input) |/bin/(am|pm|cmd|dumpsys)|cmd (package|activity)' | grep -v grep)
  [ -n "$busy" ] && sed "s/^/$now /" <<< "$busy" >> "$said/busy.txt"
  if [ $dumps -lt 5 ] && awk '{n=split($2,t,":"); if (n>2 || t[1]*60+t[2]>=30) f=1} END {exit !f}' <<< "$busy"; then
    dumps=$((dumps + 1))
    {
      echo "== $now"; echo "$busy"
      perl -e 'alarm 40; exec @ARGV' adb shell 'su 0 debuggerd -b $(pidof system_server)'
      perl -e 'alarm 20; exec @ARGV' adb shell 'dumpsys activity activities; dumpsys activity broadcasts | head -80'
    } > "$said/stuck-$dumps.txt" 2>&1
    sleep 60
  fi
done
