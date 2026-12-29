#!/bin/sh
# Makes the way to a port of this computer a long one: 50 ms in each direction, and one packet in a hundred is lost.
# cable.sh stretch PORT | cut | mend | remove      It needs Linux and sudo.
set -e
long='delay 50ms limit 10000'
case $1 in
stretch)
  sudo tc qdisc add dev lo root handle 1: prio bands 4 priomap 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0
  sudo tc qdisc add dev lo parent 1:4 handle 40: netem $long loss 1%
  for side in sport dport; do
    sudo tc filter add dev lo parent 1: protocol ip u32 match ip protocol 6 0xff match ip $side "$2" 0xffff flowid 1:4
  done
  ;;
cut) sudo tc qdisc change dev lo parent 1:4 handle 40: netem $long loss 100% ;;
mend) sudo tc qdisc change dev lo parent 1:4 handle 40: netem $long loss 1% ;;
remove) sudo tc qdisc del dev lo root ;;
esac
