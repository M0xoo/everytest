printf 'Password: '
read -rs password
echo "secret: $password" >> "$EFFECTS/log"
printf '\n%d characters\n' "${#password}"
