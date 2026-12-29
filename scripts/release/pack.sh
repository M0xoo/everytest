#!/bin/sh
# Packs a folder into <folder>.tar.gz, without the name of who packed it.
set -eu
folder=${1:?which folder}
case $(tar --version) in
  *bsdtar*) set -- --uid 0 --gid 0 --uname '' --gname '' --no-xattrs --no-mac-metadata ;;
  *) set -- --owner=0 --group=0 --numeric-owner ;;
esac
tar "$@" -C "$(dirname "$folder")" -cf - "$(basename "$folder")" | gzip -9n >"$folder.tar.gz"
