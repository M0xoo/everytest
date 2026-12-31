//! Starts plugins and routes calls between them and the workers.

use std::{
    collections::{BTreeMap, HashMap},
    env, fs, mem,
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, SystemTime},
};

use everytest_protocol::{
    Destination, Forecast, Hello, Json, Message, Method, PROTOCOL_VERSION, Phase, PluginError, Request, SECRET, SessionId,
    TYPING_INTO, Typed, from_json, read_frame, to_json, write_frame,
};
use serde::Deserialize;
use tokio::{
    io::{BufReader, BufWriter},
    process::{Child, ChildStdin, ChildStdout, Command},
    runtime::Handle,
    sync::{Notify, mpsc},
    task::JoinSet,
    time::timeout,
};

use crate::{
    Error, hash,
    output::Console,
    plugin::{command, content, is_ours, locate},
    trust::{self, Named},
    worker::{Call, Outbox, ToWorker, WorkerId},
};

/// How long a plugin may take to end what it has started. A browser may need 12 seconds.
const ENDS_WITHIN: Duration = Duration::from_secs(15);

/// Who gets the answer to a request.
enum Caller {
    Engine,
    Worker { worker: WorkerId, outbox: Outbox, id: u64, method: Method, typing: Option<Box<Typing>>, console: Console },
}

/// What a worker in Node says about a call that types. Ours take care of that themselves.
#[derive(Deserialize)]
struct Typing {
    title: String,
    /// The title without what is typed.
    hidden: String,
    text: String,
    /// Whether more of the title is typed after this.
    #[serde(default)]
    goes_on: bool,
    #[serde(skip)]
    console: Console,
}

impl Typing {
    fn of(call: &Call, console: &Console) -> Option<Self> {
        const TYPING: [&str; 5] = ["expect", "fill", "key_up", "press", "types_secret"];
        #[derive(Deserialize)]
        struct Params {
            typing: Option<Typing>,
        }
        if !TYPING.contains(&call.action.as_deref()?) {
            return None;
        }
        let Params { typing } = from_json(call.params.as_deref()).ok()?;
        let typing = Self { console: console.clone(), ..typing? };
        if call.action.as_deref() == Some("expect") {
            // Its title does not say what is expected.
            return Some(typing);
        }
        console.mask().hide(&typing.title, &typing.hidden, (!typing.goes_on).then_some(&typing.text));
        if call.action.as_deref() == Some("key_up") {
            // Nobody is going to say where that was typed.
            console.mask().know(&typing.title, true);
        }
        Some(typing)
    }

    /// Takes in where it went. It stays hidden when nobody says.
    fn went(&self, answer: Option<&serde_json::value::RawValue>) {
        let Ok(Typed { is_secret }) = from_json(answer) else { return };
        if is_secret {
            self.console.mask().add(&self.text);
        } else if self.goes_on {
            return;
        }
        self.console.mask().know(&self.title, is_secret);
    }
}

#[derive(Clone)]
struct Owner {
    worker: WorkerId,
    outbox: Outbox,
    console: Console,
}

#[derive(Default)]
struct Routes {
    next: u64,
    /// Why the plugin cannot take calls any more.
    failure: Option<PluginError>,
    callers: HashMap<u64, Caller>,
    sessions: HashMap<SessionId, Owner>,
}

struct Plugin {
    name: String,
    executable: PathBuf,
    /// When the executable was last changed, as it was at the start.
    built: Option<SystemTime>,
    requests: mpsc::UnboundedSender<Request>,
    routes: Mutex<Routes>,
    /// Told once nothing more comes from it.
    gone: Notify,
    /// Told when nobody waits for it any more.
    given_up: Notify,
    console: Console,
}

/// A program that the config puts in the place of a name.
#[derive(Clone, PartialEq)]
struct StandIn {
    /// As the config calls it, seen from `root`.
    called: String,
    root: PathBuf,
    program: PathBuf,
    /// Of what the user agreed to.
    checksum: String,
}

