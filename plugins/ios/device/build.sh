#!/bin/sh
# Builds what runs in the simulator: `helper`, which is kept in the repository.
set -eu
cd "$(dirname "$0")"
# The command line tools alone have no simulators.
[ -d "$(xcode-select -p)/Platforms" ] || export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}
xcrun -sdk iphonesimulator clang -arch arm64 -mios-simulator-version-min=16.0 -fobjc-arc -Os -Wall -Werror \
  Device.m -framework Foundation -framework CoreGraphics -o helper
strip -S -x helper
codesign --force --sign - helper
