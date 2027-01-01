# A full-screen menu: arrows move, Enter chooses.
choices=(Apple Banana Cherry Date)
at=0
keys=
printf '\033[?1049h\033[?25l'
while :; do
  printf '\033[H'
  for i in "${!choices[@]}"; do
    if [ "$i" = "$at" ]; then printf '\033[7m> %s\033[0m\033[K\r\n' "${choices[i]}"; else printf '  %s\033[K\r\n' "${choices[i]}"; fi
  done
  read -rsn1 key
  if [ "$key" = $'\033' ]; then
    read -rsn2 key
    keys+=$key
    [ "$key" = '[B' ] && [ "$at" -lt 3 ] && at=$((at + 1))
    [ "$key" = '[A' ] && [ "$at" -gt 0 ] && at=$((at - 1))
  elif [ -z "$key" ]; then
    break
  fi
done
echo "menu: $keys, ${choices[at]}" >> "$EFFECTS/log"
printf '\033[?25h\033[?1049lYou chose %s\n' "${choices[at]}"
