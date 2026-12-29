#!/bin/bash
# In the place of the browser, for both tools alike: with or without one flag, whatever the tool says.
FLAG=--disable-dev-shm-usage
args=(); had=
for arg; do if [ "$arg" = $FLAG ]; then had=1; else args+=("$arg"); fi; done
case "$STAND_IN" in
  with) had=1 ;;
  without) had= ;;
  small) had=1; export TMPDIR=/mnt/small ;;
  small_without) had=; export TMPDIR=/mnt/small ;;
  room) had=1; export TMPDIR=/mnt/room ;;
  moved) had=1; mkdir -p /dev/shm/moved; export TMPDIR=/dev/shm/moved ;;
esac
[ -n "$had" ] && args+=($FLAG)
[ -n "$STAND_IN_PROGRAM" ] && echo "$0" >> "$STAND_IN_PROGRAM"
[ -n "$STAND_IN_LOG" ] && printf '%s\n' "$@" --- >> "$STAND_IN_LOG"
if [ -n "$STAND_IN_TRACE" ]; then
  exec strace -f -T -y -o "$STAND_IN_TRACE" -e trace=openat,ftruncate,fallocate,unlink,unlinkat "$0.real" "${args[@]}"
fi
exec "$0.real" "${args[@]}"
