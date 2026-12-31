#!/bin/sh
# Fails unless the newest nightly run on main is green in every workflow that has one.
set -eu
cd "$(dirname "$0")/../.."
workflows=$(grep -lE "cron: ['\"][0-9]+ [0-9]+ \* \* \*['\"]" .github/workflows/*.yml)
bad=0
for file in $workflows; do
  name=$(basename "$file")
  run=$(gh run list --workflow "$name" --branch main --event schedule --limit 1 --json status,conclusion,url \
    --jq '.[] | "\(if .status == "completed" then .conclusion else .status end) \(.url)"')
  echo "$name: ${run:-has not run at night yet}"
  case $run in "success "*) ;; *) bad=1 ;; esac
done
[ $bad = 0 ] || { echo "not every newest nightly run on main is green" >&2; exit 1; }
