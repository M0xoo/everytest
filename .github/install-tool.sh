#!/bin/sh
# Installs a tool on a Linux runner of GitHub Actions, and checks that it is the file we looked at.
# usage: install-tool.sh cargo-deny|gitleaks
set -eu
case "$1" in
  cargo-deny)
    url=https://github.com/EmbarkStudios/cargo-deny/releases/download/0.20.2/cargo-deny-0.20.2-x86_64-unknown-linux-musl.tar.gz
    sum=9f12ed4c49936e09b48bf862b595cde2fe64fcbd9d74dfacac6131ca824c8d5f ;;
  gitleaks)
    url=https://github.com/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_linux_x64.tar.gz
    sum=551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb ;;
  *) echo "unknown tool: $1" >&2; exit 2 ;;
esac
folder=$(mktemp -d)
curl --fail --silent --show-error --location --retry 3 --output "$folder/tool.tar.gz" "$url"
echo "$sum  $folder/tool.tar.gz" | sha256sum --check
tar -xzf "$folder/tool.tar.gz" -C "$folder"
mkdir -p "$HOME/.local/bin"
find "$folder" -type f -name "$1" -exec install {} "$HOME/.local/bin/$1" \;
echo "$HOME/.local/bin" >> "$GITHUB_PATH"
