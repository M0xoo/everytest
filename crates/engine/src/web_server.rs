//! The servers a config asks for: started before the tests, stopped after them.

use std::{collections::HashMap, path::PathBuf, process::Stdio, time::Duration};

use serde::Deserialize;
use tokio::{
    net::{TcpStream, lookup_host},
    process::{Child, Command},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};

use crate::{
    Error, Result,
    output::{Console, Output},
    worker::forward,
};

#[derive(Debug, Clone, Deserialize)]
pub struct WebServer {
    command: String,
    cwd: PathBuf,
    url: Option<String>,
    reuse: bool,
    timeout: u64,
    env: HashMap<String, String>,
    /// Stands before what it prints.
    name: String,
    shows_stdout: bool,
    shows_stderr: bool,
}

/// A started server; dropping it stops the whole process group.
pub struct Running {
    process: Child,
    printing: JoinSet<()>,
    address: Option<String>,
}

impl Drop for Running {
    fn drop(&mut self) {
        end(self.process.id(), Ending::Asked);
    }
}

#[derive(Clone, Copy)]
enum Ending {
    Asked,
    Forced,
}

#[cfg(unix)]
fn end(group: Option<u32>, ending: Ending) {
    let signal = match ending {
        Ending::Asked => libc::SIGTERM,
        Ending::Forced => libc::SIGKILL,
    };
    if let Some(group) = group.and_then(|id| i32::try_from(id).ok()) {
        // SAFETY: signals the group a server leads, which we created for it.
        unsafe { libc::killpg(group, signal) };
    }
}

/// Ends the shell and what it started. Windows has no way to ask programs without a window, so that both are the same.
#[cfg(windows)]
fn end(leader: Option<u32>, _: Ending) {
    if let Some(leader) = leader {
        let mut command = std::process::Command::new("taskkill");
        command.args(["/T", "/F", "/PID", &leader.to_string()]);
        let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

#[cfg(unix)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", command]).process_group(0);
    shell
}

#[cfg(windows)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("cmd");
    // The shell has rules of its own for quotes, and takes off the outer ones.
    shell.args(["/D", "/S", "/C"]).raw_arg(format!("\"{command}\""));
    shell
}

impl Running {
    /// Stops the server and waits until its port is free again.
    pub async fn stop(mut self) {
        const PATIENCE: Duration = Duration::from_secs(5);
        // Once the leader has ended it no longer has an id, but others of its group may go on.
        let group = self.process.id();
        end(group, Ending::Asked);
        if timeout(PATIENCE, self.ended()).await.is_err() {
            end(group, Ending::Forced);
            let _ = timeout(PATIENCE, self.ended()).await;
        }
        // A process it left behind can keep the pipes open forever.
        let _ = timeout(Duration::from_millis(200), async { while self.printing.join_next().await.is_some() {} }).await;
    }

    /// The command runs in a shell, which may end before the server it started.
    async fn ended(&mut self) {
        let _ = self.process.wait().await;
        if let Some(address) = &self.address {
            while accepts(address).await {
                sleep(Duration::from_millis(5)).await;
            }
        }
    }
}

