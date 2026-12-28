trap 'echo "serve: stopped" >> "$EFFECTS/log"; echo stopped; exit 130' INT
echo serving
# A `sleep` that ends just as Control+C arrives would make bash forget its trap.
while :; do read -rt 1; done
