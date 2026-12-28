//! Ports of a real device that lead to this computer. The device forgets them by itself only when it is unplugged, so a process
//! of its own takes them back once whoever asked for them is gone.

use std::{env, process::Stdio, time::Duration};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, stdin},
    process::{Child, ChildStdin, Command},
    time::timeout,
};

use crate::adb::Adb;

/// What the program is called with to be that process.
pub const KEEPER: &str = "keep-ports";
const ENDS_WITHIN: Duration = Duration::from_secs(10);

pub struct Ports {
    keeper: Child,
    taken: ChildStdin,
}

impl Ports {
    pub fn of(adb: &Adb) -> Result<Self> {
        let mut command = Command::new(env::current_exe().map_err(PluginError::internal)?);
        command.args([KEEPER, &adb.serial]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        // It has to outlive what ends this process.
        #[cfg(unix)]
        command.process_group(0);
        let mut keeper = command.spawn().map_err(PluginError::internal)?;
        let taken = keeper.stdin.take().ok_or_else(|| PluginError::internal("the process has no input"))?;
        Ok(Self { keeper, taken })
    }

    pub async fn take(&mut self, port: u16) -> Result<()> {
        self.taken.write_all(format!("{port}\n").as_bytes()).await.map_err(PluginError::internal)
    }

    pub async fn end(mut self) {
        drop(self.taken);
        let _ = timeout(ENDS_WITHIN, self.keeper.wait()).await;
    }
}

/// Reads ports, and takes them back when there is nobody left to read from.
pub async fn keep(serial: String) {
    let (adb, mut ports, mut lines) = (Adb { serial }, Vec::new(), BufReader::new(stdin()).lines());
    while let Ok(Some(port)) = lines.next_line().await {
        ports.extend(port.parse::<u16>());
    }
    for port in ports {
        let _ = adb.end_reverse(port).await;
    }
}
