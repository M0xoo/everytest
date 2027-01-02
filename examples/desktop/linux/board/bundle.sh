#!/bin/sh
# Puts the built program into an app, as macOS wants it.
set -eu
cd "$(dirname "$0")"
mkdir -p target/Board.app/Contents/MacOS
cp target/release/board target/Board.app/Contents/MacOS/board
cp Info.plist target/Board.app/Contents/Info.plist
codesign --force --sign - target/Board.app
