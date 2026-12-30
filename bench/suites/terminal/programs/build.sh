echo build >> "$EFFECTS/log"
printf '\033[32mcompiled\033[0m\n'
sleep 0.1
printf '\033[31mfailed\033[0m\n'
exit 3
