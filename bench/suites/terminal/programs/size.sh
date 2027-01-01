show() {
  columns=$(stty size | cut -d ' ' -f 2)
  echo "size: $columns" >> "$EFFECTS/log"
  printf 'now %s columns\n' "$columns"
}
trap show WINCH
show
while :; do sleep 0.02; done
