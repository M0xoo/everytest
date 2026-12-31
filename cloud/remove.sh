#!/bin/sh
# Removes EveryTest Cloud from the AWS account that `aws` is signed in to. Without anything it only lists what is there.
# usage: AWS_REGION=… remove.sh [test | all]     all: the live copy too, with the runs, teams and keys of everybody
set -eu
export AWS_PAGER='' AWS_DEFAULT_OUTPUT=text
: "${AWS_REGION:?which region}"
what=${1:-}
case $what in '' | test | all) ;; *) sed -n '2,3p' "$0" >&2; exit 2 ;; esac
# Account numbers stay out of what is printed.
show() { echo "$1" | sed -E 's/[0-9]{12}/…/g'; }
there() { aws cloudformation describe-stacks --stack-name "everytest-$1" --query 'Stacks[0].StackStatus' 2>/dev/null; }
told() { aws cloudformation describe-stacks --stack-name "everytest-$1" --query "Stacks[0].Outputs[?OutputKey=='$2'].OutputValue"; }

image=$(aws lambda-microvms list-microvm-images --query "items[?name=='everytest'].imageArn")
[ "$image" != None ] || image=
machines=
# shellcheck disable=SC2016 # the marks are JMESPath's
[ -z "$image" ] || machines=$(aws lambda-microvms list-microvms --image-identifier "$image" --query 'items[?state!=`TERMINATED`].microvmId')
[ "$machines" != None ] || machines=
for copy in test live account; do state=$(there $copy) && echo "everytest-$copy: $state"; done || true
[ -z "$image" ] || show "picture of the machines: $image"
for machine in $machines; do echo "a machine that is on: $machine"; done
[ -n "$what" ] || exit 0

if [ "$what" = all ]; then
  printf 'This deletes the live copy and all that people have there. To go on, type: delete everything\n> '
  read -r answer
  [ "$answer" = 'delete everything' ] || { echo 'nothing was removed'; exit 1; }
fi

# With all versions of what was in it, as only an empty bucket can go.
empty() {
  work=$(mktemp)
  while :; do
    aws s3api list-object-versions --bucket "$1" --max-items 1000 --output json \
      --query '{Objects: [Versions, DeleteMarkers][].{Key: Key, VersionId: VersionId}}' >"$work"
    [ "$(node -p '(require("fs").readFileSync(process.argv[1], "utf8").match(/"Key"/g) ?? []).length' "$work")" != 0 ] || break
    aws s3api delete-objects --bucket "$1" --delete "file://$work" >/dev/null
  done
  rm "$work"
}
drop() {
  aws cloudformation delete-stack --stack-name "everytest-$1"
  aws cloudformation wait stack-delete-complete --stack-name "everytest-$1"
  echo "everytest-$1 is removed"
}
copy() {
  there "$1" >/dev/null || return 0
  # Nobody writes any more while the bucket is emptied.
  aws lambda put-function-concurrency --function-name "everytest-$1" --reserved-concurrent-executions 0 >/dev/null
  [ "$1" = test ] || aws dynamodb update-table --table-name "$(told "$1" Table)" --no-deletion-protection-enabled >/dev/null
  empty "$(told "$1" Files)"
  drop "$1"
}
copy test
[ "$what" = all ] || exit 0
copy live
for machine in $machines; do aws lambda-microvms terminate-microvm --microvm-identifier "$machine" >/dev/null; done
[ -z "$image" ] || aws lambda-microvms delete-microvm-image --image-identifier "$image" >/dev/null
if there account >/dev/null; then
  empty "$(told account Builds)"
  drop account
fi
