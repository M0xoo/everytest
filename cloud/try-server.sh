#!/bin/sh
# Starts what goes to AWS as Lambda does, without AWS: whether the programs run and the server takes its configuration.
# In place of AWS there is one on this computer that keeps what is put into its table, and has nothing else.
# usage: try-server.sh <server.zip>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
aws=''
server=''
trap 'kill $aws $server 2>/dev/null || true; rm -rf "$work"' EXIT
unzip -q "$1" -d "$work"
node -e "
  const kept = new Map(), at = ({ group, name }) => JSON.stringify([group, name]);
  const aws = require('node:http').createServer(async (asked, answer) => {
    let text = '';
    for await (const part of asked) text += part;
    const to = asked.headers['x-amz-target'] ?? '';
    if (to.endsWith('.PutItem')) kept.set(at(JSON.parse(text).Item), JSON.parse(text).Item);
    answer.end(JSON.stringify(to.endsWith('.GetItem') ? { Item: kept.get(at(JSON.parse(text).Key)) } : {}));
  });
  aws.listen(0, '127.0.0.1', () => require('node:fs').writeFileSync(process.argv[1], String(aws.address().port)));
" "$work/port" &
aws=$!
until [ -s "$work/port" ]; do sleep 0.1; done
ADDRESS=https://cloud.example TABLE=table FILES=files CLIENT_ID=client BUDGET=1 REGION=eu-north-1 LONGEST=3 IMAGE_VERSION=1.0 \
  IMAGE=arn:aws:lambda:eu-north-1:none:microvm-image:everytest node "$here/fill.mjs" "$here/server.yml" "$work/filled.yml"
endpoint="endpoint: \"http://127.0.0.1:$(cat "$work/port")\""
sed -e "s|{ plugin: aws,|{ plugin: aws, $endpoint,|" -e "s|^  region: .*|&\\
  $endpoint|" "$work/filled.yml" >"$work/server.yml"
env -i PATH="$PATH" LAMBDA_TASK_ROOT="$work" SIGN_IN_SECRET=none AWS_ACCESS_KEY_ID=none AWS_SECRET_ACCESS_KEY=none "$work/bootstrap" &
server=$!
curl -fsS --max-time 10 --retry 20 --retry-delay 1 --retry-connrefused http://127.0.0.1:8080/v1 | tee "$work/about"
grep -q '"signIn":\[{"id":"github"' "$work/about"
