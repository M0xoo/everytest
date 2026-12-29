#!/bin/sh
# A machine to reach over SSH that is this one, for the user who runs this: machine.sh start FOLDER | stop FOLDER
# It needs no rights and changes nothing outside of FOLDER, which is also its home directory.
set -e
folder=$2
case $1 in
start)
  mkdir -p "$folder/my home"
  # It has the browsers this user has.
  for cache in Library/Caches .cache; do
    [ -d "$HOME/$cache/ms-playwright" ] || continue
    mkdir -p "$folder/my home/$cache"
    ln -s "$HOME/$cache/ms-playwright" "$folder/my home/$cache/ms-playwright"
  done
  ssh-keygen -q -t ed25519 -N '' -f "$folder/host"
  ssh-keygen -q -t ed25519 -N '' -f "$folder/key"
  cp "$folder/key.pub" "$folder/authorized"
  chmod 600 "$folder/authorized"
  for port in $(jot -r 20 20000 32000 2>/dev/null || shuf -i 20000-32000 -n 20); do
    cat > "$folder/sshd_config" <<END
Port $port
ListenAddress 127.0.0.1
HostKey $folder/host
AuthorizedKeysFile $folder/authorized
PidFile $folder/pid
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
StrictModes no
MaxStartups 100
SetEnv "HOME=$folder/my home" "XDG_CACHE_HOME=$folder/my home/.cache" "XDG_CONFIG_HOME=$folder/my home/.config" "ZDOTDIR=$folder/my home" "PATH=$PATH"
END
    "$(command -v sshd || echo /usr/sbin/sshd)" -f "$folder/sshd_config" -E "$folder/log" || continue
    # It takes the port only after it went to the background, and writes this file when it has it.
    for _ in $(seq 20); do
      [ -s "$folder/pid" ] && break 2
      sleep 0.1
    done
  done
  [ -s "$folder/pid" ] || { cat "$folder/log" >&2; exit 1; }
  echo "[127.0.0.1]:$port $(cut -d' ' -f1,2 "$folder/host.pub")" > "$folder/known"
  cat > "$folder/ssh_config" <<END
Host box
  HostName 127.0.0.1
  Port $port
  IdentityFile $folder/key
Host stranger
  HostName 127.0.0.1
  Port $port
  IdentityFile $folder/key
  UserKnownHostsFile /dev/null
Host locked
  HostName 127.0.0.1
  Port $port
  IdentityFile $folder/host
Host behind
  HostName 127.0.0.1
  Port $port
  IdentityFile $folder/key
  ProxyJump locked
Host asking
  HostName 127.0.0.1
  Port $port
  IdentityFile $folder/key
  ProxyJump curious
Host curious
  HostName 127.0.0.1
  Port $port
  IdentityFile $folder/key
  UserKnownHostsFile /dev/null
  StrictHostKeyChecking ask
Host nobody
  HostName 127.0.0.1
  Port 1
Host *
  IdentitiesOnly yes
  UserKnownHostsFile $folder/known
  StrictHostKeyChecking yes
END
  ;;
stop)
  if [ -f "$folder/pid" ]; then kill "$(cat "$folder/pid")"; fi
  ;;
esac
