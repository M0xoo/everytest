# A server and a question over http and https, in images that people take.
here=$(cd "$(dirname "$0")" && pwd); bad=0
for image in node:24 node:24-slim node:24-trixie-slim node:24-bookworm-slim node:24-alpine; do
  dir=$(mktemp -d); cp "$here"/*.ts "$here"/*.mjs "$here"/package.json "$dir"; cd "$dir"; git init -q .
  printf 'sandbox:\n  machine: { plugin: container, image: "%s" }\n  app:\n    run: node server.mjs\n    ready: "http://127.0.0.1:{port}/"\n  env: { APP: "{app.url}" }\n' "$image" > everytest.yml
  for test in plain safe; do timeout 200 "$1" check $test.spec.ts > out 2>&1; code=$?; echo "IMAGE $image $test exit $code"; [ $code = 0 ] || { tail -25 out; [ $test = safe ] || bad=1; }; done
done
exit $bad
