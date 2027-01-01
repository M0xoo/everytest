#!/bin/sh
# Tells one copy which OAuth app of GitHub people sign in with, and what its machines may cost in a month.
# It asks for the secret without showing it. The secret is in no command, no history and no log.
# usage: AWS_REGION=… sign-in.sh <test|live> <client id> <dollars a month>
set -eu
export AWS_PAGER='' AWS_DEFAULT_OUTPUT=text
: "${AWS_REGION:?which region}"
case ${1:-} in test | live) ;; *) echo 'which copy: test or live' >&2; exit 1 ;; esac
: "${2:?the client id of the app}" "${3:?what the machines may cost in a month, in dollars}"
cd "$(dirname "$0")"
umask 077
work=$(mktemp -d)
trap 'stty echo 2>/dev/null || true; rm -rf "$work"' EXIT
trap 'exit 130' INT TERM
printf 'Client secret (not shown): '
stty -echo
read -r secret
stty echo
echo
[ -n "$secret" ] || { echo 'nothing was changed' >&2; exit 1; }
# shellcheck disable=SC2016 # it is JavaScript
printf %s "$secret" | node -e '
  const [id, budget] = process.argv.slice(1);
  const secret = require("node:fs").readFileSync(0, "utf8");
  console.log(JSON.stringify([`ClientId=${id}`, `ClientSecret=${secret}`, `Budget=${budget}`]));' "$2" "$3" >"$work/given.json"
aws cloudformation deploy --no-fail-on-empty-changeset --stack-name "everytest-$1" --tags project=everytest \
  --template-file copy.yml --capabilities CAPABILITY_IAM --parameter-overrides "file://$work/given.json"
echo 'It is used from the next update on: a tag, or deploy.sh.'
