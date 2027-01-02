//! A Node process that loads test files and runs the tests it is told to.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env,
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_protocol::{Json, Method, Phase, PluginError, SessionId, View, mask::Mask, phase, read_frame, write_frame};
use serde::{Deserialize, Serialize, Serializer};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader, BufWriter},
    process::{Child, Command},
    sync::{mpsc, oneshot, watch},
    task::JoinSet,
    time::timeout,
};

use crate::{
    Error, Filter, Result,
    aside::Aside,
    door::{self, Door},
    event::Area,
    format_worker, formats, native, node,
    output::{Console, Output},
    plugins::{Need, Plugins},
    run::Busy,
    runtime,
    schedule::{Group, Queue},
    selection::Listed,
    starting,
    web_server::WebServer,
};

pub type WorkerId = usize;
pub type Outbox = mpsc::UnboundedSender<ToWorker>;

/// A test's place in its file, the same in every worker.
pub type TestIndex = usize;

/// A test to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Turn {
    pub index: TestIndex,
    /// How often it failed before.
    pub attempt: u32,
}

#[derive(Debug, Deserialize)]
pub struct Call {
    pub id: u64,
    pub plugin: String,
    pub method: Method,
    pub session: Option<SessionId>,
    pub action: Option<String>,
    pub params: Option<Json>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FromWorker {
    Call(Call),
    /// Waits for a [`ToWorker::Reply`] before it does what this line says. The answer is whether the test goes on by itself.
    Pause {
        id: u64,
        file: PathBuf,
        line: u32,
    },
    Ready(Box<Config>),
    /// The same from a worker that does not read the config.
    #[serde(skip)]
    Up,
    Collected(Collected),
    Doing(Doing),
    Begin {
        index: TestIndex,
    },
    /// What happens in a test, from a worker that tells it at once if somebody [follows](Follow).
    StepBegan(StepBegan),
    StepEnded(StepEnded),
    Screen(Screen),
    End(Box<TestResult>),
    /// `kept`: the test that failed waits where it stopped, for [`ToWorker::CarryOn`].
    Done {
        remaining: Vec<Turn>,
        failed: bool,
        kept: bool,
    },
    /// All tests are over and passed, and the worker goes on with these.
    #[serde(skip)]
    GoesOn(Group),
    CarriedOn(Box<CarriedOn>),
    GlobalDone {
        env: HashMap<String, String>,
    },
    Broken(Failure),
    /// A fixture that belongs to no single test could not end.
    NotCleanedUp {
        why: String,
    },
    /// Values to hide from now on.
    Secrets(Vec<String>),
    /// This worker cannot run what it was asked to, and another kind may.
    #[serde(skip)]
    Untranslatable {
        reasons: Vec<String>,
    },
}

#[derive(Debug, Deserialize)]
pub struct StepBegan {
    pub index: TestIndex,
    pub step: u64,
    pub parent: u64,
    pub title: String,
    pub kind: String,
    pub start: f64,
}

#[derive(Debug, Deserialize)]
pub struct StepEnded {
    pub index: TestIndex,
    pub step: u64,
    pub duration: f64,
    pub error: Option<String>,
    pub kept: bool,
}

#[derive(Debug, Deserialize)]
pub struct Screen {
    pub index: TestIndex,
    /// Milliseconds since the test began.
    pub at: f64,
    /// A PNG or JPEG in base64.
    pub picture: String,
}

/// What somebody wants to know of a test while it runs.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Follow {
    pub steps: bool,
    pub pictures: bool,
}

