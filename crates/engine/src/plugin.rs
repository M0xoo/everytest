//! Runs a plugin that this command itself uses, and asks it things.

use std::{
    collections::{BTreeMap, HashMap},
    env, fs, io, iter, mem,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use everytest_protocol::{
    ErrorCode, Hello, Json, Manifest, Message, Method, PROTOCOL_VERSION, PluginError, Request, SessionId, connection::STAYS,
    from_json, read_frame, to_json, write_frame,
};
use serde::Serialize;
use serde_json::json;
use tokio::{
    io::{AsyncRead, AsyncWrite, BufReader},
    process::{Child, Command},
    sync::{Notify, mpsc, oneshot},
    task::JoinHandle,
    time::{sleep, timeout},
};

use crate::{Error, Result, Tied, hash, runtime, starting};

/// How long a plugin may take to say what it is.
const GREETING: Duration = Duration::from_secs(10);
/// How long it may take to end what it started, once nobody needs it any more.
const FAREWELL: Duration = Duration::from_secs(10);

pub type Answer = std::result::Result<Option<Json>, PluginError>;
pub type Event = (String, Option<Json>);

#[derive(Default)]
struct Waiting {
    has_ended: bool,
    calls: HashMap<u64, oneshot::Sender<Answer>>,
    sessions: HashMap<SessionId, mpsc::UnboundedSender<Event>>,
}

pub struct Plugin {
    pub manifest: Manifest,
    requests: mpsc::UnboundedSender<Request>,
    waiting: Arc<Mutex<Waiting>>,
    next: AtomicU64,
    crash: Arc<Notify>,
    /// Dropped with it, which says that nobody needs it any more.
    _needed: oneshot::Sender<()>,
    ending: Leaving,
}

/// Those that nobody needs any more and that may still have to end what they started.
static LEAVING: Mutex<Vec<JoinHandle<bool>>> = Mutex::new(Vec::new());

/// Whether a plugin ended by itself, once nobody needs it any more.
struct Leaving(Option<JoinHandle<bool>>);

impl Drop for Leaving {
    fn drop(&mut self) {
        let mut leaving = LEAVING.lock().unwrap();
        leaving.retain(|plugin| !plugin.is_finished());
        leaving.extend(self.0.take());
    }
}

/// Waits for the plugins that nobody needs any more. They end with this process, whether they cleaned up or not.
pub async fn farewell() {
    let leaving = mem::take(&mut *LEAVING.lock().unwrap());
    for plugin in leaving {
        let _ = plugin.await;
    }
}

/// What keeps a plugin going.
pub enum Held {
    /// What it started ends with it, such as the `ssh` to a jump host.
    Process(Box<Child>, Tied),
    /// Whoever is at its other end sees to the plugin there.
    Connection(Box<dyn Send>),
}

fn gone() -> PluginError {
    PluginError::closed("the plugin stopped")
}

/// What came of [`Plugin::send`].
pub fn received(answer: std::result::Result<Answer, oneshot::error::RecvError>) -> Answer {
    answer.map_err(|_| gone())?
}

/// Keeps Ctrl-C from a program that has something to finish: the terminal would tell it as well.
pub fn apart(command: &mut Command) {
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(0x200); // CREATE_NEW_PROCESS_GROUP
}

/// Runs the program of a plugin.
pub fn command(program: &Path) -> Command {
    // Windows would not know what to do with a script.
    let is_script = program.extension().is_some_and(|extension| extension == "mjs" || extension == "js");
    let mut command = if is_script { Command::new("node") } else { Command::new(program) };
    command.args(is_script.then_some(program));
    command.env(runtime::EXECUTABLE, env::current_exe().unwrap_or_default());
    command
}

/// Where the plugin `name` is: a path as seen from `directory`, or a program called `everytest-<name>`. A folder has a program
/// called `plugin` or `plugin.mjs`.
pub fn locate(name: &str, directory: &Path) -> Option<PathBuf> {
    if name.contains(['/', '\\']) {
        let path = directory.join(name);
        let inside = ["plugin.mjs".to_owned(), format!("plugin{}", env::consts::EXE_SUFFIX)].map(|file| path.join(file));
        return iter::once(path).chain(inside).find(|path| path.is_file());
    }
    let file = format!("everytest-{name}{}", env::consts::EXE_SUFFIX);
    let folders = beside().into_iter().chain(env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>());
    folders.map(|folder| folder.join(&file)).find(|path| path.is_file())
}

/// All there is to a plugin that a file in `directory` names by its path: its content, or that of every file of its folder.
pub fn content(name: &str, directory: &Path, program: &Path) -> io::Result<Vec<u8>> {
    let folder = directory.join(name);
    if !folder.is_dir() {
        return fs::read(program);
    }
    let (mut files, mut folders) = (Vec::new(), vec![folder.clone()]);
    while let Some(next) = folders.pop() {
        for item in fs::read_dir(next)? {
            let item = item?;
            let path = item.path();
            if item.file_type()?.is_dir() {
                folders.push(path);
            } else if path.is_dir() {
                return Err(io::Error::other(format!("{} is a link to a folder, which no checksum covers", path.display())));
            } else {
                let name = path.strip_prefix(&folder).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                files.push(json!([name, hash(&fs::read(&path)?)]).to_string());
            }
        }
    }
    files.sort();
    Ok(files.join("\n").into_bytes())
}

/// The app, whose program has a name like those of the plugins.
pub const STUDIO: &str = "studio";

/// The plugins that are there by name: next to us, and on the path. Of two with the same name, the one that is used.
pub fn installed() -> BTreeMap<String, PathBuf> {
    let on_path = env::var_os("PATH").unwrap_or_default();
    let mut found = BTreeMap::new();
    for folder in beside().into_iter().chain(env::split_paths(&on_path)) {
        for program in fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
            let name = program.file_name().and_then(|name| name.to_str()).and_then(|name| name.strip_prefix("everytest-"));
            let Some(name) = name.and_then(|name| name.strip_suffix(env::consts::EXE_SUFFIX)) else { continue };
            if !name.is_empty() && name != STUDIO && is_program(&program) {
                found.entry(name.to_owned()).or_insert(program);
            }
        }
    }
    found
}

