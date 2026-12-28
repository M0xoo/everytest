trap 'echo "serve: stopped" >> "$EFFECTS/log"; echo stopped; exit 130' INT
echo serving
while :; do sleep 0.02; done
