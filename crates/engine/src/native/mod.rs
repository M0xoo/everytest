//! A worker that runs translated tests by itself, on a thread of its own.

mod aliases;
mod artifacts;
mod bigint;
mod bridge;
mod browser;
mod builtins;
mod cdp;
mod clock;
mod config;
mod counting;
mod coverage;
mod date;
mod declare;
mod electron;
mod events;
mod expect;
mod exposed;
mod files;
mod fixtures;
mod frames;
mod glance;
mod handles;
mod har;
mod hint;
mod history;
mod images;
mod interpret;
mod iterators;
mod journal;
mod launched;
mod line;
mod looks;
mod modules;
pub use files::is_script;
pub use modules::{Translated, resolve};
mod network;
mod overlays;
mod plugin;
mod process;
mod promises;
mod proxies;
mod request;
mod run;
pub use run::snippet;
mod scripts;
mod selector;
mod settings;
mod snapshots;
mod sockets;
mod steps;
mod timers;
mod tracing;
mod value;
mod values;
mod web;
mod windows;
mod wires;
mod workers;

/// The config a run in `directory` uses, if it has one.
pub fn config_file(asked: Option<&Path>, directory: &Path) -> Option<PathBuf> {
    config::find(asked, directory).ok().flatten()
}

use std::{
    cell::{Cell, LazyCell, RefCell},
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use everytest_language::{Expr, Name};
use everytest_protocol::mask::{Mask, names_a_secret};
use tokio::{
    sync::{mpsc, oneshot},
    task::LocalSet,
};

use crate::{
    output::Console,
    plugins::Plugins,
    worker::{BROWSER, FromWorker, Inbox, Notice, Outbox, ToWorker, Work, WorkerId},
};
use declare::{Suite, TestFunction};
use fixtures::{Pool, Table, Tables, browser_of};
use journal::{Journal, Kind, draw};
use launched::Browser;
use line::Line;
use modules::Modules;
use steps::{Limit, RunningTest};
use tracing::Tracers;
use value::{Place, Scope, Stop, Value};

/// How deep the functions of a test can call each other depends on this.
const STACK: usize = 64 * 1024 * 1024;

/// What everything in a worker shares.
struct World {
    /// Where the project is.
    directory: PathBuf,
    bridge: bridge::Bridge,
    clients: request::Clients,
    selectors: Rc<selector::Selectors>,
    console: Console,
    line: Line,
    modules: Modules,
    manifests: plugin::Manifests,
    globals: Rc<Scope>,
    environment: Value,
    test_function: Value,
    /// The known devices, which take long to read and are seldom used.
    devices: Rc<LazyCell<Value>>,
    depth: Cell<usize>,
    /// A loop lets others go on for a moment, which is no waiting.
    is_looping: Cell<bool>,
    random: Cell<u64>,
    /// Where the test's code last called something.
    calling: RefCell<Option<Place>>,
    tracers: Tracers,
    declaring: RefCell<Option<Rc<Suite>>>,
    test: RefCell<Option<Rc<RunningTest>>>,
    /// What holds where the test's own limit does not.
    limit: RefCell<Option<Rc<Limit>>>,
    /// What a hook has instead that runs when no test does.
    hook: RefCell<Option<Rc<RunningTest>>>,
    /// The `test.info()` of the test that ended last, which hooks after it still see.
    last_info: RefCell<Option<Value>>,
    tables: RefCell<Tables>,
    table: RefCell<Option<Table>>,
    project: RefCell<Option<Rc<config::Project>>>,
    /// What the running test did, if that is worth knowing.
    journal: RefCell<Option<Rc<Journal>>>,
    /// The call whose answer the statement it is in does not use.
    unused: Cell<*const Expr>,
    is_answer_used: Cell<bool>,
    /// What the tests want called when the worker ends.
    at_exit: RefCell<Vec<Value>>,
}

impl World {
    /// The title of a test for the name of a file, without the secrets of the environment. What tests type is
    /// not looked at, as the same test has to get the same name in every run.
    fn for_a_name(&self, title: &str) -> String {
        let mut mask = Mask::default();
        if let Value::Object(environment) = &self.environment {
            let fields = environment.fields.borrow();
            let secrets = fields.iter().filter(|(name, _)| names_a_secret(name));
            let texts: Vec<_> = secrets.map(|(name, value)| (name.to_string(), value.to_text().to_string())).collect();
            mask.read_env(texts.iter().map(|(name, value)| (name, value)));
        }
        let mut shown = title.to_owned();
        mask.clean(&mut shown);
        shown
    }

    fn new(directory: PathBuf, console: Console, line: Line, translated: Arc<Translated>) -> Rc<Self> {
        let globals = Scope::of_file(PathBuf::new().into(), None);
        for (name, value) in builtins::globals() {
            globals.declare(&name.into(), value);
        }
        let environment = Value::Object(Rc::new(value::Object { ignores_case: cfg!(windows), ..value::Object::default() }));
        globals.declare(&"process".into(), process::process(&directory, environment.clone()));
        Rc::new(Self {
            directory,
            bridge: bridge::Bridge::default(),
            clients: request::Clients::default(),
            selectors: Rc::default(),
            console,
            line,
            modules: Modules::new(translated),
            manifests: plugin::Manifests::default(),
            globals,
            environment,
            test_function: TestFunction::value(Rc::new([])),
            devices: Rc::new(LazyCell::new(config::devices)),
            depth: Cell::default(),
            is_looping: Cell::default(),
            random: Cell::new(RandomState::new().build_hasher().finish() | 1),
            calling: RefCell::default(),
            tracers: Tracers::default(),
            declaring: RefCell::default(),
            test: RefCell::default(),
            limit: RefCell::default(),
            hook: RefCell::default(),
            last_info: RefCell::default(),
            tables: RefCell::default(),
            table: RefCell::default(),
            project: RefCell::default(),
            journal: RefCell::default(),
            unused: Cell::new(std::ptr::null()),
            is_answer_used: Cell::new(true),
            at_exit: RefCell::default(),
        })
    }

    fn test(&self) -> Option<Rc<RunningTest>> {
        self.test.borrow().clone()
    }

    /// Whether the test does something with what the call that is just beginning answers.
    fn is_answer_used(&self) -> bool {
        self.is_answer_used.get()
    }

    /// The test did something that a later attempt could not have again by remembering its steps.
    fn cannot_repeat(&self) {
        if let Some(journal) = &*self.journal.borrow() {
            journal.cannot_repeat.set(true);
        }
    }

    /// An option of the running test.
    fn option(&self, name: &str) -> Value {
        self.table.borrow().as_ref().map(|table| Pool::option(table, name)).unwrap_or_default()
    }

    /// The browser that the running test shares with others.
    fn browser(&self) -> Rc<Browser> {
        let kind = self.table.borrow().as_ref().map_or_else(|| BROWSER.into(), browser_of);
        let mut browsers = self.line.browsers.borrow_mut();
        Rc::clone(browsers.entry(Name::clone(&kind)).or_insert_with(|| Browser::shared(kind)))
    }

    /// What `test.setTimeout()` does. Answers whether there is anything to limit.
    fn set_limit(&self, time: Duration) -> bool {
        if let Some(limit) = &*self.limit.borrow() {
            limit.set(self, time);
        } else if let Some(test) = self.test() {
            test.set_limit(time);
        } else {
            return false;
        }
        true
    }

    /// How long whatever is no part of a test may take.
    fn general_limit(&self) -> Duration {
        self.project.borrow().as_ref().map(|project| project.timeout).unwrap_or_default()
    }

    fn expect_timeout(&self) -> Option<f64> {
        self.project.borrow().as_ref().map(|project| project.expect_timeout)
    }

    /// Milliseconds a call may take: its own limit, unless that is 0, but never past the end of the test.
    fn time_left(&self, limit: Option<f64>) -> u64 {
        const DAY: Duration = Duration::from_secs(24 * 60 * 60);
        let limit = limit.filter(|limit| *limit > 0.0).and_then(|limit| Duration::try_from_secs_f64(limit / 1000.0).ok());
        let left = self.test().and_then(|test| test.left());
        let time = limit.unwrap_or(DAY).min(left.unwrap_or(DAY));
        u64::try_from(time.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX)
    }

    /// Something went wrong where nothing waits for it, such as in a timer.
    fn blame(&self, stop: Stop) {
        if let Some(running) = self.test().or_else(|| self.hook.borrow().clone()) {
            running.give_up(stop);
        }
    }

    /// At least 0 and below 1.
    fn random(&self) -> f64 {
        draw(Kind::Random, || self.next_random())
    }

    #[expect(clippy::cast_precision_loss, reason = "53 bits fit exactly")]
    fn next_random(&self) -> f64 {
        let mut state = self.random.get();
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        self.random.set(state);
        (state >> 11) as f64 / (1_u64 << 53) as f64
    }
}

/// Starts a worker. It ends after a [`ToWorker::Stop`], and says so in both ways.
pub fn launch(
    id: WorkerId,
    directory: PathBuf,
    plugins: Arc<Plugins>,
    translated: Arc<Translated>,
    inbox: Inbox,
    doing: Work,
    console: Console,
) -> std::io::Result<(Outbox, oneshot::Receiver<()>)> {
    let (finished, is_finished) = oneshot::channel();
    let (outbox, mail) = mpsc::unbounded_channel();
    let own = outbox.clone();
    std::thread::Builder::new().name(format!("worker {id}")).stack_size(STACK).spawn(move || {
        let done = inbox.clone();
        let line = Line {
            plugins: Arc::clone(&plugins),
            worker: id,
            console: console.clone(),
            work: Arc::clone(&doing),
            outbox: own,
            next: Cell::default(),
            waiting: RefCell::default(),
            browsers: RefCell::default(),
            contexts: RefCell::default(),
            holders: RefCell::default(),
        };
        if let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
            let world = World::new(directory.clone(), console.clone(), line, translated);
            let local = LocalSet::new();
            let send = move |message: FromWorker| {
                if !matches!(message, FromWorker::NotCleanedUp { .. }) {
                    *doing.lock().unwrap() = None;
                }
                let _ = inbox.send((id, Notice::Message(Box::new(message.with_output(&console)))));
            };
            let work = work(world, directory, mail, send);
            // Rust has told about the panic; the engine only has to know that this worker is gone.
            let _ = catch_unwind(AssertUnwindSafe(|| local.block_on(&runtime, work)));
        }
        plugins.release(id);
        let _ = done.send((id, Notice::Exited));
        let _ = finished.send(());
    })?;
    Ok((outbox, is_finished))
}

