show() { printf 'now %s columns\n' "$(stty size | cut -d ' ' -f 2)"; }
trap show WINCH
show
while :; do sleep 0.02; done