impl StandIn {
    fn checksum(&self) -> Option<String> {
        content(&self.called, &self.root, &self.program).ok().map(|content| hash(&content))
    }
}

/// Fixtures are looked up where nobody knows of a run, and there is one run at a time.
static STAND_INS: RwLock<BTreeMap<String, StandIn>> = RwLock::new(BTreeMap::new());

fn stand_in(name: &str) -> Option<StandIn> {
    STAND_INS.read().unwrap().get(name).cloned()
}

/// The running plugins, by name.
pub struct Plugins {
    /// Plugins outlive the workers that call them, and with those their runtimes.
    runtime: Handle,
    console: Console,
    running: Mutex<HashMap<String, Arc<Plugin>>>,
}

/// A plugin that tests ask for, and what they open its sessions with.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub struct Need {
    pub plugin: String,
    /// As JSON.
    #[serde(default)]
    pub config: Option<String>,
}

impl Plugins {
    /// Has to be called where the plugins are to live.
    pub fn new(console: Console) -> Self {
        Self { runtime: Handle::current(), console, running: Mutex::default() }
    }

    /// Starts a plugin, unless it runs, so that it is there when a test needs it.
    pub fn warm_up(&self, need: &Need) {
        if !self.running.lock().unwrap().contains_key(&need.plugin) {
            self.prepare(need, 1, 1);
        }
    }

    /// Tells a plugin what is coming, starting it if needed. A failure is reported by the first call.
    pub fn prepare(&self, need: &Need, sessions: usize, at_once: usize) {
        let config = need.config.as_ref().and_then(|config| serde_json::value::RawValue::from_string(config.clone()).ok());
        let forecast = Forecast { sessions, at_once, config };
        if let (Ok(plugin), Ok(forecast)) = (self.get(&need.plugin), to_json(&forecast)) {
            plugin.request(&mut plugin.routes.lock().unwrap(), Caller::Engine, Method::Prepare, None, None, Some(forecast));
        }
    }

    pub fn call(&self, worker: WorkerId, outbox: &Outbox, call: Call, console: &Console) {
        match self.get(&call.plugin) {
            Ok(plugin) => plugin.send(call, worker, outbox, console),
            Err(error) => reply(outbox, call.id, Err(error), Vec::new()),
        }
    }

    /// Closes what a worker left open, as after a crash or a timeout.
    pub fn release(&self, worker: WorkerId) {
        for plugin in self.running.lock().unwrap().values() {
            let mut routes = plugin.routes.lock().unwrap();
            let abandoned: Vec<_> = routes.sessions.extract_if(|_, owner| owner.worker == worker).map(|(id, _)| id).collect();
            for session in abandoned {
                plugin.request(&mut routes, Caller::Engine, Method::Close, Some(session), None, None);
            }
        }
    }

    /// Takes these programs for these names, once the user agreed to them, and answers which of them are there without the config
    /// as well. `by` is the config.
    pub fn stand_in(
        &self,
        chosen: &BTreeMap<String, String>,
        by: &Path,
        root: &Path,
        goes_by_lock: bool,
    ) -> crate::Result<Vec<String>> {
        let mut stand_ins = BTreeMap::new();
        for (name, called) in chosen {
            let missing = || Error::Setup(format!("there is no plugin \"{called}\", which the config has for \"{name}\""));
            let program = locate(called, root).ok_or_else(missing)?;
            let content = content(called, root, &program).map_err(Error::io(format!("cannot read {}", program.display())))?;
            if !is_ours(&program) {
                let named = Named { name: called, content: &content, by };
                trust::check(&named, goes_by_lock)?;
                if !goes_by_lock {
                    trust::lock(&named, None)?;
                }
            }
            let checksum = hash(&content);
            stand_ins.insert(name.clone(), StandIn { called: called.clone(), root: root.to_owned(), program, checksum });
        }
        let before = std::mem::replace(&mut *STAND_INS.write().unwrap(), stand_ins.clone());
        self.keep(|name, _| before.get(name) == stand_ins.get(name));
        Ok(chosen.keys().filter(|name| installed(name).is_file()).cloned().collect())
    }

