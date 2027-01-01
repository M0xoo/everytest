# Sets the computer it runs on aside for one run of a server of EveryTest, and gives it back.
#   look | start OWNER NAME SECONDS SYSTEM PROCESSOR MEMORY | stop OWNER NAME | watch CLAIM
# Who has the computer is what a link says, as only one of several can make it: OWNER:NAME:END, the end in seconds since 1970.
link=$HOME/.everytest-machine
# The home directory of what runs. Its name is short, for the sockets in it, and has no dot, as many tools leave out what has one.
run=$HOME/everytest-run

claimed() { readlink "$link" 2>/dev/null; }

system() { case $(uname -s) in Darwin) echo macos ;; Linux) echo linux ;; *) uname -s ;; esac; }
processor() { case $(uname -m) in aarch64 | arm64) echo arm64 ;; x86_64 | amd64) echo x64 ;; *) uname -m ;; esac; }
memory() {
  if [ -r /proc/meminfo ]; then
    awk '/^MemTotal/ { print int($2 / 1048576 + 0.5) }' /proc/meminfo
  else
    echo $(($(sysctl -n hw.memsize) / 1073741824))
  fi
}

# The processes of the run, whose folder is $gone by now: those with its home directory, and those that are in it. A Mac does not
# tell the first of its own programs, such as sh.
theirs() {
  if [ -d /proc/self ]; then
    grep -lzxF "HOME=$run" /proc/[0-9]*/environ 2>/dev/null | cut -d/ -f3
    find /proc -maxdepth 2 -name cwd \( -lname "$gone" -o -lname "$gone/*" \) 2>/dev/null | cut -d/ -f3
  else
    ps -Axww -E -o pid=,command= | home="HOME=$run" awk '
      { home = ENVIRON["home"]; at = index($0, " " home); after = substr($0, at + length(home) + 1, 1) }
      at && (after == " " || after == "") && $2 != "awk" { print $1 }'
    lsof -a -u "$(id -u)" -d cwd -Fpn 2>/dev/null | gone="n$(cd "$gone" && pwd -P)" awk '
      /^p/ { pid = substr($0, 2) }
      /^n/ && index($0 "/", ENVIRON["gone"] "/") == 1 { print pid }'
  fi
}

# Ends all of the run that has the claim $1.
clear() {
  gone=$HOME/.everytest-gone-$$
  if mv "$run" "$gone" 2>/dev/null; then
    for _ in 1 2 3 4 5 6 7 8 9 10; do
      pids=$(theirs)
      [ -n "$pids" ] || break
      kill -9 $pids 2>/dev/null
      sleep 0.1
    done
    for left in "$gone" "$run"; do
      [ -e "$left" ] || continue
      chmod -R u+rwX "$left" 2>/dev/null
      rm -rf "$left" 2>/dev/null
    done
  else
    # Somebody else does it at this moment, or stopped in the middle.
    for _ in 1 2 3 4 5 6 7 8 9 10; do
      [ "$(claimed)" = "$1" ] || return 0
      sleep 1
    done
  fi
  [ "$(claimed)" != "$1" ] || rm -f "$link"
  [ ! -e "$gone" ] || { echo "cannot delete $gone, which a run left" >&2; return 1; }
}

# Whoever has it longer than was agreed loses it, also if the computer was off in between.
clear_old() {
  claim=$(claimed)
  [ -n "$claim" ] && [ "$(date +%s)" -ge "${claim##*:}" ] && clear "$claim"
  :
}

# What a program needs to run as if this folder was the home of somebody new, who has the same programs.
prepare() {
  mkdir -p "$run/tmp"
  chmod 700 "$run"
  case "$SHELL" in *csh) login=-c ;; *) login=-lc ;; esac
  "${SHELL:-/bin/sh}" $login env 2>/dev/null </dev/null | sed -n 's/^PATH=//p' | tail -n 1 >"$run/.path"
  [ -s "$run/.path" ] || printf '%s\n' "$PATH" >"$run/.path"
  # The system's own settings of a shell may have changed it.
  echo 'PATH=$(cat "$HOME/.path"); export PATH' | tee "$run/.profile" >"$run/.zprofile"
  browsers=
  for cache in "$HOME/Library/Caches" "$HOME/.cache"; do
    [ ! -d "$cache/ms-playwright" ] || browsers=$cache/ms-playwright
  done
  {
    echo "[ \"\$0\" = $1 ] || { echo 'another run has this machine by now' >&2; exit 1; }"
    echo 'HOME=$HOME/everytest-run; TMPDIR=$HOME/tmp; export HOME TMPDIR'
    echo 'PATH=$(cat "$HOME/.path"); export PATH'
    echo 'unset XDG_CACHE_HOME XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME ZDOTDIR ENV BASH_ENV'
    [ -z "$browsers" ] || echo "PLAYWRIGHT_BROWSERS_PATH=\${PLAYWRIGHT_BROWSERS_PATH:-'$browsers'}; export PLAYWRIGHT_BROWSERS_PATH"
    echo 'cd; exec sh -c "$1"'
  } >"$run/.enter.new"
  mv "$run/.enter.new" "$run/.enter"
}

case $1 in
look)
  clear_old
  claim=$(claimed)
  echo "$(getconf _NPROCESSORS_ONLN) $(memory) ${claim%:*}"
  ;;
start)
  [ -z "$5" ] || [ "$5" = "$(system)" ] || { echo other; exit; }
  [ -z "$6" ] || [ "$6" = "$(processor)" ] || { echo other; exit; }
  [ "$7" -le "$(memory)" ] || { echo other; exit; }
  clear_old
  claim=$2:$3:$(($(date +%s) + $4))
  # The name of a server can begin with a dash.
  if ln -s -- "$claim" "$link" 2>/dev/null; then
    # `nohup` refuses to start anything on a Mac over SSH.
    (trap '' HUP; exec sh "$0" watch "$claim") >/dev/null 2>&1 </dev/null &
  fi
  case $(claimed) in
  "$2:$3:"*)
    [ -f "$run/.enter" ] || prepare "$3"
    echo on
    ;;
  '') echo "cannot be set aside" ;;
  *) echo taken ;;
  esac
  ;;
stop)
  claim=$(claimed)
  case $claim in "$2:$3:"*) clear "$claim" ;; esac
  ;;
watch)
  while [ "$(claimed)" = "$2" ]; do
    clear_old
    sleep 2
  done
  ;;
esac
