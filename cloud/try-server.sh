#!/bin/sh
# Starts what goes to AWS as Lambda does, without AWS: whether the programs run and the server takes its configuration.
# usage: try-server.sh <server.zip>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
server=
trap '[ -z "$server" ] || kill "$server"; rm -rf "$work"' EXIT
unzip -q "$1" -d "$work"
ADDRESS=https://cloud.example TABLE=table FILES=files CLIENT_ID=client BUDGET=1 REGION=eu-north-1 LONGEST=3 IMAGE_VERSION=1.0 \
  IMAGE=arn:aws:lambda:eu-north-1:none:microvm-image:everytest node "$here/fill.mjs" "$here/server.yml" "$work/server.yml"
env -i PATH="$PATH" LAMBDA_TASK_ROOT="$work" SIGN_IN_SECRET=none AWS_ACCESS_KEY_ID=none AWS_SECRET_ACCESS_KEY=none "$work/bootstrap" &
server=$!
curl -fsS --retry 20 --retry-delay 1 --retry-connrefused http://127.0.0.1:8080/v1 | tee "$work/about"
grep -q '"signIn":\[{"id":"github"' "$work/about"