    /// Stops plugins whose executable is another one by now. A session would go on with the old one otherwise.
    pub fn drop_outdated(&self) {
        self.keep(|name, plugin| find(name) == plugin.executable && modified(&plugin.executable) == plugin.built);
    }

    /// Stops all others.
    fn keep(&self, is_wanted: impl Fn(&str, &Plugin) -> bool) {
        self.running.lock().unwrap().retain(|name, plugin| {
            let current = is_wanted(name, plugin);
            if !current {
                plugin.shut_down();
            }
            current
        });
    }

    /// Has all plugins end, and answers the names of those that had to be stopped as they did not.
    pub async fn end(&self) -> Vec<String> {
        let running = mem::take(&mut *self.running.lock().unwrap());
        let ending: JoinSet<_> = running.into_values().map(|plugin| plugin.end(ENDS_WITHIN)).collect();
        ending.join_all().await.into_iter().flatten().collect()
    }

    fn get(&self, name: &str) -> Result<Arc<Plugin>, PluginError> {
        let mut running = self.running.lock().unwrap();
        if let Some(plugin) = running.get(name).filter(|plugin| plugin.routes.lock().unwrap().failure.is_none()) {
            return Ok(Arc::clone(plugin));
        }
        let plugin = Plugin::start(name, &self.runtime, self.console.clone())?;
        running.insert(name.to_owned(), Arc::clone(&plugin));
        Ok(plugin)
    }
}

impl Plugin {
    fn start(name: &str, runtime: &Handle, console: Console) -> Result<Arc<Self>, PluginError> {
        // Processes are watched over by the runtime they are started in.
        let _here = runtime.enter();
        let executable = find(name);
        if stand_in(name).is_some_and(|stand_in| stand_in.checksum().as_ref() != Some(&stand_in.checksum)) {
            return Err(PluginError::internal(format!("{} has changed since this run began", executable.display())));
        }
        Self::run(name, command(&executable), executable, console)
    }

