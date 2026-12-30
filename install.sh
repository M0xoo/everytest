#!/bin/sh
# Installs EveryTest, or updates it:
#
#   curl -fsSL https://everytest.dev/install.sh | sh
#
# These variables change what it does:
#
#   EVERYTEST_VERSION         what to install: a version such as 0.1.0, `latest`, or `preview`, which is what you get if not set
#   EVERYTEST_INSTALL         where to: the programs go into its folder `bin`; ~/.everytest if not set
#   EVERYTEST_NO_MODIFY_PATH  set to 1 to leave the files of your shell alone
#   EVERYTEST_DOWNLOADS       where the releases are, for a copy of your own: an address, or a folder that begins with /
#   EVERYTEST_SYSTEM          for another computer than this one, such as linux-arm64
#
# To uninstall: delete ~/.everytest, and the line with `# everytest` that this added to the file of your shell.
set -eu

say() { printf '%s\n' "$*"; }

fail() {
  printf 'everytest was not installed: %s\n' "$*" >&2
  exit 1
}

has() { command -v "$1" >/dev/null 2>&1; }

system() {
  [ -z "${EVERYTEST_SYSTEM:-}" ] || { say "$EVERYTEST_SYSTEM"; return; }
  processor=$(uname -m)
  case $(uname -s) in
    Darwin)
      os=macos
      # A shell that runs through Rosetta believes the processor is Intel's.
      [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" != 1 ] || processor=arm64
      ;;
    Linux) os=linux ;;
    *) fail "there is no build for $(uname -s) yet" ;;
  esac
  case $processor in
    arm64 | aarch64) say "$os-arm64" ;;
    x86_64 | amd64) say "$os-x86_64" ;;
    *) fail "there is no build for $processor processors yet" ;;
  esac
}

download() {
  case $1 in /*) cp "$1" "$2" || fail "cannot copy $1"; return ;; esac
  if has curl; then
    curl -fsSL --retry 3 -o "$2" "$1"
  elif has wget; then
    wget -q -O "$2" "$1"
  else
    fail "it needs curl or wget"
  fi || fail "cannot download $1"
}

# How big a download is, if that can be told before.
size() {
  case $1 in
    /*) [ ! -f "$1" ] || wc -c <"$1" ;;
    *) ! has curl || curl -fsSLI "$1" 2>/dev/null | tr -d '\r' | awk 'tolower($1) == "content-length:" { size = $2 } END { print size }' ;;
  esac | awk '$1 > 0 { printf " (%.1f MB)", $1 / 1000000 }'
}

checksum() {
  if has sha256sum; then
    sha256sum "$1"
  elif has shasum; then
    shasum -a 256 "$1"
  else
    openssl dgst -sha256 -r "$1"
  fi | cut -d ' ' -f 1
}

# Adds a line to a file of a shell, unless it is there.
add() {
  if ! grep -qsF "$2" "$1"; then
    mkdir -p "$(dirname "$1")"
    printf '\n%s\n' "$2" >>"$1"
  fi
  say "  $1"
}

put_on_path() {
  case ":$PATH:" in *":$bin:"*) return ;; esac
  # Written with $HOME, so that the line is still right on another computer.
  case $bin in "$HOME"/*) shown="\$HOME${bin#"$HOME"}" ;; *) shown=$bin ;; esac
  line="export PATH=\"$shown:\$PATH\" # everytest"
  shell=$(basename "${SHELL:-sh}")
  [ "$shell" != fish ] || line="set -gx PATH \"$shown\" \$PATH # everytest"
  say
  if [ "${EVERYTEST_NO_MODIFY_PATH:-}" = 1 ]; then
    say "Put it on your PATH with this line in the file of your shell:"
  else
    say "It is on the PATH of new terminals, through a line in:"
    case $shell in
      zsh) add "${ZDOTDIR:-$HOME}/.zshrc" "$line" ;;
      fish) add "${XDG_CONFIG_HOME:-$HOME/.config}/fish/conf.d/everytest.fish" "$line" ;;
      bash)
        add "$HOME/.bashrc" "$line"
        # A login shell reads only the first of these.
        for file in .bash_profile .bash_login .profile; do
          [ ! -f "$HOME/$file" ] || break
        done
        add "$HOME/$file" "$line"
        ;;
      *) add "$HOME/.profile" "$line" ;;
    esac
    say
    say "To use it in this terminal too:"
  fi
  say
  say "  ${line% # everytest}"
}

main() {
  downloads=${EVERYTEST_DOWNLOADS:-https://github.com/M0xoo/everytest/releases}
  bin=${EVERYTEST_INSTALL:-$HOME/.everytest}/bin
  case $bin in /*) ;; *) bin=$PWD/$bin ;; esac
  name=everytest-$(system)
  # Until the release there are only previews. Then this is `latest`.
  wanted=${EVERYTEST_VERSION:-preview}
  case $wanted in
    preview) from=$downloads/download/preview ;;
    latest) from=$downloads/latest/download ;;
    *-preview.*) from=$downloads/download/preview ;;
    *) from=$downloads/download/v${wanted#v} ;;
  esac

  mkdir -p "$bin" || fail "cannot write to $bin"
  # Next to where it goes, so that every program is put in place in one step.
  draft=$(mktemp -d "$bin/.install.XXXXXX") || fail "cannot write to $bin"
  trap 'rm -rf "$draft"' EXIT
  trap 'exit 1' HUP INT TERM

  say "Downloading $name$(size "$from/$name.tar.gz") from $from"
  download "$from/SHA256SUMS" "$draft/SHA256SUMS"
  # Only the newest preview is kept.
  case $wanted in
    *-preview.*) grep -q "^# .* commit ${wanted##*.} " "$draft/SHA256SUMS" || fail "a newer preview took the place of $wanted; update EveryTest" ;;
  esac
  download "$from/$name.tar.gz" "$draft/$name.tar.gz"
  expected=$(awk -v file="$name.tar.gz" '$2 == file { print $1 }' "$draft/SHA256SUMS")
  [ -n "$expected" ] || fail "$from/SHA256SUMS does not list $name.tar.gz"
  [ "$(checksum "$draft/$name.tar.gz")" = "$expected" ] || fail "the download of $name.tar.gz is damaged; try again"
  tar -xzf "$draft/$name.tar.gz" -C "$draft" || fail "cannot unpack $name.tar.gz"
  if [ -n "${EVERYTEST_SYSTEM:-}" ]; then
    version="everytest for $EVERYTEST_SYSTEM"
  else
    version=$("$draft/$name/everytest" --version) || fail "it does not run on this computer"
  fi

  # `everytest` comes last: once it is new, so are its plugins.
  for file in "$draft/$name"/everytest-* "$draft/$name/everytest"; do
    mv -f "$file" "$bin/"
  done
  say "Installed $version in $bin"
  # A preview says there which commit it is.
  sed -n 's/^# //p' "$draft/SHA256SUMS"
  [ -z "${EVERYTEST_SYSTEM:-}" ] || return 0
  put_on_path
  say
  say "Then, in your project: everytest check"
  # Until the release the guide is only there.
  say "How to begin: https://github.com/M0xoo/everytest/blob/main/site/docs/getting-started.md#write-a-first-test"
}

# On the last line, so that a download that stops half-way does nothing.
main
