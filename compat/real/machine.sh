#!/bin/bash
# Judges one project on a machine that is thrown away afterwards, and writes one JSON file about it, whatever happens.
# usage: machine.sh <everytest, with its plugins beside it> <project, as in projects/, or a recipe file> <result.json> [minutes for all of it]
# The machine needs bash, git, curl, tar, a compiler for packages with native parts, and the libraries Chromium needs.
# It must hold no secrets: the project sees an empty environment, but could read files and reach the network.
set -u
here=$(cd "$(dirname "$0")" && pwd)
everytest=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
recipe=$2
[ -f "$recipe" ] || recipe=$here/projects/$2.json
result=$3
minutes=${4:-30}
work=$(cd "$(mktemp -d)" && pwd -P)
log=$work/log.txt
mkdir -p "$work/home" "$work/node" "$work/results"
[ -f "$recipe" ] || { echo "there is no project $2" >&2; exit 2; }
recipe=$(cd "$(dirname "$recipe")" && pwd)/$(basename "$recipe")
name=$(basename "$recipe" .json)

judge() {
  set -e
  version=$(sed -n 's/^ *"node": *"\([0-9.]*\)".*/\1/p' "$recipe")
  case $(uname -m) in x86_64) chip=x64 ;; *) chip=arm64 ;; esac
  from=https://nodejs.org/dist/latest-v${version:-24}.x
  cd "$work/node"
  curl -fsSL --retry 3 "$from/SHASUMS256.txt" -o sums
  line=$(grep -- "-$(uname -s | tr '[:upper:]' '[:lower:]')-$chip.tar.gz\$" sums)
  curl -fsSL --retry 3 "$from/${line##* }" -o "${line##* }"
  if command -v sha256sum > /dev/null; then echo "$line" | sha256sum -c -; else echo "$line" | shasum -a 256 -c -; fi
  tar -xzf "${line##* }" --strip-components 1
  clean=(env -i "HOME=$work/home" "PATH=$work/node/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin" LANG=C.UTF-8 TERM=dumb)
  cd "$work"
  "${clean[@]}" npm install --global --force --silent corepack@0.37.0
  "${clean[@]}" corepack enable
  "${clean[@]}" node "$here/run.mjs" "$recipe" "$work/work" "$everytest" "$work/results"
}

set -m
judge > "$log" 2>&1 < /dev/null &
job=$!
(sleep $((minutes * 60)) && touch "$work/late" && kill -9 -- -$job) 2> /dev/null &
clock=$!
disown $clock
wait $job 2> /dev/null
kill -9 -- -$clock 2> /dev/null

problem=
[ -f "$work/late" ] && problem="took longer than $minutes minutes"
said=$work/results/$name.json
mkdir -p "$(dirname "$result")"
if [ -s "$said" ] && [ -z "$problem" ]; then
  cp "$said" "$result"
else
  # Without Node, as that may be what is missing.
  text=$(printf '%s\n%s' "${problem:-ended without a result}" "$(tail -c 3000 "$log")" | tr -d '\000-\010\013-\037' | sed 's/\\/\\\\/g; s/"/\\"/g; s/	/\\t/g' | awk '{ printf "%s\\n", $0 }')
  printf '{ "name": "%s", "problem": "%s" }\n' "$name" "$text" > "$result"
fi
tail -n 40 "$log"