#[cfg(unix)]
pub fn is_program(file: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(file).is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
pub fn is_program(file: &Path) -> bool {
    file.is_file()
}

/// Starts a plugin only to ask what it is.
pub async fn describe(program: &Path, name: &str) -> Result<Manifest> {
    Ok(Plugin::start(program, name).await?.manifest)
}

/// Where the programs are that came with this one.
pub fn beside() -> Option<PathBuf> {
    Some(env::current_exe().ok()?.canonicalize().ok()?.parent()?.to_owned())
}

/// Whether it came with EveryTest.
pub fn is_ours(program: &Path) -> bool {
    beside().is_some_and(|folder| program.parent().and_then(|parent| parent.canonicalize().ok()) == Some(folder))
}

impl Plugin {
    pub async fn start(program: &Path, name: &str) -> Result<Self> {
        Self::start_without(program, name, &[]).await
    }

    /// Starts it without these variables of the environment, which are for another plugin.
    pub async fn start_without(program: &Path, name: &str, kept: &[String]) -> Result<Self> {
        let failed = |problem: String| Error::Setup(format!("the plugin {name} {problem}"));
        let mut command = command(program);
        for name in kept {
            command.env_remove(name);
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        apart(&mut command);
        let mut process = starting::start(&mut command).map_err(|error| failed(format!("does not start: {error}")))?;
        let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            return Err(failed("has no stdin or stdout".into()));
        };
        let tied = Tied::to(&process).map_err(|error| failed(format!("does not start: {error}")))?;
        Self::over(output, input, Held::Process(Box::new(process), tied), name).await
    }

    /// The plugin at the other end of `output` and `input`, which last as long as `held`.
    pub async fn over(
        output: impl AsyncRead + Send + Unpin + 'static,
        mut input: impl AsyncWrite + Send + Unpin + 'static,
        mut held: Held,
        name: &str,
    ) -> Result<Self> {
        let failed = |problem: String| Error::Setup(format!("the plugin {name} {problem}"));
        let (requests, mut outgoing) = mpsc::unbounded_channel::<Request>();
        let crash = Arc::new(Notify::new());
        let crashes = Arc::clone(&crash);
        let (needed, unneeded) = oneshot::channel::<()>();
        // What waits in a place that stays goes on without its plugin.
        let stays = Arc::new(AtomicBool::new(false));
        let lets_go = Arc::clone(&stays);
        let ending = tokio::spawn(async move {
            let serves = async move {
                while let Some(request) = outgoing.recv().await {
                    if write_frame(&mut input, &request).await.is_err() {
                        break;
                    }
                }
            };
            // The end of its input tells it to clean up and end. Killed, it would leave what it started, such as a sandbox.
            let ends = async {
                serves.await;
                match &mut held {
                    Held::Process(process, _) => process.wait().await.is_ok(),
                    Held::Connection(_) => true,
                }
            };
            let has_ended = tokio::select! {
                has_ended = ends => has_ended,
                () = crashes.notified() => false,
                // One that reads nothing never sees the end of its input.
                () = async { _ = unneeded.await; sleep(FAREWELL).await } => false,
            };
            if let Held::Process(mut process, tied) = held {
                if !has_ended {
                    let _ = process.start_kill();
                } else if lets_go.load(Ordering::Relaxed) {
                    tied.leave();
                }
            }
            has_ended
        });
        let waiting = Arc::new(Mutex::new(Waiting::default()));
        tokio::spawn(read(output, Arc::clone(&waiting), name.to_owned()));
        let mut plugin = Self {
            manifest: Manifest {
                name: String::new(),
                version: String::new(),
                protocol: PROTOCOL_VERSION,
                kinds: Vec::new(),
                about: String::new(),
                keeps: Vec::new(),
                options: None,
                actions: Vec::new(),
            },
            requests,
            waiting,
            next: AtomicU64::new(1),
            crash,
            _needed: needed,
            ending: Leaving(Some(ending)),
        };
        let hello = plugin.ask(Method::Hello, None, None, &Hello { protocol: PROTOCOL_VERSION });
        let answer = timeout(GREETING, hello).await.map_err(|_| failed("does not answer `hello`".into()))?;
        let answer = answer.map_err(|error| match error.code {
            ErrorCode::Closed => failed("stopped before it answered `hello`".into()),
            _ => failed(format!("refuses `hello`: {error}")),
        })?;
        let manifest: Manifest =
            from_json(answer.as_deref()).map_err(|error| failed(format!("answers `hello` wrongly: {error}")))?;
        plugin.manifest = manifest.understood().map_err(|problem| failed(format!("cannot be used: {problem}")))?;
        stays.store(plugin.manifest.kinds.iter().any(|kind| kind == STAYS), Ordering::Relaxed);
        Ok(plugin)
    }

    /// Asks for something and waits for the answer.
    pub async fn ask(&self, method: Method, session: Option<SessionId>, action: Option<&str>, params: &impl Serialize) -> Answer {
        received(self.send(method, session, action, params)?.await)
    }

    /// Asks for something, after all that was asked before. The answer can be waited for later.
    pub fn send(
        &self,
        method: Method,
        session: Option<SessionId>,
        action: Option<&str>,
        params: &impl Serialize,
    ) -> std::result::Result<oneshot::Receiver<Answer>, PluginError> {
        let params = Some(to_json(params)?);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, answer) = oneshot::channel();
        {
            let mut waiting = self.waiting.lock().unwrap();
            if waiting.has_ended {
                return Err(gone());
            }
            waiting.calls.insert(id, sender);
        }
        let _ = self.requests.send(Request { id, method, session, action: action.map(ToOwned::to_owned), params });
        Ok(answer)
    }

    /// Opens a session and answers with what happens in it.
    pub async fn open(
        &self,
        params: &impl Serialize,
    ) -> std::result::Result<(SessionId, mpsc::UnboundedReceiver<Event>), PluginError> {
        let session = from_json(self.ask(Method::Open, None, None, params).await?.as_deref())?;
        let (sender, events) = mpsc::unbounded_channel();
        self.waiting.lock().unwrap().sessions.insert(session, sender);
        Ok((session, events))
    }

    /// Closes its stdin, and answers whether it ends by itself.
    pub async fn hang_up(self, patience: Duration) -> bool {
        let Self { requests, crash, mut ending, .. } = self;
        drop(requests);
        let Some(plugin) = &mut ending.0 else { return false };
        let Ok(ended) = timeout(patience, plugin).await else {
            crash.notify_one();
            return false;
        };
        ending.0 = None;
        ended.unwrap_or_default()
    }

    /// Asks for something nobody waits for.
    pub fn tell(&self, method: Method, session: SessionId) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let _ = self.requests.send(Request { id, method, session: Some(session), action: None, params: None });
    }

    pub fn has_ended(&self) -> bool {
        self.waiting.lock().unwrap().has_ended
    }

    /// Kills it, as a crash would.
    pub fn kill(&self) {
        self.crash.notify_one();
    }
}

