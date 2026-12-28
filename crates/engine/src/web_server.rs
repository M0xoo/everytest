//! The servers a config asks for: started before the tests, stopped after them.

use std::{collections::HashMap, path::PathBuf, process::Stdio, time::Duration};

use serde::Deserialize;
use tokio::{
    net::TcpStream,
    process::{Child, Command},
    time::{Instant, sleep, timeout},
};

use crate::{Error, Result};

#[derive(Debug, Clone, Deserialize)]
pub struct WebServer {
    command: String,
    cwd: PathBuf,
    url: Option<String>,
    reuse: bool,
    timeout: u64,
    env: HashMap<String, String>,
}

/// A started server; dropping it stops the whole process group.
pub struct Running {
    process: Child,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.signal(libc::SIGTERM);
    }
}

impl Running {
    /// Stops the server and waits until its port is free again.
    pub async fn stop(mut self) {
        self.signal(libc::SIGTERM);
        if timeout(Duration::from_secs(5), self.process.wait()).await.is_err() {
            self.signal(libc::SIGKILL);
            let _ = self.process.wait().await;
        }
    }

    fn signal(&self, signal: i32) {
        if let Some(group) = self.process.id().and_then(|id| i32::try_from(id).ok()) {
            // SAFETY: signals the group this process leads, which we created for it.
            unsafe { libc::killpg(group, signal) };
        }
    }
}

impl WebServer {
    /// Starts the server and waits until it accepts connections; `None` when one already does.
    pub async fn start(self) -> Result<Option<Running>> {
        let address = self.url.as_deref().map(address_of).transpose()?;
        if let Some(address) = &address
            && accepts(address).await
        {
            if self.reuse {
                return Ok(None);
            }
            return Err(Error::Setup(format!("{address} is already in use; stop that server or set reuseExistingServer")));
        }
        let process = Command::new("sh")
            .args(["-c", &self.command])
            .current_dir(&self.cwd)
            .envs(&self.env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .process_group(0)
            .spawn()
            .map_err(Error::io(format!("cannot run `{}`", self.command)))?;
        let mut running = Running { process };
        let Some(address) = address else { return Ok(Some(running)) };
        let deadline = Instant::now() + Duration::from_millis(self.timeout);
        while !accepts(&address).await {
            if let Ok(Some(status)) = running.process.try_wait() {
                return Err(Error::Setup(format!("`{}` stopped before it was ready ({status})", self.command)));
            }
            if Instant::now() > deadline {
                return Err(Error::Setup(format!("`{}` did not listen on {address} within {}ms", self.command, self.timeout)));
            }
            sleep(Duration::from_millis(20)).await;
        }
        Ok(Some(running))
    }
}

async fn accepts(address: &str) -> bool {
    matches!(timeout(Duration::from_secs(1), TcpStream::connect(address)).await, Ok(Ok(_)))
}

/// `host:port` of a URL.
fn address_of(url: &str) -> Result<String> {
    let invalid = || Error::Setup(format!("{url} is not a web server address"));
    let (scheme, rest) = url.split_once("://").ok_or_else(invalid)?;
    let host = rest.split(['/', '?', '#']).next().filter(|host| !host.is_empty()).ok_or_else(invalid)?;
    let has_port = host.rsplit_once(':').is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    Ok(match (has_port, scheme) {
        (true, _) => host.to_owned(),
        (false, "https") => format!("{host}:443"),
        (false, _) => format!("{host}:80"),
    })
}

#[cfg(test)]
mod tests {
    use super::address_of;

    #[test]
    fn reads_addresses() {
        assert_eq!(address_of("http://localhost:3000/health").unwrap(), "localhost:3000");
        assert_eq!(address_of("https://example.com").unwrap(), "example.com:443");
        assert_eq!(address_of("http://[::1]:80/").unwrap(), "[::1]:80");
        assert!(address_of("localhost").is_err());
    }
}
