#!/bin/sh
# Puts together what goes to AWS: picture.zip, which AWS makes the disk of the machines from, and server.zip without server.yml.
# usage: pack.sh <folder with everytest and its plugins for linux-arm64> <new folder>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
programs=$(cd "$1" && pwd)
version=$("$programs/everytest" --version | cut -d ' ' -f 2)
mkdir -p "$2/picture/everytest/$version" "$2/server"
cd "$2"
cp -R "$here/picture/Dockerfile" "$here/picture/door" "$here/picture/first" picture
rm -rf picture/door/node_modules
# All of them, as the command sends nothing to a machine that has its version.
cp "$programs"/everytest* "picture/everytest/$version"
cp "$here/bootstrap" server
for name in everytest everytest-aws everytest-oauth everytest-oidc; do cp "$programs/$name" server; done
for name in picture server; do (cd "$name" && zip -qr -X "../$name.zip" .); done
