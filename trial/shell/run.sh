set -u
cd "$GITHUB_WORKSPACE/trial/shell"
end=$((SECONDS + 1500)); n=0
while [ $SECONDS -lt $end ]; do
  for one in main mend; do
    "$RUNNER_TEMP/$one/everytest" check --no-session --workers=4 --fully-parallel --repeat-each=50 --reporter=line > out.txt 2>&1
    grep -aE 'LATE|CLOSE|^ *[0-9]+ +[0-9]+ .*chrom' out.txt | sed "s/^ */$one: /" >> all.txt; n=$((n + 1))
    echo "$one: $(tail -1 out.txt), over 1.5 s: $(grep -a CLOSE out.txt | awk '$2 > 1500' | wc -l) of $(grep -ac CLOSE out.txt)"
  done
done
for one in main mend; do echo "SUM $one: $(grep -a "^$one: CLOSE" all.txt | awk '$3 > 1500' | wc -l) of $(grep -ac "^$one: CLOSE" all.txt) over 1.5 s; locked before: $(grep -a "^$one: CLOSE" all.txt | grep -c 'before true')"; done
grep -aE 'LATE' -A3 all.txt | head -60; grep -a CLOSE all.txt | awk '$3 > 1500' | head -40
for one in $(ls /tmp/late-*.txt 2>/dev/null | head -4); do echo "=== $one"; grep -A45 'Call graph' "$one" | cut -c1-170; done
[ "$(grep -ac CLOSE all.txt)" -gt 200 ]