/// What a worker is busy with until it says something else.
#[derive(Debug, Deserialize)]
pub struct Doing {
    /// Which limit is exceeded when the time is up. Without a limit, what the work is, or nothing if it may take for ever.
    pub what: String,
    /// The milliseconds it still has.
    pub left: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ToWorker {
    Reply {
        id: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        result: Option<Json>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<PluginError>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        phases: Vec<Phase>,
    },
    Event {
        plugin: String,
        session: SessionId,
        event: String,
        data: Option<Json>,
    },
    Start(Start),
    #[serde(rename_all = "camelCase")]
    Collect {
        projects: BTreeSet<usize>,
        filters: Vec<Filter>,
        grep: Option<String>,
        grep_invert: Option<String>,
        only_listed: Option<Vec<Listed>>,
        not_listed: Vec<Listed>,
        /// Scripts that are not here, but on the computer that started the run.
        kept_back: Vec<PathBuf>,
    },
    Run {
        project: usize,
        file: PathBuf,
        tests: Vec<Turn>,
        /// Milliseconds that each of them may take, or 0, and how often it is tried again, for a worker that cannot know.
        #[serde(skip)]
        limits: Vec<(u64, u32)>,
        /// Whether to leave a test that fails where it stopped.
        keep: bool,
        follow: Follow,
        /// Where one of our own workers finds what comes after these.
        #[serde(skip)]
        queue: Queue,
    },
    /// Runs the kept test again, from where it stopped.
    CarryOn {
        follow: Follow,
    },
    Global {
        stage: Stage,
    },
    Stop {},
    /// Ends the worker in the middle of a test. One in Node is killed instead.
    Abort {},
}

/// What turns a waiting process into a worker of this run.
#[derive(Debug, Clone, Serialize)]
pub struct Start {
    pub config: Option<PathBuf>,
    /// A part of a config that replaces what the config and its projects say.
    pub overrides: serde_json::Value,
    pub keep_after: Option<u32>,
    /// The file whose test is done step by step, whatever else the config selects.
    pub live: Option<PathBuf>,
    /// Whether to ask before each step, with [`FromWorker::Pause`].
    pub debug: bool,
    pub env: HashMap<String, String>,
    /// Never repeated within a run.
    pub worker_index: usize,
    /// Below the number of workers; tests use it to pick a database or an account.
    pub parallel_index: usize,
    /// The config, already read.
    #[serde(skip)]
    pub settled: Option<Json>,
}

/// Which snapshots to write. Without it, missing ones are written and the test fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Snapshots {
    All,
    Changed,
    Missing,
    None,
}

