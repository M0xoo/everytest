printf 'Name? '
read -r name
echo "ask: $name" >> "$EFFECTS/log"
printf 'Hello %s\n' "$name"