    fn run(name: &str, mut command: Command, executable: PathBuf, console: Console) -> Result<Arc<Self>, PluginError> {
        let built = modified(&executable);
        let mut process = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| {
            match not_here_yet(name).filter(|_| !executable.is_file()) {
                Some(why) => PluginError::invalid(why),
                None => PluginError::internal(format!("cannot start the plugin {}: {e}", executable.display())),
            }
        })?;
        let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            return Err(PluginError::internal("the plugin has no stdin or stdout"));
        };
        let (requests, outgoing) = mpsc::unbounded_channel();
        let plugin = Arc::new(Self {
            name: name.to_owned(),
            executable,
            built,
            requests,
            routes: Mutex::default(),
            gone: Notify::new(),
            given_up: Notify::new(),
            console,
        });
        tokio::spawn(write(input, outgoing));
        tokio::spawn(Arc::clone(&plugin).read(output, process));
        let hello = to_json(&Hello { protocol: PROTOCOL_VERSION })?;
        plugin.request(&mut plugin.routes.lock().unwrap(), Caller::Engine, Method::Hello, None, None, Some(hello));
        Ok(plugin)
    }

    fn shut_down(&self) {
        self.request(&mut self.routes.lock().unwrap(), Caller::Engine, Method::Shutdown, None, None, None);
    }

    /// Answers its name if it did not end by itself.
    async fn end(self: Arc<Self>, limit: Duration) -> Option<String> {
        self.shut_down();
        if timeout(limit, self.gone.notified()).await.is_ok() {
            return None;
        }
        self.given_up.notify_one();
        self.gone.notified().await;
        Some(self.name.clone())
    }

    fn send(&self, call: Call, worker: WorkerId, outbox: &Outbox, console: &Console) {
        let typing = Typing::of(&call, console).map(Box::new);
        let mut routes = self.routes.lock().unwrap();
        if let Some(failure) = &routes.failure {
            return reply(outbox, call.id, Err(failure.clone()), Vec::new());
        }
        if call.method == Method::Close
            && let Some(session) = call.session
        {
            routes.sessions.remove(&session);
        }
        let caller =
            Caller::Worker { worker, outbox: outbox.clone(), id: call.id, method: call.method, typing, console: console.clone() };
        self.request(&mut routes, caller, call.method, call.session, call.action, call.params);
    }

    fn request(
        &self,
        routes: &mut Routes,
        caller: Caller,
        method: Method,
        session: Option<SessionId>,
        action: Option<String>,
        params: Option<Json>,
    ) {
        routes.next += 1;
        let id = routes.next;
        routes.callers.insert(id, caller);
        // A plugin that is gone fails every caller when its output ends.
        let _ = self.requests.send(Request { id, method, session, action, params });
    }

    async fn read(self: Arc<Self>, output: ChildStdout, mut process: Child) {
        let mut reader = BufReader::with_capacity(64 * 1024, output);
        let mut buffer = String::new();
        let reason = loop {
            let message = tokio::select! {
                message = read_frame::<Message, _>(&mut reader, &mut buffer) => message,
                () = self.given_up.notified() => {
                    let _ = process.start_kill();
                    break "it did not end".to_owned();
                }
            };
            match message {
                Ok(Some(message)) => self.route(message),
                Ok(None) => break ending(&mut process).await,
                Err(error) => break format!("it sent something unreadable: {error}"),
            }
        };
        self.fail(PluginError::closed(format!("the {} plugin failed: {reason}", self.name)));
        self.gone.notify_one();
    }

    fn fail(&self, error: PluginError) {
        let mut routes = self.routes.lock().unwrap();
        for (_, caller) in routes.callers.drain() {
            if let Caller::Worker { outbox, id, .. } = caller {
                reply(&outbox, id, Err(error.clone()), Vec::new());
            }
        }
        routes.failure.get_or_insert(error);
    }

    fn route(&self, message: Message) {
        let mut routes = self.routes.lock().unwrap();
        if let Some(id) = message.id {
            let outcome = match (message.error, message.result) {
                (Some(error), _) => Err(error),
                (None, result) => Ok(result),
            };
            match routes.callers.remove(&id) {
                Some(Caller::Worker { worker, outbox, id, method, typing, console }) => {
                    // The test may print it as soon as it has the answer.
                    match (&typing, &outcome) {
                        (Some(typing), Ok(answer)) => typing.went(answer.as_deref()),
                        // What did not hold says so in its message.
                        (Some(typing), Err(error)) => {
                            let said = serde_json::from_str(&error.message).ok();
                            if let Some(Typed { is_secret: true }) = said {
                                typing.console.mask().add(&typing.text);
                            }
                        }
                        _ => {}
                    }
                    if method == Method::Open
                        && let Ok(session) = &outcome
                        && let Ok(session) = from_json(session.as_deref())
                    {
                        routes.sessions.insert(session, Owner { worker, outbox: outbox.clone(), console });
                    }
                    reply(&outbox, id, outcome, message.phases);
                }
                Some(Caller::Engine) => {
                    // The only answer the engine needs is a refused handshake.
                    if let (1, Err(error)) = (id, outcome) {
                        drop(routes);
                        self.fail(error);
                    }
                }
                None => {}
            }
        } else if message.event.as_deref() == Some(SECRET) {
            // It comes before the answer that has it, and may belong to a session that is not open yet.
            if let Ok(secret) = from_json::<String>(message.data.as_deref()) {
                self.console.mask().add(&secret);
            }
        } else if let (Some(session), Some(event)) = (message.session, message.event)
            && let Some(owner) = routes.sessions.get(&session)
        {
            if event == TYPING_INTO {
                if let Ok(into) = from_json::<Destination>(message.data.as_deref()) {
                    owner.console.mask().found(&into.text, into.is_secret);
                }
                return;
            }
            let _ = owner.outbox.send(ToWorker::Event { plugin: self.name.clone(), session, event, data: message.data });
        }
    }
}

