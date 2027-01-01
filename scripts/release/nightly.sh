#!/bin/sh
# Fails unless the newest nightly run on main is green in every workflow that has one. GitHub may start them hours late or not
# at all, so a run that somebody started on main counts too: `gh workflow run ios.yml --ref main`.
set -eu
cd "$(dirname "$0")/../.."
workflows=$(grep -lE "cron: ['\"][0-9]+ [0-9]+ \* \* \*['\"]" .github/workflows/*.yml)
bad=0
for file in $workflows; do
  name=$(basename "$file")
  run=$(gh run list --workflow "$name" --branch main --limit 50 --json event,status,conclusion,url \
    --jq 'map(select(.event == "schedule" or .event == "workflow_dispatch")) | .[:1][] | "\(if .status == "completed" then .conclusion else .status end) \(.url)"')
  echo "$name: ${run:-has not run on main yet}"
  case $run in "success "*) ;; *) bad=1 ;; esac
done
[ $bad = 0 ] || { echo "not every newest nightly run on main is green" >&2; exit 1; }
