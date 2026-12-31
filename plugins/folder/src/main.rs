//! Runs tests on this computer, in a folder that no other run uses at that time. It is no wall: they can read all that whoever
//! started them can read.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex as Held, Weak},
    time::Duration,
};

use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result, Setting,
    connection::{DATA, Data, ENDED, Ended, KIND, PLACE, SAID, SANDBOX, START, STAYS, Said, Start, Target, WRITE},
    from_json, serve, to_json,
};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::Mutex,
    task::JoinHandle,
    time::timeout,
};

/// What programs of this computer need to work at all. All else, and with it every secret, stays outside.
const NEEDED: &[&str] = &[
    "APPDATA",
    "COMSPEC",
    "DEVELOPER_DIR",
    "DISPLAY",
    "EVERYTEST_NODE",
    "HOME",
    "LANG",
    "LOCALAPPDATA",
    "LOGNAME",
    "NUMBER_OF_PROCESSORS",
    "PATH",
    "PATHEXT",
    "PLAYWRIGHT_BROWSERS_PATH",
    "PROCESSOR_ARCHITECTURE",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "SHELL",
    "SYSTEMDRIVE",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "USER",
    "USERNAME",
    "USERPROFILE",
    "WAYLAND_DISPLAY",
    "WINDIR",
    "XAUTHORITY",
];
const NEEDED_FAMILIES: &[&str] = &["LC_", "XDG_"];
/// How long the program may take to end what it started.
const FAREWELL: Duration = Duration::from_secs(5);
/// How long its output is still read once it has ended, as something that it started may hold it open.
const REST: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Folder {
    /// Those of all places that are open.
    programs: Held<Vec<Weak<Program>>>,
}

#[derive(Default)]
struct Program {
    input: Mutex<Option<ChildStdin>>,
    running: Held<Option<JoinHandle<()>>>,
}

struct Place {
    name: String,
    events: Events,
    program: Arc<Program>,
    /// Nobody else has the place for as long as this is open, however this process ends.
    _mine: fs::File,
}

impl Plugin for Folder {
    type Session = Place;

    fn name(&self) -> &str {
        "folder"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn about(&self) -> &str {
        "a folder of its own on this computer. Tests can still read your other files."
    }

    fn actions(&self) -> Vec<Action> {
        Vec::new()
    }

    fn kinds(&self) -> Vec<String> {
        [KIND, SANDBOX, STAYS].map(str::to_owned).to_vec()
    }

    fn options(&self) -> Option<Vec<Setting>> {
        Some(Vec::new())
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Place> {
        let Target { directory, .. } = from_json(config)?;
        let locks = cache().ok_or_else(|| PluginError::internal("there is no home directory"))?.join("sandboxes");
        let taken = take(&locks, &directory);
        let (name, mine) = taken.map_err(|error| PluginError::internal(format!("cannot use {}: {error}", locks.display())))?;
        let program = Arc::new(Program::default());
        self.programs.lock().unwrap().push(Arc::downgrade(&program));
        Ok(Place { name, events, program, _mine: mine })
    }

    async fn call(&self, place: &Place, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            START => place.start(&from_json(params)?).await?,
            WRITE => {
                let mut input = place.program.input.lock().await;
                let input = input.as_mut().ok_or_else(|| PluginError::invalid("nothing was started"))?;
                let written = input.write_all(&from_json::<Data>(params)?.data).await;
                written.map_err(|error| PluginError::closed(format!("the program has ended: {error}")))?;
            }
            _ => return Err(PluginError::unsupported(action)),
        }
        to_json(&())
    }

    async fn close(&self, place: &Place) -> Result<()> {
        place.program.end().await;
        Ok(())
    }

    /// EveryTest is gone, maybe without a word.
    async fn shutdown(&self) {
        let programs = std::mem::take(&mut *self.programs.lock().unwrap());
        for program in programs.iter().filter_map(Weak::upgrade) {
            program.end().await;
        }
    }
}

impl Program {
    /// It hears that nobody is there any more, and ends what it started.
    async fn end(&self) {
        self.input.lock().await.take();
        let running = self.running.lock().unwrap().take();
        if let Some(mut running) = running
            && timeout(FAREWELL, &mut running).await.is_err()
        {
            running.abort();
        }
    }
}

impl Place {
    async fn start(&self, start: &Start) -> Result<()> {
        // Without a shell in between if it is a program of this computer.
        let mut command = match start.here.split_first() {
            Some((program, arguments)) => {
                let mut command = Command::new(program);
                command.args(arguments);
                command
            }
            None => shell(&start.command),
        };
        let needed = env::vars_os().filter(|(name, _)| name.to_str().is_some_and(is_needed));
        // Whoever kills this plugin does not kill the program, which still has to end what it started.
        #[cfg(unix)]
        command.process_group(0);
        let mut process = command
            .env_clear()
            .envs(needed)
            .env(PLACE, &self.name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| PluginError::internal(format!("cannot start a program here: {error}")))?;
        *self.program.input.lock().await = process.stdin.take();
        *self.program.running.lock().unwrap() = Some(tokio::spawn(follow(process, self.events.clone())));
        Ok(())
    }
}

/// Passes on what the program does until it ends.
async fn follow(mut process: Child, events: Events) {
    let (Some(mut output), Some(errors)) = (process.stdout.take(), process.stderr.take()) else { return };
    let pass_on = async {
        let mut buffer = vec![0; 32 * 1024];
        while let Ok(count @ 1..) = output.read(&mut buffer).await {
            emit(&events, DATA, &Data { data: buffer[..count].to_vec() });
        }
    };
    let listen = async {
        let mut lines = BufReader::new(errors).lines();
        while let Ok(Some(text)) = lines.next_line().await {
            emit(&events, SAID, &Said { text });
        }
    };
    let all = async { tokio::join!(pass_on, listen) };
    tokio::pin!(all);
    let mut is_read = false;
    let status = loop {
        tokio::select! {
            status = process.wait() => break status,
            _ = &mut all, if !is_read => is_read = true,
        }
    };
    if !is_read {
        let _ = timeout(REST, all).await;
    }
    emit(&events, ENDED, &Ended { code: status.ok().map(code), lost: None });
}

#[cfg(unix)]
fn code(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or_default())
}

