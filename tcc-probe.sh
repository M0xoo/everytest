#!/bin/bash
# the two tests that failed, over and over: first on an idle Mac, then on a busy one
end=$((SECONDS + 1500))
bad=0; rounds=0; busy=no
echo "first start"; ../../target/release/everytest check shopping.spec.ts --grep 'has all permissions' --timeout 600000 | tail -3
for i in $(seq 24); do
  [ $SECONDS -lt $end ] || break
  if [ "$i" = 9 ]; then busy=yes; for _ in 1 2 3 4 5 6; do yes > /dev/null & done; fi
  ../../target/release/everytest check shopping.spec.ts --grep 'not started|asked for permissions' --timeout 120000 > said.txt 2>&1
  rounds=$((rounds + 1))
  echo "round $i busy=$busy: $(grep -cE '^ +✓ shopping' said.txt) good, $(grep -E '^ +✗ shopping' said.txt | grep -oE 'ts:[0-9]+' | sort -u | tr '\n' ' ') $(grep -oE 'Camera (yes|no), photos (yes|no)' said.txt | sort | uniq -c | tr '\n' ' ')"
  if grep -qE '^ +✗' said.txt; then
    bad=$((bad + 1))
    udid=$(xcrun simctl list devices booted | grep -oE '[0-9A-F-]{36}' | head -1)
    sqlite3 "$HOME/Library/Developer/CoreSimulator/Devices/$udid/data/Library/TCC/TCC.db" "select service, client, auth_value, auth_reason from access where service in ('kTCCServiceCamera','kTCCServicePhotos')"
    grep -vE '^ +(element|listitem|heading|text "Idea)' said.txt | head -60
    [ $bad -gt 3 ] || xcrun simctl spawn "$udid" log show --last 90s --info --debug --style compact --predicate 'process == "tccd" OR (process == "launchd_sim" AND eventMessage CONTAINS "tccd")' | grep -iE 'shopping|camera|photos|start|exit|throttl|spawn|delete|remov|uninstall' | tail -120 | cut -c1-260
  fi
done
kill $(jobs -p) 2> /dev/null
echo "RESULT: $bad of $rounds rounds were bad"
