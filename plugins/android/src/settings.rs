//! The settings of a device that tests change, and how they come back.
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

use crate::adb::Adb;

/// `flock` gives a lock back when what holds it ends. Under `lock` only one session at a time comes or goes; all that
/// are here share `users`, which only the last one can have for itself.
const HOLD: &str = r#"
trap '' HUP
umask 0
# nobody has to see how windows come and go, or answer that something is slow
changes='window_animation_scale=0 transition_animation_scale=0 animator_duration_scale=0 hide_error_dialogs=1'
mkdir -p /data/local/tmp/everytest-settings && cd /data/local/tmp/everytest-settings || exit
{
  (
    flock 9 || exit
    if [ ! -e before ]; then
      for change in $changes; do
        name=${change%=*}
        value=$(settings get global $name) || exit
        case $value in
          null) echo "settings delete global $name" ;;
          *) echo "settings put global $name '$value'" ;;
        esac
      done > new && mv new before || exit
    fi
    flock -s 8 || exit
    for change in $changes; do
      settings put global ${change%=*} ${change#*=} || exit
    done
  ) 9> lock && echo ready && cat > /dev/null
  (
    flock 9
    # who waits for the other lock must not find this one still taken
    flock -n 8 || { flock -u 8; exit; }
    [ -e before ] && . ./before && rm before
  ) 9> lock > /dev/null 2>&1
} 8> users 2>&1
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

/// The device is set up for tests while there is one.
pub struct Hold(TcpStream);

impl Hold {
    pub async fn take(adb: &Adb) -> Result<Self> {
        let mut shell = adb.open(&format!("shell,v2,raw:{HOLD}")).await?;
        let mut said = Vec::new();
        while !String::from_utf8_lossy(&said).contains("ready") {
            let mut part = [0; 1024];
            match shell.read(&mut part).await {
                Ok(size) if size > 0 => said.extend_from_slice(&part[..size]),
                _ => {
                    let said = String::from_utf8_lossy(&said).into_owned();
                    return Err(PluginError::internal(format!("cannot change the settings of {}: {said}", adb.serial)));
                }
            }
        }
        Ok(Self(shell))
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