async fn read(output: impl AsyncRead + Unpin, waiting: Arc<Mutex<Waiting>>, name: String) {
    let mut reader = BufReader::with_capacity(64 * 1024, output);
    let mut buffer = String::new();
    loop {
        let message = match read_frame::<Message, _>(&mut reader, &mut buffer).await {
            Ok(Some(message)) => message,
            Ok(None) => break,
            Err(error) => {
                eprintln!("  ! the plugin {name} sent something that is no message: {error}");
                break;
            }
        };
        let mut waiting = waiting.lock().unwrap();
        if let Some(id) = message.id {
            if let Some(call) = waiting.calls.remove(&id) {
                let _ = call.send(message.error.map_or(Ok(message.result), Err));
            }
        } else if let (Some(session), Some(event)) = (message.session, message.event)
            && let Some(events) = waiting.sessions.get(&session)
        {
            let _ = events.send((event, message.data));
        }
    }
    let mut waiting = waiting.lock().unwrap();
    waiting.has_ended = true;
    waiting.calls.clear();
    waiting.sessions.clear();
}

#[cfg(test)]
mod tests {
    use tokio::{io::duplex, time::Instant};

    use super::*;

    /// A plugin that answers `hello` and then reads nothing more.
    async fn deaf() -> Plugin {
        let (ours, theirs) = duplex(256);
        let (output, input) = tokio::io::split(ours);
        let held = tokio::spawn(async move {
            let (heard, mut said) = tokio::io::split(theirs);
            let mut heard = BufReader::new(heard);
            let hello = read_frame::<Request, _>(&mut heard, &mut String::new()).await.unwrap().unwrap();
            let manifest =
                json!({ "name": "deaf", "version": "1.0.0", "protocol": PROTOCOL_VERSION, "kinds": ["report"], "actions": [] });
            write_frame(&mut said, &json!({ "id": hello.id, "result": manifest })).await.unwrap();
            std::future::pending::<()>().await;
        });
        Plugin::over(output, input, Held::Connection(Box::new(held)), "deaf").await.unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_plugin_that_reads_nothing_more_is_not_waited_for_without_end() {
        let plugin = deaf().await;
        for _ in 0..100 {
            plugin.tell(Method::Close, 1);
        }
        let began = Instant::now();
        drop(plugin);
        timeout(FAREWELL * 2, farewell()).await.expect("it is still waited for");
        assert!(began.elapsed() >= FAREWELL);
    }
}
