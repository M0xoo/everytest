//! The servers a config asks for: started before the tests, stopped after them.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::Deserialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    process::{Child, Command},
    task::JoinSet,
    time::{Instant, sleep, timeout},
};

use crate::{
    Error, Result,
    ground::Server,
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
    /// Whether it sees only `env`, and what to do about an address in use is said for `everytest.yml`.
    #[serde(skip)]
    is_of_ground: bool,
}

/// A started server; dropping it stops the whole process group.
pub struct Running {
    command: String,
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

/// Ends a process and all it started when it is dropped.
pub struct Group(Option<u32>);

impl Group {
    pub fn of(process: &Child) -> Self {
        Self(process.id())
    }

    /// Lets go of what still runs.
    pub fn leave(mut self) {
        self.0 = None;
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        end(self.0, Ending::Forced);
    }
}

#[cfg(unix)]
pub fn shell(command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", command]).process_group(0);
    shell
}

#[cfg(windows)]
pub fn shell(command: &str) -> Command {
    let mut shell = Command::new("cmd");
    // The shell has rules of its own for quotes, and takes off the outer ones.
    shell.args(["/D", "/S", "/C"]).raw_arg(format!("\"{command}\""));
    shell
}

impl Running {
    /// What to say about a server that has ended, though nobody asked it to. A command that only starts one may end.
    pub async fn complaint(&mut self) -> Option<String> {
        let status = self.process.try_wait().ok()??;
        let address = self.address.as_ref()?;
        (!accepts(address).await).then(|| format!("`{}` stopped during the run ({status})", self.command))
    }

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
    /// What `everytest.yml` starts.
    pub fn of_ground(server: &Server, folder: &Path, env: &HashMap<String, String>) -> Self {
        let mut env = env.clone();
        env.extend(server.port.map(|port| ("PORT".to_owned(), port.to_string())));
        Self {
            command: server.run.clone(),
            cwd: folder.to_owned(),
            url: Some(server.ready.clone()),
            reuse: false,
            timeout: server.within,
            env,
            name: server.name.clone(),
            shows_stdout: false,
            shows_stderr: true,
            is_of_ground: true,
        }
    }

    /// Starts the server and waits until it accepts connections; `None` when one already does. `on` is what the user calls this
    /// machine, if it is not their own.
    pub async fn start(self, console: Console, color: bool, on: Option<String>) -> Result<Option<Running>> {
        let address = self.url.as_deref().map(address_of).transpose()?;
        if let Some(address) = &address
            && accepts(address).await
        {
            if self.reuse {
                if let Some(on) = on {
                    let what = "tests use what answers there, which may be of another project";
                    console.error_line(format_args!(
                        "  ! {address} on {on} was in use already, so `{}` was not started: {what}",
                        self.command
                    ));
                }
                return Ok(None);
            }
            let place = on.map(|on| format!(" on {on}, perhaps by a run of another project")).unwrap_or_default();
            let help = if self.is_of_ground {
                format!(
                    "so `{}` cannot use it. Stop what runs there, or write {{port}} in place of the number, in `run` and in `ready`, for \
                     a port of its own",
                    self.command
                )
            } else {
                "stop that server or set reuseExistingServer".to_owned()
            };
            return Err(Error::Setup(format!("{address} is already in use{place}; {help}")));
        }
        let pipe = |is_shown: bool| if is_shown { Stdio::piped() } else { Stdio::null() };
        let mut command = shell(&self.command);
        if self.is_of_ground {
            command.env_clear();
        }
        let mut process = command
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
        let mut running = Running { command: self.command.clone(), process, printing, address: address.clone() };
        let Some(address) = address else { return Ok(Some(running)) };
        let deadline = Instant::now() + Duration::from_millis(self.timeout);
        while !serves(&address).await {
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

/// Whether somebody is behind the port. A program that only looks whether it is free opens it for a moment, too, and
/// all connections of that moment break. Servers end theirs at once when we end ours; few keep them.
async fn serves(address: &str) -> bool {
    let limit = Duration::from_secs(1);
    let Ok(Ok(mut stream)) = timeout(limit, TcpStream::connect(address)).await else { return false };
    stream.shutdown().await.is_ok() && !matches!(timeout(limit, stream.read(&mut [0])).await, Ok(Err(_)))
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
    use std::collections::HashMap;

    use crate::output::Console;

    use super::{WebServer, accepts, address_of};

    #[cfg(unix)]
    #[tokio::test]
    async fn waits_for_what_the_shell_started() {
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
            env: HashMap::new(),
            name: "WebServer".to_owned(),
            shows_stdout: false,
            shows_stderr: false,
            is_of_ground: false,
        };
        server.start(Console::default(), false, None).await.unwrap().unwrap().stop().await;
        assert!(!accepts("127.0.0.1:47319").await);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn ends_what_the_shell_started() {
        let server = "$l = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 47319); $l.Start(); Start-Sleep 60";
        let server = WebServer {
            command: format!("cmd /C powershell -NoProfile -Command \"{server}\""),
            cwd: std::env::temp_dir(),
            url: Some("http://127.0.0.1:47319".to_owned()),
            reuse: false,
            timeout: 20_000,
            env: HashMap::new(),
            name: "WebServer".to_owned(),
            shows_stdout: false,
            shows_stderr: false,
            is_of_ground: false,
        };
        let running = server.start(Console::default(), false, None).await.unwrap().unwrap();
        assert!(accepts("127.0.0.1:47319").await);
        running.stop().await;
        assert!(!accepts("127.0.0.1:47319").await);
    }

    #[test]
    fn reads_addresses() {
        assert_eq!(address_of("http://localhost:3000/health").unwrap(), "localhost:3000");
        assert_eq!(address_of("https://example.com").unwrap(), "example.com:443");
        assert_eq!(address_of("http://[::1]:80/").unwrap(), "[::1]:80");
        assert!(address_of("localhost").is_err());
    }
}
