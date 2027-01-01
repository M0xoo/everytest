//! What tests change on a device, its settings and its apps, and how that is undone.
//!
//! Several sessions may use one device, and any of them can be killed. So what was there before is kept on the device,
//! and so is who uses it: every session has a shell there that holds a lock for as long as its connection is open. The
//! one that goes last, for whatever reason, puts everything back.

use std::time::Duration;

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

use crate::{adb::Adb, refusals::explained};

/// Where all of it is kept. It goes with the last session.
pub const FOLDER: &str = "/data/local/tmp/everytest-settings";

/// What undoes a change is written down once, with a name, before the change is made.
const NOTES: &str = r##"
remember() { grep -q "# $1\$" before 2> /dev/null || echo "$2 # $1" >> before; }
setting() {
  value=$(settings get $1 $2) || return
  case $value in
    null) remember $2 "settings delete $1 $2" ;;
    *) remember $2 "settings put $1 $2 '$value'" ;;
  esac
}
"##;

/// `flock` gives a lock back when what holds it ends. Under `lock` only one session at a time comes or goes; all that
/// are here share `users`, which only the last one can have for itself.
const HOLD: &str = r#"
trap '' HUP
umask 0
# nobody has to see how windows come and go, or answer that something is slow, and the screen stays on
changes='global/window_animation_scale=0 global/transition_animation_scale=0 global/animator_duration_scale=0
  global/hide_error_dialogs=1 system/screen_off_timeout=1800000'
mkdir -p $folder && cd $folder || exit
{
  (
    flock 9 || exit
    # the last session took it all away while this one waited
    [ -e lock ] || { echo again; exit 1; }
    flock -s 8 || exit
    for change in $changes; do
      place=${change%%/*} name=${change#*/}
      setting $place ${name%=*} && settings put $place ${name%=*} ${name#*=} || exit
    done
  ) 9> lock && echo ready && cat > /dev/null
  (
    flock 9
    # who waits for the other lock must not find this one still taken
    flock -n 8 || { flock -u 8; exit; }
    while read -r undo; do
      eval "$undo" < /dev/null > /dev/null 2>&1 || echo "$undo"
    done < before > left
    if [ -s left ]; then mv left before; else rm -rf $folder; fi
  ) 9> lock > /dev/null 2>&1
} 8> users 2>&1
"#;

/// Wakes a real device, which goes back to sleep in the end if it slept. Fails if it wants to know who is there.
const WAKE: &str = r#"
is_ready() { dumpsys power | grep -q mWakefulness=Awake && ! dumpsys window policy | grep -qiE '^ *m?(Is)?showing=true'; }
is_ready && exit
dumpsys power | grep -q mWakefulness=Awake || ( flock 9; remember sleep 'input keyevent SLEEP' ) 9> lock
input keyevent WAKEUP
wm dismiss-keyguard
for i in $(seq 20); do is_ready && exit; sleep 0.1; done
exit 1
"#;

/// Sets where the device is, until the last session puts back what is written to `before`.
/// An app may listen to either of the two.
pub fn place(latitude: f64, longitude: f64) -> String {
    let both = |command: &str| ["gps", "network"].map(|name| format!("cmd location providers {}", command.replace('$', name)));
    let at = format!("set-test-provider-location $ --location {latitude},{longitude} --accuracy 1");
    let set = both(&at).join(" && ");
    let allow = "appops set com.android.shell android:mock_location";
    let undo = format!("{}; {allow} default", both("remove-test-provider $").join("; "));
    let add = [both("add-test-provider $"), both("set-test-provider-enabled $ true")].concat().join(" && ");
    format!("{allow} allow; {{ {set}; }} || {{ echo '{undo}' >> /data/local/tmp/everytest-settings/before; {add} && {set}; }}")
}

/// The shell protocol's way to say that there is no more input.
const NO_MORE: [u8; 5] = [4, 0, 0, 0, 0];
const RESTORES_WITHIN: Duration = Duration::from_secs(20);

/// Runs `change` after `notes` wrote down how to undo it, with `remember` and `setting`.
pub async fn change(adb: &Adb, notes: &str, change: &str) -> Result<String> {
    adb.shell(&format!("{NOTES} cd {FOLDER} && {{ ( flock 9; {notes} ) 9> lock; }} && {change}")).await
}

pub async fn wake(adb: &Adb) -> Result<()> {
    if adb.run(&format!("cd {FOLDER}; {NOTES}{WAKE}")).await?.code == 0 {
        return Ok(());
    }
    let why = format!("{} is locked. Unlock it: its screen then stays on as long as tests run", adb.serial);
    Err(PluginError::invalid(why))
}

/// The device is set up for tests while there is one.
pub struct Hold(TcpStream);

impl Hold {
    pub async fn take(adb: &Adb) -> Result<Self> {
        loop {
            if let Some(hold) = Self::try_take(adb).await? {
                return Ok(hold);
            }
        }
    }

    /// Nothing if the session before was just leaving.
    async fn try_take(adb: &Adb) -> Result<Option<Self>> {
        let mut shell = adb.open(&format!("shell,v2,raw:folder={FOLDER}{NOTES}{HOLD}")).await?;
        let mut said = Vec::new();
        while !String::from_utf8_lossy(&said).contains("ready") {
            let mut part = [0; 1024];
            match shell.read(&mut part).await {
                Ok(size) if size > 0 => said.extend_from_slice(&part[..size]),
                _ => {
                    let said = String::from_utf8_lossy(&said).into_owned();
                    if said.contains("again") {
                        return Ok(None);
                    }
                    let why = explained(&said).unwrap_or(said);
                    return Err(PluginError::invalid(format!("cannot change the settings of {}: {why}", adb.serial)));
                }
            }
        }
        Ok(Some(Self(shell)))
    }

    /// Whether the connection broke, and with it the hold.
    pub fn is_gone(&self) -> bool {
        !matches!(self.0.try_read(&mut [0; 64]), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
    }

    /// Returns once the settings are back, if nobody else needs them.
    pub async fn end(mut self) {
        if self.0.write_all(&NO_MORE).await.is_ok() {
            let _ = timeout(RESTORES_WITHIN, self.0.read_to_end(&mut Vec::new())).await;
        }
    }
}