/// How a program ended that has nothing more to say.
async fn ending(process: &mut Child) -> String {
    let Ok(Ok(status)) = timeout(Duration::from_secs(1), process.wait()).await else {
        return "it closed its output".to_owned();
    };
    match (status.code(), signal(status)) {
        (Some(code), _) => format!("it stopped with exit code {code}"),
        (None, Some(signal)) => format!("it was stopped by signal {signal}"),
        (None, None) => "it stopped".to_owned(),
    }
}

#[cfg(unix)]
fn signal(status: ExitStatus) -> Option<i32> {
    std::os::unix::process::ExitStatusExt::signal(&status)
}

#[cfg(not(unix))]
fn signal(_: ExitStatus) -> Option<i32> {
    None
}

fn reply(outbox: &Outbox, id: u64, outcome: Result<Option<Json>, PluginError>, phases: Vec<Phase>) {
    let (result, error) = match outcome {
        Ok(result) => (result, None),
        Err(error) => (None, Some(error)),
    };
    let _ = outbox.send(ToWorker::Reply { id, result, error, phases });
}

async fn write(input: ChildStdin, mut outgoing: mpsc::UnboundedReceiver<Request>) {
    let mut writer = BufWriter::new(input);
    while let Some(request) = outgoing.recv().await {
        if write_frame(&mut writer, &request).await.is_err() {
            break;
        }
    }
}

fn find(name: &str) -> PathBuf {
    stand_in(name).map_or_else(|| installed(name), |stand_in| stand_in.program)
}

/// The program that the config has for this name.
pub fn replacement(name: &str) -> Option<PathBuf> {
    stand_in(name).map(|stand_in| stand_in.program)
}

/// A plugin named `x` is an executable named `everytest-x`: next to us, or on the path.
fn installed(name: &str) -> PathBuf {
    let file = format!("everytest-{name}{}", env::consts::EXE_SUFFIX);
    let beside = env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(&file)));
    let on_path = env::var_os("PATH").unwrap_or_default();
    let mut candidates = beside.into_iter().chain(env::split_paths(&on_path).map(|folder| folder.join(&file)));
    candidates.find(|path| path.is_file()).unwrap_or_else(|| file.into())
}

/// Why there is no such plugin, when it is one of ours that this system does not have yet.
pub fn not_here_yet(name: &str) -> Option<&'static str> {
    match name {
        "chromium" if cfg!(windows) => Some("EveryTest cannot test web pages on Windows yet"),
        "terminal" if cfg!(windows) => Some("EveryTest cannot test programs in a terminal on Windows yet"),
        _ => None,
    }
}

/// Whether there is a plugin by this name.
pub fn exists(name: &str) -> bool {
    find(name).is_file()
}

fn modified(file: &Path) -> Option<SystemTime> {
    fs::metadata(file).ok()?.modified().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs what neither listens nor ends.
    fn stuck() -> Arc<Plugin> {
        let (program, args) =
            if cfg!(windows) { ("powershell", vec!["-NoProfile", "-Command", "Start-Sleep 60"]) } else { ("sleep", vec!["60"]) };
        let mut command = Command::new(program);
        command.args(args);
        Plugin::run("stuck", command, program.into(), Console::default()).unwrap()
    }

    #[tokio::test]
    async fn a_plugin_that_does_not_end_is_stopped_and_named() {
        let end = stuck().end(Duration::from_millis(100));
        assert_eq!(timeout(Duration::from_secs(20), end).await, Ok(Some("stuck".to_owned())));
    }
}