/// Hands answers and events on while tests run, and everything else to the one who runs them.
async fn work(
    world: Rc<World>,
    directory: PathBuf,
    mut mail: mpsc::UnboundedReceiver<ToWorker>,
    send: impl Fn(FromWorker) + 'static,
) {
    let (jobs, queue) = mpsc::unbounded_channel();
    let mut running = tokio::task::spawn_local(run::work(Rc::clone(&world), directory, queue, send));
    loop {
        let message = tokio::select! {
            _ = &mut running => return,
            message = mail.recv() => message,
        };
        match message {
            Some(ToWorker::Reply { id, result, error, phases }) => {
                world.line.answer(id, error.map_or(Ok(result), Err), phases);
            }
            Some(ToWorker::Event { plugin, session, event, data }) => {
                world.line.tell(&world, &plugin, session, &event, data.as_ref());
                if event == "url"
                    && let Some(journal) = &*world.journal.borrow()
                {
                    journal.loaded();
                }
                if event == "note"
                    && let Some(Ok(data)) = data.map(|data| serde_json::from_str::<serde_json::Value>(data.get()))
                    && let Some(text) = data["text"].as_str()
                {
                    world.tracers.printed(&format!("{text}\n"), false);
                }
            }
            Some(ToWorker::Abort {}) | None => return,
            Some(message) => drop(jobs.send(message)),
        }
    }
}