impl WebServer {
    /// Starts the server and waits until it accepts connections; `None` when one already does.
    pub async fn start(self, console: Console, color: bool) -> Result<Option<Running>> {
        let address = self.url.as_deref().map(address_of).transpose()?;
        if let Some(address) = &address
            && accepts(address).await
        {
            if self.reuse {
                return Ok(None);
            }
            return Err(Error::Setup(format!("{address} is already in use; stop that server or set reuseExistingServer")));
        }
        let pipe = |is_shown: bool| if is_shown { Stdio::piped() } else { Stdio::null() };
        let mut process = shell(&self.command)
            .current_dir(&self.cwd)
            .envs(&self.env)
            .stdin(Stdio::null())
            .stdout(pipe(self.shows_stdout))
            .stderr(pipe(self.shows_stderr))
            .spawn()
            .map_err(Error::io(format!("cannot run `{}`", self.command)))?;
        let prefix = if color { format!("\x1b[2m[{}]\x1b[22m ", self.name) } else { format!("[{}] ", self.name) };
        let mut printing = JoinSet::new();
        if let Some(out) = process.stdout.take() {
            let prefix = prefix.clone();
            printing.spawn(forward(out, move |line| Output::Out(format!("{prefix}{line}")), console.clone()));
        }
        if let Some(err) = process.stderr.take() {
            printing.spawn(forward(err, move |line| Output::Err(format!("{prefix}{line}")), console));
        }
        let mut running = Running { process, printing, address: address.clone() };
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
    // A name can stand for several places, of which the server may use only one.
    let Ok(places) = lookup_host(address).await else { return false };
    let mut tries = JoinSet::new();
    for place in places {
        // Windows takes two seconds to find that a port of this computer is closed, and no time if it is open.
        let is_told_at_once = cfg!(windows) && place.ip().is_loopback();
        let patience = Duration::from_millis(if is_told_at_once { 100 } else { 1000 });
        tries.spawn(async move { matches!(timeout(patience, TcpStream::connect(place)).await, Ok(Ok(_))) });
    }
    while let Some(tried) = tries.join_next().await {
        if matches!(tried, Ok(true)) {
            return true;
        }
    }
    false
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

    #[cfg(unix)]
    #[tokio::test]
    async fn waits_for_what_the_shell_started() {
        use super::{WebServer, accepts};
        use crate::output::Console;

        // The shell ends at once; the server takes its time.
        let server = "import os, signal, socket, time
def leave(*_):
    time.sleep(0.3)
    os._exit(0)
signal.signal(signal.SIGTERM, leave)
listener = socket.create_server(('127.0.0.1', 47319))
while True: listener.accept()";
        let server = WebServer {
            command: format!("python3 -c \"{server}\" & wait"),
            cwd: std::env::temp_dir(),
            url: Some("http://127.0.0.1:47319".to_owned()),
            reuse: false,
            timeout: 10_000,
            env: std::collections::HashMap::new(),
            name: "WebServer".to_owned(),
            shows_stdout: false,
            shows_stderr: false,
        };
        server.start(Console::default(), false).await.unwrap().unwrap().stop().await;
        assert!(!accepts("127.0.0.1:47319").await);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn ends_what_the_shell_started() {
        use super::{WebServer, accepts};
        use crate::output::Console;

        let server = "$l = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 47319); $l.Start(); Start-Sleep 60";
        let server = WebServer {
            command: format!("cmd /C powershell -NoProfile -Command \"{server}\""),
            cwd: std::env::temp_dir(),
            url: Some("http://127.0.0.1:47319".to_owned()),
            reuse: false,
            timeout: 20_000,
            env: std::collections::HashMap::new(),
            name: "WebServer".to_owned(),
            shows_stdout: false,
            shows_stderr: false,
        };
        let running = server.start(Console::default(), false).await.unwrap().unwrap();
        assert!(accepts("127.0.0.1:47319").await);
        running.stop().await;
        assert!(!accepts("127.0.0.1:47319").await);
    }

    #[tokio::test]
    async fn finds_a_server_in_one_of_the_places_of_its_name() {
        use super::accepts;

        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("localhost:{}", server.local_addr().unwrap().port());
        assert!(accepts(&address).await);
        drop(server);
        let asked = std::time::Instant::now();
        assert!(!accepts(&address).await);
        assert!(asked.elapsed().as_millis() < 500, "{:?}", asked.elapsed());
    }

    #[test]
    fn reads_addresses() {
        assert_eq!(address_of("http://localhost:3000/health").unwrap(), "localhost:3000");
        assert_eq!(address_of("https://example.com").unwrap(), "example.com:443");
        assert_eq!(address_of("http://[::1]:80/").unwrap(), "[::1]:80");
        assert!(address_of("localhost").is_err());
    }
}
