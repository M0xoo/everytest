//! A server that is started for the tests, in a container or from an installed program.
//!
//! It ends when its input does. That happens however the plugin ends, so no server is ever left behind.

use std::{
    collections::VecDeque,
    env, fs,
    hash::{BuildHasher, Hasher, RandomState},
    net::TcpListener,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStderr, Command},
    sync::watch,
    time::timeout,
};

/// How many of the last lines a server printed are kept, to say why it ended.
const LINES: usize = 12;
/// How long a server may take to end.
const ENDS_WITHIN: Duration = Duration::from_secs(10);

/// The server becomes the first process of the container, which ends with it. Postgres ends at once on INT, MySQL only on TERM.
const IN_CONTAINER: &str = r#"
exec 3<&0
(cat <&3 >/dev/null; while kill -INT 1 && kill -TERM 1; do sleep 0.1; done) &
case "$1" in /*) ;; *) set -- docker-entrypoint.sh "$@" ;; esac
exec "$@" </dev/null
"#;

pub struct Server {
    process: Mutex<Option<Child>>,
    said: Arc<Mutex<VecDeque<String>>>,
    ended: watch::Receiver<bool>,
    pub port: u16,
    /// All ports, if it listens on more than one.
    pub ports: Vec<u16>,
}

/// A name or a password that nobody else has.
pub fn random() -> String {
    format!("{:016x}", RandomState::new().build_hasher().finish())
}

fn free_port() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(PluginError::internal)?;
    Ok(listener.local_addr().map_err(PluginError::internal)?.port())
}

/// The folders where programs are looked for.
pub fn path() -> Vec<PathBuf> {
    env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect()
}

/// The folders in `parent` whose names begin with `start`, and what is `below` them.
pub fn folders(parent: &str, start: &str, below: &str) -> Vec<PathBuf> {
    let names = fs::read_dir(parent).into_iter().flatten().flatten().map(|entry| entry.file_name());
    let names = names.filter(|name| name.to_string_lossy().starts_with(start));
    names.map(|name| Path::new(parent).join(name).join(below)).collect()
}

impl Server {
    /// Starts `server`, which listens on `ports` in the container and keeps its data below `data`. Without a path, it is
    /// started by the entry point of the image. `{port}` in the environment is the first port outside.
    pub fn in_container(image: &str, ports: &[u16], data: &str, environment: &[(&str, &str)], server: &[&str]) -> Result<Self> {
        let is_there = |name: &&str| path().iter().any(|folder| folder.join(name).is_file());
        let program = ["docker", "podman"].into_iter().find(is_there);
        let program = program.ok_or_else(|| PluginError::invalid(format!("starting {image} needs docker or podman")))?;
        let outside = ports.iter().map(|_| free_port()).collect::<Result<Vec<_>>>()?;
        let mut command = Command::new(program);
        command.args(["run", "--rm", "-i", "--label", "everytest", "--name", &format!("everytest-{}", random())]);
        for (outside, inside) in outside.iter().zip(ports) {
            command.args(["-p", &format!("127.0.0.1:{outside}:{inside}")]);
        }
        command.args(["--tmpfs", data]);
        for (name, value) in environment {
            // Only the name is an argument, as everybody on this computer can read those.
            command.args(["-e", name]).env(name, value.replace("{port}", &outside[0].to_string()));
        }
        command.args(["--entrypoint", "sh", image, "-c", IN_CONTAINER, "sh"]).args(server);
        Self::start(command, outside)
    }

    /// Runs `script`, which gets a port and then `arguments`.
    pub fn from_script(script: &str, arguments: &[&Path], environment: &[(&str, &str)]) -> Result<Self> {
        let port = free_port()?;
        let mut command = Command::new("sh");
        command.args(["-c", script, "sh", &port.to_string()]).args(arguments).envs(environment.iter().copied());
        Self::start(command, vec![port])
    }

    fn start(mut command: Command, ports: Vec<u16>) -> Result<Self> {
        // In a group of its own, as Ctrl-C would end it before it has cleaned up.
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        command.creation_flags(0x200); // CREATE_NEW_PROCESS_GROUP
        command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut process = command.spawn().map_err(|error| PluginError::internal(format!("cannot start the server: {error}")))?;
        let said = Arc::default();
        let (end, ended) = watch::channel(false);
        if let Some(output) = process.stderr.take() {
            tokio::spawn(listen(output, Arc::clone(&said), end));
        }
        Ok(Self { process: Mutex::new(Some(process)), said, ended, port: ports[0], ports })
    }

    /// Fails when the server is not running any more.
    pub fn check(&self) -> Result<()> {
        if !*self.ended.borrow() {
            return Ok(());
        }
        let said: Vec<_> = self.said.lock().unwrap().iter().cloned().collect();
        Err(PluginError::invalid(format!("the server ended:\n{}", said.join("\n"))))
    }

    pub async fn stop(&self) {
        let process = self.process.lock().unwrap().take();
        if let Some(mut process) = process {
            drop(process.stdin.take());
            let _ = timeout(ENDS_WITHIN, process.wait()).await;
        }
    }
}

async fn listen(output: ChildStderr, said: Arc<Mutex<VecDeque<String>>>, end: watch::Sender<bool>) {
    let mut lines = BufReader::new(output).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let mut said = said.lock().unwrap();
        if said.len() == LINES {
            said.pop_front();
        }
        said.push_back(line);
    }
    end.send_replace(true);
}