#[cfg(windows)]
fn code(status: std::process::ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

#[cfg(unix)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", command]);
    shell
}

#[cfg(windows)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("cmd");
    shell.raw_arg(format!("/D /S /C \"{command}\""));
    shell
}

fn emit(events: &Events, name: &str, data: &impl serde::Serialize) {
    if let Ok(data) = to_json(data) {
        events.emit(name, data);
    }
}

fn is_needed(name: &str) -> bool {
    // Windows does not care how the name of a variable is written.
    let name = if cfg!(windows) { name.to_uppercase() } else { name.to_owned() };
    NEEDED.contains(&name.as_str()) || NEEDED_FAMILIES.iter().any(|family| name.starts_with(family))
}

/// Where EveryTest keeps things.
fn cache() -> Option<PathBuf> {
    let folder = |name: &str| env::var_os(name).filter(|path| !path.is_empty()).map(PathBuf::from);
    let home = || if cfg!(windows) { env::home_dir() } else { folder("HOME") };
    Some(folder("XDG_CACHE_HOME").or_else(|| Some(home()?.join(".cache")))?.join("everytest"))
}

/// The place for `project` with the lowest number that no other run has, so that a test that waits is found again.
fn take(locks: &Path, project: &Path) -> io::Result<(String, fs::File)> {
    fs::create_dir_all(locks)?;
    let project: String =
        Sha256::digest(project.as_os_str().as_encoded_bytes()).iter().take(4).map(|byte| format!("{byte:02x}")).collect();
    for number in 1_u32.. {
        let name = format!("{project}-{number}");
        let file = fs::File::options().create(true).append(true).open(locks.join(&name))?;
        match file.try_lock() {
            Ok(()) => return Ok((name, file)),
            Err(fs::TryLockError::WouldBlock) => {}
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    Err(io::Error::other("too many runs at once"))
}

#[tokio::main]
async fn main() -> io::Result<()> {
    serve(Folder::default()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_runs_of_a_project_get_two_places_and_the_next_one_the_first() {
        let locks = env::temp_dir().join(format!("everytest-folder-{}", std::process::id()));
        let [shop, other] = ["/shop", "/other"].map(Path::new);
        let (first, one) = take(&locks, shop).unwrap();
        let (second, _two) = take(&locks, shop).unwrap();
        assert_eq!(first.strip_suffix("-1"), second.strip_suffix("-2"));
        assert_ne!(take(&locks, other).unwrap().0, first);
        drop(one);
        assert_eq!(take(&locks, shop).unwrap().0, first);
        fs::remove_dir_all(locks).unwrap();
    }
}
