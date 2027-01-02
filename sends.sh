# On Windows: a run on a Linux machine, for which EveryTest fetches the programs of that system. Preview 3 first, then the build under trial.
set -euo pipefail
export WSL_UTF8=1
work=$(mktemp -d); dist=$PWD/target/dist; repo=$PWD; home=$(cygpath "$USERPROFILE")
mkdir -p "$work/releases/download/preview" "$work/shop/tests" "$home/.ssh"
cp "$dist"/everytest-*.tar.gz "$work/releases/download/preview"
{ echo "# This is a preview of commit $TRIED of today, not a release: things will change."; cat "$dist/SHA256SUMS"; } >"$work/releases/download/preview/SHA256SUMS"
ours=$(cygpath -w "$work/releases"); script=$(cygpath -w "$repo/install.ps1")

echo '=== a Linux machine that takes ssh'
wsl --install Ubuntu-24.04 --no-launch --web-download
linux() { MSYS_NO_PATHCONV=1 wsl -d Ubuntu-24.04 -u root -- "$@"; }
ssh-keygen -qt ed25519 -N '' -f "$home/.ssh/box"
linux sh -ec 'apt-get -qq update; apt-get -qq install -y openssh-server >/dev/null; mkdir -p /run/sshd; useradd -m -s /bin/bash ada; usermod -p "*" ada; install -d -o ada -m 700 /home/ada/.ssh'
linux sh -c 'cat >/home/ada/.ssh/authorized_keys; chown ada /home/ada/.ssh/authorized_keys' <"$home/.ssh/box.pub"
linux /usr/sbin/sshd -D -p 2222 </dev/null >sshd.log 2>&1 &
trap 'wsl --shutdown' EXIT
printf 'Host box\n  HostName 127.0.0.1\n  Port 2222\n  User ada\n  IdentityFile ~/.ssh/box\n  IdentitiesOnly yes\n  UserKnownHostsFile ~/.ssh/known_box\n  StrictHostKeyChecking accept-new\n' >"$home/.ssh/config"
ssh() { /c/Windows/System32/OpenSSH/ssh.exe "$@"; }
for _ in $(seq 30); do ssh -o ConnectTimeout=3 box uname -sm </dev/null && break; sleep 1; done

cd "$work/shop"; echo '{ "name": "shop", "private": true }' >package.json
cat >tests/there.spec.ts <<'T'
import { test, expect } from 'everytest';
test('runs there', () => { expect(process.platform).toBe('linux'); });
T
everytest=$home/.everytest/bin/everytest; red=0
check() {
  "$everytest" --version | tee version; grep -q "$1" version
  ssh box 'rm -rf ~/.everytest ~/.cache/everytest' </dev/null
  "$everytest" check --on ssh://box 2>&1 | tee said || true
  grep -q ' 1 passed' said || { echo "::error::$1 does not run on the Linux machine"; red=1; }
  "$everytest" stop --all
}
echo '=== preview 3'
powershell -NoProfile -ExecutionPolicy Bypass -Command 'irm https://everytest.dev/install.ps1 | iex'; check 47cef057
echo '=== the build under trial'
export EVERYTEST_DOWNLOADS=$ours
powershell -NoProfile -ExecutionPolicy Bypass -File "$script"; check "$TRIED"
exit $red