impl Snapshots {
    pub fn read(name: &str) -> Option<Self> {
        Some(match name {
            "all" => Self::All,
            "changed" => Self::Changed,
            "missing" => Self::Missing,
            "none" => Self::None,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub enum Stage {
    #[serde(rename = "globalSetup")]
    Setup,
    #[serde(rename = "globalTeardown")]
    Teardown,
}

#[derive(Debug, Deserialize)]
pub struct Config {
    pub root: PathBuf,
    /// Where the test files are.
    pub test_root: PathBuf,
    pub workers: Option<String>,
    pub forbid_only: bool,
    pub max_failures: usize,
    pub shard: Option<Shard>,
    /// Milliseconds for the whole run, or zero.
    pub global_timeout: u64,
    pub fail_on_flaky_tests: bool,
    /// Whether what tests print is left out.
    pub quiet: bool,
    /// Which reports to give, as the config says it.
    #[serde(default)]
    pub reporter: serde_json::Value,
    /// Programs that are plugins by these names.
    #[serde(default)]
    pub plugins: BTreeMap<String, String>,
    /// Plugins that know other formats of test files, each as a report is named.
    #[serde(default)]
    pub formats: serde_json::Value,
    /// The plugin that knows secrets: its name, or `{ plugin: name, … }` with its options.
    #[serde(default)]
    pub secrets: serde_json::Value,
    /// Plugins with pages for Studio, each as a report is named.
    #[serde(default)]
    pub studio: serde_json::Value,
    /// What reports say about it.
    #[serde(default)]
    pub described: serde_json::Value,
    pub global_setup: bool,
    pub global_teardown: bool,
    pub web_servers: Vec<WebServer>,
    pub projects: Vec<Project>,
    /// What it says, unless that holds something only Node can use.
    #[serde(default)]
    pub settled: Option<Json>,
}

/// One of the parts that a run is split into, counted from one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shard {
    pub current: usize,
    pub total: usize,
}

#[derive(Debug, Deserialize)]
pub struct Project {
    pub name: String,
    pub dependencies: Vec<String>,
    /// The project that cleans up once everything that depends on this one is over.
    #[serde(default)]
    pub teardown: Option<String>,
    pub browser: String,
    /// How many workers may run its tests at once.
    #[serde(default)]
    pub workers: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Collected {
    pub tests: Vec<Test>,
    pub errors: Vec<LoadError>,
    pub has_only: bool,
    /// Files this worker cannot run.
    #[serde(skip)]
    pub left: Vec<LeftOver>,
    /// How many tests Node found in each file it read, wanted or not.
    #[serde(default)]
    pub declared: HashMap<PathBuf, usize>,
}

impl Collected {
    /// Adds what another worker found in other files.
    pub fn add(&mut self, mut other: Self) {
        if self.has_only != other.has_only {
            // Only the side with `test.only` counts.
            let dropped = if self.has_only { &mut other.tests } else { &mut self.tests };
            dropped.clear();
        }
        self.tests.extend(other.tests);
        self.has_only |= other.has_only;
        self.errors.extend(other.errors);
        self.tests.sort_by(|a, b| a.project.cmp(&b.project).then_with(|| native::in_turn(&a.file, &b.file)));
    }
}

#[derive(Debug)]
pub struct LeftOver {
    pub file: PathBuf,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Test {
    pub project: usize,
    pub file: PathBuf,
    pub index: TestIndex,
    pub titles: Vec<String>,
    /// Those its titles do not say.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Those its titles say as well, from the outside in.
    #[serde(default)]
    pub all_tags: Vec<String>,
    pub line: u32,
    #[serde(default)]
    pub column: u32,
    /// What Playwright calls it.
    #[serde(default)]
    pub id: String,
    /// Those around it, without its file.
    #[serde(default)]
    pub suites: Vec<SuitePlace>,
    /// What is known of its annotations before it runs.
    #[serde(default)]
    pub annotations: Vec<serde_json::Value>,
    /// Milliseconds it may take, or zero.
    #[serde(default)]
    pub timeout: u64,
    /// What runs in one worker, in order.
    pub group: String,
    /// Whether its group is there for shared hooks, and may be split between workers.
    #[serde(default)]
    pub is_divisible: bool,
    /// Those that stop at a failure of one of them, and are retried together.
    pub serial: Option<String>,
    pub retries: u32,
    /// Which run of it this is, when every test runs several times. Its index says so too.
    #[serde(default)]
    pub round: usize,
    /// What its fixtures need. Node does not say, and only knows browsers.
    #[serde(default = "only_browser")]
    pub plugins: BTreeSet<Need>,
    /// What the project says of it, which no worker knows.
    #[serde(skip)]
    pub aside: Option<Aside>,
}

impl Test {
    /// Whether it may fail without failing the run.
    pub fn is_aside(&self) -> bool {
        self.aside.as_ref().is_some_and(|aside| !aside.is_over)
    }
}

fn passed() -> String {
    "passed".to_owned()
}

pub const BROWSER: &str = "chromium";

fn only_browser() -> BTreeSet<Need> {
    BTreeSet::from([Need { plugin: BROWSER.to_owned(), config: None }])
}

#[derive(Debug, Deserialize)]
pub struct LoadError {
    pub file: PathBuf,
    #[serde(flatten)]
    pub failure: Failure,
}

/// Why a test file that was not sent makes the run fail.
pub const KEPT_BACK: &str = "Git ignores this file, so it stayed on your computer and its tests cannot run here.\nSend it with `git add -f`, or copy it to the machine once";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Failure {
    pub message: String,
    pub location: Option<Location>,
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Location {
    pub file: PathBuf,
    pub line: u32,
    pub column: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Passed,
    Failed,
    Skipped,
    /// The run was over before it was.
    Interrupted,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SuitePlace {
    pub title: String,
    pub line: u32,
    pub column: u32,
}

/// How another attempt at a kept test went.
#[derive(Debug, Deserialize)]
pub struct CarriedOn {
    /// Why it says nothing about the test, which has to run from the start.
    pub problem: Option<String>,
    pub result: Option<TestResult>,
    /// Whether it stopped at the same step, and can be tried once more.
    pub stuck: bool,
    /// How many steps were done again, if the app was taken for the one that changed.
    pub repeated: Option<usize>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TestResult {
    #[serde(default, skip_serializing)]
    pub index: TestIndex,
    pub status: Status,
    pub duration: f64,
    pub errors: Vec<Failure>,
    pub steps: Vec<Step>,
    /// What the time between its steps went on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phases: Vec<Phase>,
    pub page_errors: Vec<String>,
    /// The page the test used last, as it was when the test failed.
    #[serde(default)]
    pub page: Option<Box<PageView>>,
    /// What the fixtures of plugins showed then.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<SubjectView>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub annotations: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", serialize_with = "without_bodies")]
    pub attachments: Vec<serde_json::Value>,
    /// When the videos among them begin, in milliseconds since the test did.
    #[serde(skip)]
    pub video_starts: Vec<(PathBuf, f64)>,
    /// What it printed.
    #[serde(skip)]
    pub said: Vec<Output>,
    /// Milliseconds it had, if it said so itself.
    #[serde(skip)]
    pub timeout: Option<u64>,
    /// How it should end: `passed`, `failed` or `skipped`.
    #[serde(default = "passed", skip_serializing)]
    pub expected: String,
    /// Trying again would say nothing.
    #[serde(default)]
    pub is_final: bool,
    /// Its worker tries it again itself.
    #[serde(default, skip_serializing)]
    pub tries_again: bool,
    /// Its worker told its steps when they happened.
    #[serde(default, skip_serializing)]
    pub is_told: bool,
    /// The test waits where it stopped.
    #[serde(default)]
    pub kept: bool,
}

impl TestResult {
    fn clean(&mut self, mask: &Mask) {
        fn clean_phases(phases: &mut [Phase], mask: &Mask) {
            phases.iter_mut().filter_map(|phase| phase.detail.as_mut()).for_each(|said| mask.clean(said));
        }
        fn clean_step(step: &mut Step, mask: &Mask) {
            [&mut step.title].into_iter().chain(&mut step.error).for_each(|said| mask.clean(said));
            clean_phases(&mut step.phases, mask);
            step.steps.iter_mut().for_each(|step| clean_step(step, mask));
        }
        self.steps.iter_mut().for_each(|step| clean_step(step, mask));
        if let Some(unloaded) = self.page.as_mut().and_then(|page| page.unloaded.as_mut()) {
            unloaded.find_step(&self.steps);
        }
        clean_phases(&mut self.phases, mask);
        for Failure { message, snippet, .. } in &mut self.errors {
            [message].into_iter().chain(snippet).for_each(|said| mask.clean(said));
        }
        self.page_errors.iter_mut().for_each(|said| mask.clean(said));
        if let Some(PageView { url, title, similar, outline, unloaded, .. }) = self.page.as_deref_mut() {
            [url, title].into_iter().chain(similar).chain(outline).for_each(|said| mask.clean(said));
            unloaded.iter_mut().for_each(|unloaded| mask.clean(&mut unloaded.url));
        }
        for SubjectView { view: View { title, lines, .. }, .. } in &mut self.views {
            [title].into_iter().chain(lines).for_each(|said| mask.clean(said));
        }
        self.annotations.iter_mut().for_each(|said| mask.clean_json(said));
    }
}

/// Attachments for a file that people and agents read, where a screenshot in base64 would drown the rest.
fn without_bodies<S: Serializer>(attachments: &[serde_json::Value], serializer: S) -> std::result::Result<S::Ok, S::Error> {
    let short = attachments.iter().cloned().map(|mut attachment| {
        if let Some(fields) = attachment.as_object_mut() {
            fields.remove("body");
        }
        attachment
    });
    serializer.collect_seq(short)
}

/// What the fixture of a plugin showed.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SubjectView {
    pub name: String,
    #[serde(flatten)]
    pub view: View,
}

/// An address that did not load.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Unloaded {
    pub url: String,
    /// The browser's name for the reason, such as `net::ERR_CONNECTION_REFUSED`.
    pub error: Option<String>,
    /// When it was asked for: how many milliseconds ago, and in a result since the test began.
    pub asked: f64,
    /// The step that asked for it.
    #[serde(default)]
    pub step: Option<String>,
    #[serde(default)]
    pub location: Option<Location>,
}

impl Unloaded {
    fn find_step(&mut self, steps: &[Step]) {
        let began = |step: &&Step| step.start <= self.asked && !step.title.starts_with("expect(");
        if let Some(step) = steps.iter().rfind(began) {
            (self.step, self.location) = (Some(step.title.clone()), step.location.clone());
            self.find_step(&step.steps);
        }
    }
}

/// What a page showed.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PageView {
    pub url: String,
    pub title: String,
    /// What should be there, if the browser shows an error instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unloaded: Option<Unloaded>,
    /// Nothing matched what the test was looking for.
    pub missing: bool,
    /// What lies over it, if something does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covered: Option<String>,
    /// Elements that come close to it, best first.
    pub similar: Vec<String>,
    /// The visible elements, indented by how they are nested.
    pub outline: Vec<String>,
    /// The line of `outline` that matters most.
    pub focus: Option<usize>,
    /// Where the elements of `outline` are, for those who watch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<Option<Area>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub similar_areas: Vec<Option<Area>>,
    /// The size of the window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 2]>,
}

/// One entry of a test's timeline.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Step {
    pub title: String,
    pub kind: String,
    /// The line of the test that did it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
    pub start: f64,
    pub duration: f64,
    pub error: Option<String>,
    /// Done by an earlier attempt, and not again.
    #[serde(default)]
    pub kept: bool,
    /// Still going when the test was given up on.
    #[serde(default)]
    pub unfinished: bool,
    /// What its time went on, as far as no step inside of it says so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub phases: Vec<Phase>,
    pub steps: Vec<Step>,
}

/// Whether an action was over before the app answered it.
pub fn is_unanswered(phases: &[Phase]) -> bool {
    phases.iter().any(|phase| phase.detail.as_deref() == Some(phase::UNANSWERED))
}

impl FromWorker {
    /// Hands what a test printed to its result, and hides secrets in it. This has to happen where the worker's messages come
    /// from: once they reach the run, the worker may have printed more.
    pub fn with_output(mut self, console: &Console) -> Self {
        let result = match &mut self {
            Self::Begin { .. } => {
                console.take();
                None
            }
            Self::End(result) => Some(&mut **result),
            Self::CarriedOn(attempt) => attempt.result.as_mut(),
            _ => None,
        };
        if let Some(result) = result {
            result.said = console.take();
            result.clean(&console.mask());
        }
        self
    }
}

/// What reaches the run from its workers.
pub enum Notice {
    Message(Box<FromWorker>),
    Exited,
    /// It had to be given up, for this reason.
    Stuck(String),
}

pub type Inbox = mpsc::UnboundedSender<(WorkerId, Notice)>;

/// What a worker is busy with, as the engine and the worker both know it.
pub type Work = Arc<Mutex<Option<Busy>>>;

/// Starts worker processes. They load nothing of the project until they are told to.
pub struct Launcher {
    pub directory: PathBuf,
    pub plugins: Arc<Plugins>,
    pub translated: Arc<native::Translated>,
    pub inbox: Inbox,
    pub console: Console,
    /// The Node to start.
    pub node: String,
}

/// What runs the tests of a worker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Runtime {
    /// Our own, for tests it can translate.
    #[default]
    Native,
    /// Node, for all others.
    Node,
    /// The plugin that knows their format, by its place among the formats of the run.
    Format(usize),
}

pub struct Worker {
    pub outbox: Outbox,
    pub work: Work,
    body: Body,
}

enum Body {
    /// Tells when the thread is done.
    Thread(oneshot::Receiver<()>),
    Process {
        process: Box<Child>,
        printing: JoinSet<()>,
    },
}

impl Launcher {
    /// `script`: what Node runs, if it is to run the tests.
    pub fn launch(&self, id: WorkerId, runtime: Runtime, script: &str) -> Result<Worker> {
        if runtime == Runtime::Node {
            return self.launch_node(id, script);
        }
        if let Runtime::Format(at) = runtime {
            let runner = formats::runner(at).ok_or_else(|| Error::Setup("the plugin of a format is gone".into()))?;
            let (plugins, inbox) = (Arc::clone(&self.plugins), self.inbox.clone());
            let (outbox, done) = format_worker::launch(id, runner, plugins, inbox, self.console.of(id));
            return Ok(Worker { outbox, work: Work::default(), body: Body::Thread(done) });
        }
        let work = Work::default();
        let (outbox, done) = native::launch(
            id,
            self.directory.clone(),
            Arc::clone(&self.plugins),
            Arc::clone(&self.translated),
            self.inbox.clone(),
            Arc::clone(&work),
            self.console.of(id),
        )
        .map_err(Error::io("cannot start a worker"))?;
        Ok(Worker { outbox, work, body: Body::Thread(done) })
    }

    fn launch_node(&self, id: WorkerId, script: &str) -> Result<Worker> {
        // Only this worker marks in what it prints where its tests begin and end.
        let is_marked = script == "worker.mjs";
        let name = format!("everytest-{}-{id}.sock", std::process::id());
        let mut door = Door::open(&name).map_err(Error::io(format!("cannot listen on {name}")))?;
        let script = runtime::script(script)?;
        let mut command = Command::new(&self.node);
        command
            .args(["--disable-warning=ExperimentalWarning", "--enable-source-maps"])
            .arg(runtime::script("start.cjs")?)
            .arg(script)
            .arg(door.place())
            .env(runtime::EXECUTABLE, env::current_exe().unwrap_or_default())
            .current_dir(&self.directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let mut process = starting::start(&mut command).map_err(|_| Error::Setup(node::complaint(&self.node)))?;

        let mut printing = JoinSet::new();
        let ((out_ends, out_ended), (err_ends, err_ended)) = (watch::channel(0), watch::channel(0));
        let ended = is_marked.then_some([out_ended, err_ended]);
        if let (Some(out), Some(err)) = (process.stdout.take(), process.stderr.take()) {
            printing.spawn(forward(out, Output::Out, self.console.of(id), is_marked.then_some(out_ends)));
            printing.spawn(forward(err, Output::Err, self.console.of(id), is_marked.then_some(err_ends)));
        }
        let (outbox, outgoing) = mpsc::unbounded_channel();
        let (plugins, inbox, replies) = (Arc::clone(&self.plugins), self.inbox.clone(), outbox.clone());
        let console = self.console.of(id);
        tokio::spawn(async move {
            if let Ok(stream) = door.accept().await {
                serve(id, stream, outgoing, &replies, &plugins, &inbox, (&console, ended)).await;
            }
            plugins.release(id);
            let _ = inbox.send((id, Notice::Exited));
        });
        Ok(Worker { outbox, work: Work::default(), body: Body::Process { process: Box::new(process), printing } })
    }
}

impl Worker {
    /// Whether the process ended before it ever reached us.
    pub fn has_exited(&mut self) -> bool {
        if let Body::Process { process, .. } = &mut self.body { matches!(process.try_wait(), Ok(Some(_))) } else { false }
    }

    /// Waits until a worker that has cleaned up is gone and everything it printed has arrived.
    pub async fn gone(self) {
        match self.body {
            Body::Thread(done) => drop(done.await),
            Body::Process { mut process, mut printing } => {
                let _ = process.wait().await;
                // A process the test left behind can keep the pipes open forever.
                let _ = timeout(Duration::from_millis(200), async { while printing.join_next().await.is_some() {} }).await;
            }
        }
    }
}

/// Hands on what a process prints. A worker marks in it where a test begins, and where one is over: `ends` counts those.
pub async fn forward(
    from: impl AsyncRead + Unpin,
    kind: impl Fn(String) -> Output,
    mut console: Console,
    ends: Option<watch::Sender<usize>>,
) {
    let mut reader = BufReader::new(from);
    let mut line = Vec::new();
    while matches!(reader.read_until(b'\n', &mut line).await, Ok(count) if count > 0) {
        let text = String::from_utf8_lossy(&line);
        let mark = ends.as_ref().and_then(|ends| Some((ends, text.strip_suffix("\0\n")?.rsplit_once('\0')?)));
        if let Some((ends, (before, test))) = mark {
            // A line that the test did not end.
            if !before.is_empty() {
                console.told(kind(before.to_owned()));
            }
            if test.is_empty() { ends.send_modify(|count| *count += 1) } else { console.turn_to(test, &kind) }
        } else {
            console.told(kind(text.into_owned()));
        }
        line.clear();
    }
}

async fn serve(
    id: WorkerId,
    (reader, writer): (door::Reader, door::Writer),
    mut outgoing: mpsc::UnboundedReceiver<ToWorker>,
    outbox: &Outbox,
    plugins: &Plugins,
    inbox: &Inbox,
    (console, ended): (&Console, Option<[watch::Receiver<usize>; 2]>),
) {
    let writing = tokio::spawn(async move {
        let mut writer = BufWriter::new(writer);
        while let Some(message) = outgoing.recv().await {
            if write_frame(&mut writer, &message).await.is_err() {
                break;
            }
        }
    });
    if let Err(error) = receive(id, reader, outbox, plugins, inbox, console, ended).await {
        let message = format!("a worker sent something unreadable: {error}");
        let failure = Failure { message, location: None, snippet: None };
        let _ = inbox.send((id, Notice::Message(Box::new(FromWorker::Broken(failure)))));
    }
    writing.abort();
}

async fn receive(
    id: WorkerId,
    reader: door::Reader,
    outbox: &Outbox,
    plugins: &Plugins,
    inbox: &Inbox,
    console: &Console,
    mut ended: Option<[watch::Receiver<usize>; 2]>,
) -> std::io::Result<()> {
    let mut ends = 0;
    let mut reader = BufReader::with_capacity(64 * 1024, reader);
    let mut buffer = String::new();
    while let Some(message) = read_frame::<FromWorker, _>(&mut reader, &mut buffer).await? {
        match message {
            // Calls go straight to the plugin; the run never sees them.
            FromWorker::Call(call) => plugins.call(id, outbox, call, console),
            FromWorker::Pause { id, file, line } => {
                let (outbox, console) = (outbox.clone(), console.clone());
                tokio::spawn(async move {
                    let result = serde_json::value::to_raw_value(&console.pause(&file, line).await).ok();
                    let _ = outbox.send(ToWorker::Reply { id, result, error: None, phases: Vec::new() });
                });
            }
            // What was printed says itself which test it is of.
            FromWorker::Begin { .. } if ended.is_some() => drop(inbox.send((id, Notice::Message(Box::new(message))))),
            FromWorker::Secrets(values) => values.iter().for_each(|value| console.mask().add(value)),
            message => {
                if let Some(ended) = &mut ended
                    && matches!(message, FromWorker::End(_) | FromWorker::CarriedOn(_))
                {
                    ends += 1;
                    let all = async {
                        for ended in ended {
                            let _ = ended.wait_for(|count| *count >= ends).await;
                        }
                    };
                    let _ = timeout(Duration::from_millis(200), all).await;
                }
                drop(inbox.send((id, Notice::Message(Box::new(message.with_output(console))))));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_the_time_went_on_shows_no_secret() {
        let phases = json!([{ "kind": "request", "at": 0, "ms": 5, "detail": "/reset/hunter22" }]);
        let step =
            json!({ "title": "a", "kind": "expect", "start": 0, "duration": 5, "error": null, "phases": phases, "steps": [] });
        let result = json!({
            "index": 0, "status": "passed", "duration": 5, "errors": [], "steps": [step], "phases": phases, "page_errors": []
        });
        let mut result: TestResult = serde_json::from_value(result).unwrap();
        let mut mask = Mask::default();
        mask.add("hunter22");
        result.clean(&mask);
        let shown = serde_json::to_string(&result).unwrap();
        assert_eq!(shown.matches("/reset/•••").count(), 2, "{shown}");
    }
}
