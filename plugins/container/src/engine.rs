//! Docker, or Podman, which takes the same commands.

use std::{
    collections::VecDeque,
    env,
    fmt::Write,
    hash::{BuildHasher, Hasher, RandomState},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};

use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::{Child, Command},
    time::{Instant, sleep},
};

use crate::options::Options;

/// The name of all images that are kept; the tag says which.
const KEPT: &str = "everytest-kept";
/// How many of them stay.
const MOST: usize = 5;
/// How many of the last lines are worth showing.
const LINES: usize = 12;
/// How often it says that it is still at it, as whoever waits gives up on a sandbox that is silent.
const SIGN_OF_LIFE: Duration = Duration::from_secs(10);
/// The first program of the container. Its input ends however this process ends, and then the container does.
const WAITS: &str = "echo ready; cat >/dev/null; exit 0";

type Result<T> = std::result::Result<T, String>;

/// The program for containers of this computer.
fn engine() -> Result<PathBuf> {
    let folders: Vec<_> = env::var_os("PATH").iter().flat_map(env::split_paths).collect();
    let find = |name: &str| {
        let file = format!("{name}{}", env::consts::EXE_SUFFIX);
        folders.iter().map(|folder| folder.join(&file)).find(|file| file.is_file())
    };
    find("docker").or_else(|| find("podman")).ok_or_else(|| "a container needs Docker or Podman, and neither is installed".into())
}

/// What a command prints, or what it complains of.
async fn ask(given: &[&str]) -> Result<String> {
    let engine = engine()?;
    let done = Command::new(&engine).args(given).stdin(Stdio::null()).output().await;
    let done = done.map_err(|error| format!("cannot run {}: {error}", engine.display()))?;
    if done.status.success() {
        return Ok(String::from_utf8_lossy(&done.stdout).trim().to_owned());
    }
    let said = String::from_utf8_lossy(&done.stderr).trim().to_owned();
    Err(if said.is_empty() { format!("`{} {}` failed", engine.display(), given.join(" ")) } else { said })
}

/// Fails with the reason if there can be no container here.
pub async fn check() -> Result<()> {
    ask(&["info"]).await.map(|_| ())
}

fn kept(name: &str) -> String {
    format!("{KEPT}:{name}")
}

pub async fn find_kept(name: &str) -> Result<()> {
    ask(&["image", "inspect", &kept(name)]).await.map(|_| ()).map_err(|_| format!("nothing is kept as {name}"))
}

pub struct Container {
    name: String,
    /// The container ends with it.
    _process: Child,
}

impl Container {
    /// Starts one, after its image was fetched if it is not there.
    pub async fn open(options: &Options, say: &(dyn Fn(String) + Send + Sync)) -> Result<Self> {
        let name = format!("everytest-{:016x}", RandomState::new().build_hasher().finish());
        let image = options.from.as_deref().map_or_else(|| options.image.clone(), kept);
        let (memory, processors) = (format!("{}m", options.memory), options.processors.to_string());
        let mut command = Command::new(engine()?);
        command.args(["run", "--rm", "-i", "--name", &name, "--entrypoint", "sh"]);
        command.args(["--memory", &memory, "--memory-swap", &memory, "--cpus", &processors]);
        command.args(["--pids-limit", &options.processes.to_string()]);
        // Podman would give it 10 s to end by itself.
        command.args(["--stop-timeout", "0"]);
        // Browsers need more of it than containers have. It counts as memory.
        command.args(["--shm-size", &memory]);
        if !options.has_network {
            command.args(["--network", "none"]);
        }
        command.args([&*image, "-c", WAITS]);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        // Whoever kills this plugin does not kill the client, which has to see the end of its input.
        #[cfg(unix)]
        command.process_group(0);
        let mut process = command.spawn().map_err(|error| format!("cannot start a container: {error}"))?;
        let (Some(mut output), Some(errors)) = (process.stdout.take(), process.stderr.take()) else {
            return Err("cannot hear of a container".into());
        };
        let container = Self { name, _process: process };
        let since = Instant::now();
        let mut errors = BufReader::new(errors).lines();
        let mut said = VecDeque::new();
        let mut is_ready = [0; 5];
        let ready = output.read_exact(&mut is_ready);
        tokio::pin!(ready);
        let mut has_errors = true;
        let is_ready = loop {
            tokio::select! {
                ready = &mut ready => break ready.is_ok(),
                line = errors.next_line(), if has_errors => match line {
                    Ok(Some(line)) => {
                        say(line.clone());
                        said.push_back(line);
                        if said.len() > LINES {
                            said.pop_front();
                        }
                    }
                    _ => has_errors = false,
                },
                () = sleep(SIGN_OF_LIFE) => say(format!("Still at it, after {} s", since.elapsed().as_secs())),
            }
        };
        if !is_ready {
            while let (true, Ok(Some(line))) = (has_errors, errors.next_line().await) {
                said.push_back(line);
            }
            let said = said.iter().fold(String::new(), |mut all, line| {
                let _ = write!(all, "\n    {line}");
                all
            });
            return Err(format!("a container of {image} did not start:{said}"));
        }
        // It would wait if nobody read what it says later.
        tokio::spawn(async move { while let Ok(Some(_)) = errors.next_line().await {} });
        Ok(container)
    }

    /// Starts a program in it.
    pub fn run(&self, command: &str) -> Result<Child> {
        let mut program = Command::new(engine()?);
        // Podman would hold back a Ctrl-P, as it may be the first of the keys that detach.
        program.args(["exec", "-i", "--detach-keys=", &self.name, "sh", "-c", command]);
        program.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        program.spawn().map_err(|error| format!("cannot start a program in the container: {error}"))
    }

    pub async fn is_on(&self) -> bool {
        ask(&["container", "inspect", &self.name]).await.is_ok()
    }

    /// Keeps its files under `name`, for later ones. The oldest that were kept go.
    pub async fn keep(self, name: &str) -> Result<()> {
        let is_kept = ask(&["commit", &self.name, &kept(name)]).await;
        self.end().await;
        is_kept?;
        // Newest first.
        let all = ask(&["image", "ls", KEPT, "--format", "{{.Tag}}"]).await.unwrap_or_default();
        for old in all.lines().filter(|tag| *tag != name).skip(MOST - 1) {
            // One that is in use stays.
            let _ = ask(&["image", "rm", &kept(old)]).await;
        }
        Ok(())
    }

    /// Ends it with all that runs in it. Once this is over, nothing of it is left.
    pub async fn end(self) {
        let _ = ask(&["rm", "-f", "-v", &self.name]).await;
    }
}
