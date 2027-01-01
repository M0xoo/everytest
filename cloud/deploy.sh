#!/bin/sh
# Updates EveryTest Cloud, and takes an update back.
# usage: deploy.sh picture <picture.zip> <tag>             prints the version of the picture
#        deploy.sh server <test|live> <server.zip> <tag> <version of the picture>
#        deploy.sh back <test|live>                        the version before is there again
#        deploy.sh tidy                                   removes the pictures that neither of these needs, as each costs money
#        deploy.sh off <live|test>, deploy.sh on <…>       nobody gets an answer, and no machine starts; and again
#        deploy.sh address <test|live>, deploy.sh client <test|live>
set -eu
export AWS_PAGER='' AWS_DEFAULT_OUTPUT=text
: "${AWS_REGION:?which region}"
here=$(cd "$(dirname "$0")" && pwd)
fail() { echo "$1" >&2; exit 1; }
digest() { shasum -a 256 "$1"; }
told() { aws cloudformation describe-stacks --stack-name "everytest-$1" --query "Stacks[0].Outputs[?OutputKey=='$2'].OutputValue"; }
pictures() { aws lambda-microvms "$@"; }
copy() { case ${1:-} in test | live) echo "everytest-$1" ;; *) fail 'which copy: test or live' ;; esac; }
image() { echo "arn:aws:lambda:$AWS_REGION:$(aws sts get-caller-identity --query Account):microvm-image:everytest"; }
address() { told "$1" Address | sed 's,/$,,'; }

# The picture has versions, and each version of the server names the one that it was tried with.
picture() {
  key=picture/$(digest "$1" | cut -c1-16).zip
  bucket=$(told account Builds) role=$(told account Picture)
  aws s3 cp --only-show-errors "$1" "s3://$bucket/$key"
  arn=$(image)
  if pictures get-microvm-image --image-identifier "$arn" >/dev/null 2>&1; then
    set -- update-microvm-image --image-identifier "$arn" --description "$2"
  else
    set -- create-microvm-image --name everytest --tags project=everytest --description "$2"
  fi
  # ALL: closing the network takes the right to change routes. Tests run as somebody without it.
  version=$(pictures "$@" --query imageVersion \
    --base-image-arn "arn:aws:lambda:$AWS_REGION:aws:microvm-image:al2023-1" --build-role-arn "$role" \
    --code-artifact "uri=s3://$bucket/$key" --cpu-configurations architecture=ARM_64 --resources minimumMemoryInMiB=4096 \
    --logging 'cloudWatch={logGroup=/everytest/picture}' --additional-os-capabilities ALL \
    --hooks 'port=9000,microvmHooks={run=ENABLED,runTimeoutInSeconds=10},microvmImageHooks={ready=ENABLED,readyTimeoutInSeconds=120,validate=ENABLED,validateTimeoutInSeconds=300}')
  for _ in $(seq 180); do
    state=$(pictures get-microvm-image-version --image-identifier "$arn" --image-version "$version" --query state)
    case $state in
      SUCCESSFUL) echo "$version"; return ;;
      FAILED) fail "AWS cannot make the picture; the log group /everytest/picture says why" ;;
    esac
    sleep 10
  done
  fail "the picture is not ready after 30 minutes"
}

server() {
  name=$(copy "$1") copy=$1 zip=$2 tag=$3 version=$4
  [ "$copy" = live ] && longest=10 || longest=3
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  cp "$zip" "$work/server.zip"
  ADDRESS=$(address "$copy") TABLE=$(told "$copy" Table) FILES=$(told "$copy" Files) CLIENT_ID=$(told "$copy" ClientId) \
    BUDGET=$(told "$copy" Budget) REGION=$AWS_REGION LONGEST=$longest IMAGE_VERSION=$version \
    IMAGE=$(image) \
    node "$here/fill.mjs" "$here/server.yml" "$work/server.yml"
  (cd "$work" && zip -q server.zip server.yml)
  bucket=$(told account Builds) key=server/$copy-$(digest "$work/server.zip" | cut -c1-16).zip
  aws s3 cp --only-show-errors "$work/server.zip" "s3://$bucket/$key"
  # Without --query it would print the settings of the function.
  aws lambda update-function-code --function-name "$name" --s3-bucket "$bucket" --s3-key "$key" --query LastUpdateStatus >/dev/null
  aws lambda wait function-updated-v2 --function-name "$name"
  new=$(aws lambda publish-version --function-name "$name" --description "$tag, picture $version" --query Version)
  aws lambda wait published-version-active --function-name "$name" --qualifier "$new"
  switch "$name" "$new"
  answers "$copy"
}

# The alias remembers where it was, which is where `back` goes.
switch() {
  before=$(aws lambda get-alias --function-name "$1" --name current --query FunctionVersion)
  [ "$before" = "$2" ] || aws lambda update-alias --function-name "$1" --name current --function-version "$2" --description "before: $before" >/dev/null
  echo "$1: version $2, before it $before"
}
answers() {
  url=$(address "$1")
  # Lambda answers 200 for a server that crashed too.
  curl -fsS --retry 5 --retry-all-errors --max-time 30 "$url/v1" | grep '"version"' >/dev/null || fail "$1 does not answer. The version before: deploy.sh back $1"
}
back() {
  name=$(copy "$1")
  before=$(aws lambda get-alias --function-name "$name" --name current --query Description | sed -n 's/^before: //p')
  [ -n "$before" ] || fail "nobody knows a version before this one"
  switch "$name" "$before"
  answers "$1"
}

# What the copies have, and what they would go back to.
tidy() {
  needed=
  for name in everytest-test everytest-live; do
    now=$(aws lambda get-alias --function-name "$name" --name current --query FunctionVersion)
    before=$(aws lambda get-alias --function-name "$name" --name current --query Description | sed -n 's/^before: //p')
    for one in $now $before; do
      of=$(aws lambda get-function-configuration --function-name "$name" --qualifier "$one" --query Description)
      needed="$needed ${of##*picture } "
    done
  done
  arn=$(image)
  for version in $(pictures list-microvm-image-versions --image-identifier "$arn" --query 'items[].imageVersion'); do
    case $needed in *" $version "*) continue ;; esac
    pictures delete-microvm-image-version --image-identifier "$arn" --image-version "$version" >/dev/null
    echo "picture $version is removed"
  done
}

command=${1:-}
[ $# -eq 0 ] || shift
case $command:$# in
  picture:2) picture "$@" ;;
  server:4) server "$@" ;;
  tidy:0) tidy ;;
  back:1) back "$1" ;;
  address:1) copy "$1" >/dev/null; address "$1" ;;
  client:1) copy "$1" >/dev/null; told "$1" ClientId ;;
  off:1) aws lambda put-function-concurrency --function-name "$(copy "$1")" --reserved-concurrent-executions 0 >/dev/null ;;
  on:1) aws lambda delete-function-concurrency --function-name "$(copy "$1")" ;;
  *) sed -n '2,/^set/{/^#/p;}' "$0" >&2; exit 2 ;;
esac
