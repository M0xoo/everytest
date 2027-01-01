# load.sh N command: the command beside N programs that only calculate
n=$1; shift
pids=()
for _ in $(seq "$n"); do node -e 'for(;;);' & pids+=($!); done
"$@" || echo "exit $?"
[ "$n" = 0 ] || kill "${pids[@]}"
