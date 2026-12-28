stty -echo # before it asks: an answer may come at once
printf 'Password: '
read -r password
stty echo
echo "secret: $password" >> "$EFFECTS/log"
printf '\n%d characters\n' "${#password}"
