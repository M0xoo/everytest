//! One run, from reading the config to the last report line.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    fs,
    future::pending,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use everytest_protocol::Json;
use everytest_protocol::event::RUNS;
use serde::{Deserialize, Serialize};
use tokio::{sync::mpsc, task::JoinSet, time::timeout_at};

use crate::{
    Error, Event, Result, aside, ending, event, formats,
    ground::Ground,
    keeper, native, node,
    output::{Console, Output},
    pages,
    parts::{self, Given},
    plugins::{Need, Plugins},
    processors,
    report::{self, Chosen, LAST_RUN, Report, Reporters, Run as Tried, Told, describe, live, load_errors, with_added},
    runtime,
    schedule::{Group, Left, Queue, Schedule},
    secrets::Secrets,
    selection::{
        Listed, changed_since, divide, failed_last, keep_changed, keep_failed, keep_shard, needed, projects_named, shuffle,
        waited_last, weighs_without_skipped,
    },
    services::{self, Served},
    share::{self, Machines},
    web_server::{Running, WebServer},
    worker::{
        BROWSER, CarriedOn, Collected, Config, Doing, FromWorker, Launcher, Notice, Project, Runtime, Screen, Stage, Start,
        Status, StepBegan, StepEnded, Test, TestIndex, TestResult, ToWorker, Turn, Worker, WorkerId,
    },
};

/// Hides the secrets that a run gets.
fn begin_mask(console: &Console, options: &Options, has_kept: bool) {
    let mut mask = console.mask();
    mask.begin(has_kept, &options.env);
    options.ground.secrets.iter().filter_map(|name| options.env.get(name)).for_each(|value| mask.add(value));
}

/// A part of a path, and optionally one line in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub file: String,
    pub line: Option<u32>,
}

impl Filter {
    /// Whether it is about this file. It is a part of its path, or a regular expression for one.
    pub fn matches(&self, path: &str) -> bool {
        in_either_spelling(path, |path| {
            path.contains(&self.file)
                // Studio, for one, puts `tests/a.spec.ts` behind `C:\shop\`.
                || cfg!(windows) && path.contains(&self.file.replace('\\', "/"))
                || regress::Regex::with_flags(&self.file, "i").is_ok_and(|pattern| pattern.find(path).is_some())
        })
    }
}

/// Whether a path is meant. Windows knows two ways to write one.
pub fn in_either_spelling(path: &str, means: impl Fn(&str) -> bool) -> bool {
    means(path) || cfg!(windows) && means(&path.replace('\\', "/"))
}

impl From<&str> for Filter {
    fn from(text: &str) -> Self {
        match text.rsplit_once(':').and_then(|(file, line)| Some((file, line.parse().ok()?))) {
            Some((file, line)) => Self { file: file.to_owned(), line: Some(line) },
            None => Self { file: text.to_owned(), line: None },
        }
    }
}

/// The milliseconds a test has to take to its failure to be kept, if nothing else is said.
pub const KEEP_AFTER: u32 = 1000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Options {
    pub config: Option<PathBuf>,
    pub filters: Vec<Filter>,
    pub grep: Option<String>,
    pub grep_invert: Option<String>,
    /// Only the tests that a list names.
    #[serde(default)]
    pub only_listed: Option<Vec<Listed>>,
    /// Those of a list are left out.
    #[serde(default)]
    pub not_listed: Vec<Listed>,
    pub projects: Vec<String>,
    /// Whether projects run without those they depend on.
    pub no_deps: bool,
    /// Only these tests, each with the id that it has in the events of a run.
    #[serde(default)]
    pub only: Option<HashSet<String>>,
    /// Only what failed last time.
    pub last_failed: bool,
    /// Where the last failures are, as Playwright writes them, instead of in our own file.
    #[serde(default)]
    pub last_run: Option<PathBuf>,
    /// The seed of a random order.
    #[serde(default)]
    pub shuffle: Option<String>,
    /// Reporters beside those of the config.
    pub add_reporters: Vec<String>,
    /// Only what changed since this commit.
    pub only_changed: Option<String>,
    /// What changed since then, if there is no Git to ask where the tests run.
    pub changed: Option<Vec<PathBuf>>,
    /// Scripts that were not sent to where the tests run, as Git ignores them.
    #[serde(default)]
    pub kept_back: Vec<PathBuf>,
    /// The list of what to run, as [`parts::Given`] reads it, when several machines share a run.
    #[serde(default)]
    pub part: Option<PathBuf>,
    /// Whether finding no tests is fine.
    pub pass_with_no_tests: bool,
    pub list: bool,
    /// A part of a config that replaces what the config and its projects say.
    pub overrides: serde_json::Value,
    /// Milliseconds that loading a file, the global setup and the global teardown may take each. Zero is no limit.
    #[serde(default)]
    pub stage_timeout: Option<u32>,
    /// Keeps a single test that fails after this many milliseconds, so that the next run can carry on from there.
    pub keep_after: Option<u32>,
    /// Does the test in this file and waits. The same run again does what the file says by then, with the same fixtures.
    pub live: Option<PathBuf>,
    /// The environment tests see.
    pub env: HashMap<String, String>,
    /// What has to be there before them.
    #[serde(default)]
    pub ground: Ground,
    /// Whether the servers of the config run on the computer that asked, and are reached here as if they were here.
    #[serde(default)]
    pub has_servers_afar: bool,
    /// Whether the computer is there for this run alone, so that tests get all of its processors.
    #[serde(default)]
    pub is_alone: bool,
    /// Whether the steps of `ground` are all there is to do.
    #[serde(default)]
    pub only_set_up: bool,
    pub color: bool,
    /// Whether somebody is at the terminal, to open a report for.
    #[serde(default)]
    pub interactive: bool,
    /// Whether to tell everything that happens, with pictures.
    #[serde(default)]
    pub watch: bool,
    /// Whether to tell everything that happens without the pictures, and of steps that seem stuck.
    #[serde(default)]
    pub hints: bool,
    /// Whether to keep the same on disk, but of pages and apps only a picture of a failure.
    #[serde(default)]
    pub record: bool,
    /// Keeps a picture after every step as well, which steps wait for.
    #[serde(default)]
    pub pictures: bool,
    /// Whether to tell which folder that is.
    #[serde(default)]
    pub tells_where: bool,
    /// Whether to stop before each step until somebody at the terminal says to go on. Nothing has a time limit then.
    #[serde(default)]
    pub debug: bool,
    #[serde(default)]
    pub again: Again,
}

/// What a command needs beside the place of a test to run it again.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Again {
    /// The options without which the test is not found there.
    pub finds: Vec<String>,
    /// All others, to ask for the same. `None` if no command can.
    pub others: Option<Vec<String>>,
}

/// How long a stage may take that belongs to no test, if nobody says anything.
const STAGE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

impl Options {
    /// The same, for all tests.
    fn anywhere(&self) -> Self {
        Self {
            filters: Vec::new(),
            grep: None,
            grep_invert: None,
            only_listed: None,
            not_listed: Vec::new(),
            only: None,
            last_failed: false,
            only_changed: None,
            shuffle: None,
            ..self.clone()
        }
    }

    /// The file for the last failures that somebody named, seen from the folder the command runs in.
    fn last_run(&self, directory: &Path) -> Option<PathBuf> {
        let from_env = || self.env.get("PLAYWRIGHT_LAST_RUN_OUTPUT_FILE").filter(|file| !file.is_empty()).map(PathBuf::from);
        self.last_run.clone().or_else(from_env).map(|file| directory.join(file))
    }
}

/// Runs tests of one directory, any number of times. Every run gets fresh workers.
pub struct Engine {
    crew: Crew,
    kept: Option<Kept>,
}

/// A run that stopped at its only test, with everything that test needs still there.
struct Kept {
    options: Options,
    config: Config,
    test: Test,
    worker: WorkerId,
    /// The worker that did the global setup.
    global: Option<WorkerId>,
    /// The formats that did theirs.
    formats: BTreeMap<usize, BTreeSet<PathBuf>>,
    /// The files of its servers when it stopped. A clock would not do: the time of a file can be a little behind it.
    files: HashMap<PathBuf, (SystemTime, u64)>,
    /// When it began. The servers wrote what is newer, so that says nothing about a change.
    began: SystemTime,
    /// What its setup was done for.
    basis: Vec<Option<String>>,
}

/// Variables that differ from one command or terminal window to the next without meaning anything to a test.
const PASSING_VARIABLES: &[&str] = &[
    "_",
    "COLUMNS",
    "GPG_TTY",
    "ITERM_SESSION_ID",
    "KITTY_WINDOW_ID",
    "LINES",
    "OLDPWD",
    "SHLVL",
    "SSH_AUTH_SOCK",
    "SSH_CLIENT",
    "SSH_CONNECTION",
    "SSH_TTY",
    "STY",
    "TERM_SESSION_ID",
    "TMUX",
    "TMUX_PANE",
    "WEZTERM_PANE",
    "WINDOW",
    "WINDOWID",
    "XDG_SESSION_ID",
];

impl Kept {
    /// Whether `options` ask for the same run again, or for the test by the place that the report names.
    fn is_for(&self, options: &Options) -> bool {
        let place = Filter { file: self.file().display().to_string(), line: Some(self.test.line) };
        let is_by_place = Options { filters: vec![place], ..options.anywhere() } == *options;
        let essence = |options: &Options| {
            let mut options = if is_by_place { options.anywhere() } else { options.clone() };
            options.color = false;
            options.interactive = false;
            options.kept_back = Vec::new();
            options.again = Again::default();
            options.env.retain(|name, _| !PASSING_VARIABLES.contains(&name.as_str()));
            options
        };
        essence(&self.options) == essence(options)
    }

    fn file(&self) -> &Path {
        self.test.file.strip_prefix(&self.config.root).unwrap_or(&self.test.file)
    }
}

/// What is known about the test that waited when a run begins.
enum Waited {
    Unknown,
    /// Whoever asked for this run knows what became of it.
    Told,
    /// Why it has to start over.
    Over(String),
}

enum Outcome {
    Finished(bool),
    Kept(Box<Kept>),
}

impl Engine {
    pub fn new(directory: PathBuf) -> Result<Self> {
        let (inbox, notices) = mpsc::unbounded_channel();
        let console = Console::default();
        let launcher = Launcher {
            directory,
            plugins: Arc::new(Plugins::new(console.clone())),
            translated: Arc::default(),
            inbox,
            console,
            node: node::program(None),
        };
        Ok(Self {
            crew: Crew {
                launcher,
                notices,
                waiting: VecDeque::new(),
                workers: HashMap::new(),
                next: 0,
                run: None,
                servers: Vec::new(),
                machines: None,
                services: Vec::new(),
                until: None,
                longest: Some(STAGE_TIMEOUT),
            },
            kept: None,
        })
    }

    /// Gets ready for a run with this many workers before anyone asks for it.
    pub fn prepare(&mut self, workers: usize) -> Result<()> {
        if let Some(run) = &self.crew.run {
            for plugin in &run.plugins {
                self.crew.launcher.plugins.prepare(plugin, workers, workers);
            }
        }
        // Our own workers are there at once; only those in Node are worth starting early.
        let in_node = self.crew.run.as_ref().map_or(0, |run| run.most_in_node);
        while self.crew.waiting.len() < in_node.min(workers) {
            self.crew.launch_node()?;
        }
        Ok(())
    }

    /// Gets ready for another run like the last one.
    pub fn prepare_again(&mut self) -> Result<()> {
        self.prepare(self.crew.run.as_ref().map_or(1, |run| run.most_at_once))
    }

    /// Runs what `options` selects and answers whether everything passed. Output goes to `reader`.
    pub async fn run(&mut self, options: Options, reader: mpsc::UnboundedSender<Output>) -> Result<bool> {
        let console = self.crew.launcher.console.clone();
        console.connect(Some(reader));
        let values = options.ground.secrets.iter().filter_map(|name| Some((name.as_str(), options.env.get(name)?.as_str())));
        let (secrets, short) = Secrets::new(values);
        console.keep(secrets);
        begin_mask(&console, &options, self.kept.is_some());
        let has_basis = |kept: &Kept| kept.basis == options.ground.basis();
        let goes_on = self.kept.as_ref().is_some_and(|kept| kept.is_for(&options) && has_basis(kept));
        let waited = if self.kept.is_some() { Waited::Told } else { Waited::Unknown };
        if !goes_on && let Some(kept) = self.kept.take() {
            console.leave(&options);
            if kept.is_for(&options) {
                console.error_line("  This run is from the start, as the files that the setup depends on have changed.");
            } else if kept.options.live.is_none() && options.keep_after.is_some() {
                console.error_line(format_args!(
                    "  This run is from the start, and {}:{} no longer waits: only what was run then, in the same way and with the \
                     same options, carries on from there.",
                    kept.file().display(),
                    kept.test.line
                ));
            }
            self.crew.let_go(kept).await;
            begin_mask(&console, &options, false);
        }
        let directory = &self.crew.launcher.directory;
        let config = options.config.as_ref().map(|config| directory.join(config));
        let root = config.as_deref().and_then(Path::parent).unwrap_or(directory);
        console.begin(root, &options, goes_on).await;
        for name in short {
            console.error_line(format_args!("  ! {name} is too short to be hidden in what this run prints and leaves"));
        }
        let env = report::show::is_wanted(options.interactive, &options.env).then(|| options.env.clone());
        let outcome = self.run_or_carry_on(options, waited).await.map_err(|error| console.cleaned(error));
        console.clean(self.leaves());
        let (is_told, said) = console.finish(&outcome, self.kept.is_some()).await;
        for closing in said {
            console.clean(&closing.files);
            if let (Some(page), Some(env)) = (&closing.open, &env) {
                report::show::open(page, env);
            }
            if let Some(run) = &mut self.crew.run {
                run.leaves.extend(closing.files);
            }
        }
        console.connect(None);
        outcome.map(|passed| passed && is_told)
    }

    async fn run_or_carry_on(&mut self, mut options: Options, mut waited: Waited) -> Result<bool> {
        self.crew.launcher.plugins.drop_outdated();
        let mut has_passed_from_there = false;
        self.crew.launcher.node = node::program(options.env.get(node::NAMED).map(String::as_str));
        if let Some(kept) = self.kept.take() {
            formats::read_again().await;
            match carry_on(&mut self.crew, &kept, &options).await? {
                Went::Further => {
                    self.kept = Some(kept);
                    return Ok(false);
                }
                Went::ToTheEnd => has_passed_from_there = true,
                Went::Nowhere(problem) => waited = Waited::Over(problem),
            }
            self.crew.let_go(kept).await;
        }
        let asked = options.clone();
        let (services, known) = match self.crew.machines {
            Some(_) => Default::default(),
            None => services::start(&options.ground, &options.env, &self.crew.launcher.console).await?,
        };
        self.crew.services = services;
        options.ground.settle(known, &mut options.env)?;
        // Files may have come or gone, and with them where imports lead.
        self.crew.launcher.translated = Arc::default();
        self.crew.run = Some(Run::new(&options));
        let is_set_up = match self.crew.machines {
            Some(_) => Ok(()),
            None => options.ground.set_up(&options.env, &self.crew.launcher.console).await,
        };
        let outcome = match is_set_up {
            Ok(()) if options.only_set_up => Ok(Outcome::Finished(true)),
            Ok(()) => run(&mut self.crew, options, waited).await,
            Err(error) => Err(error),
        };
        let passed = match outcome {
            Ok(Outcome::Kept(kept)) => {
                // The next run asks with the same words, not with the ports of this one.
                let basis = asked.ground.basis();
                self.kept = Some(Kept { options: asked, basis, ..*kept });
                Ok(false)
            }
            Ok(Outcome::Finished(passed)) => {
                self.crew.stop().await;
                Ok(passed && self.crew.run.as_ref().is_none_or(|run| run.is_clean))
            }
            Err(error) => {
                self.crew.stop().await;
                Err(error)
            }
        };
        if has_passed_from_there && matches!(passed, Ok(false)) {
            self.crew.launcher.console.line(
                "  The run from the start counts, so this is a failure. It passed when it was carried on: look for what an \
                 earlier run left behind, such as data.",
            );
        }
        passed
    }

    /// The same on several machines at once. Nothing is set up here, as every machine does that itself.
    pub async fn share(&mut self, options: Options, machines: Machines, reader: mpsc::UnboundedSender<Output>) -> Result<bool> {
        self.crew.machines = Some(machines);
        self.run(options, reader).await
    }

    /// Whether a run with these options is for a single test, apart from what that one depends on.
    pub async fn has_one_goal(&mut self, mut options: Options) -> Result<bool> {
        options.list = true;
        options.ground.settle(Vec::new(), &mut options.env)?;
        self.crew.launcher.node = node::program(options.env.get(node::NAMED).map(String::as_str));
        self.crew.run = Some(Run::new(&options));
        let opened = open(&mut self.crew, &options).await;
        self.abandon().await;
        let Opened { config, tests, .. } = opened?;
        Ok(only_goal(&tests, &config.projects).is_some())
    }

    /// The files and folders the last run left for whoever asked for it.
    pub fn leaves(&self) -> &[PathBuf] {
        self.crew.run.as_ref().map_or(&[], |run| &run.leaves)
    }

    /// What a run with these options would leave, going by the config alone.
    pub async fn would_leave(&mut self, mut options: Options) -> Result<Vec<PathBuf>> {
        options.ground.settle(Vec::new(), &mut options.env)?;
        self.crew.launcher.node = node::program(options.env.get(node::NAMED).map(String::as_str));
        self.crew.run = Some(Run::new(&options));
        let read = read_config(&mut self.crew, &options).await;
        self.abandon().await;
        let config = read?.config;
        let directory = &self.crew.launcher.directory;
        let reporters = Reporters::read(&config.reporter, &options.env, &config.root, directory, config.shard);
        let mut leaves = leaves(&config, &reporters, options.tells_where.then_some(directory));
        leaves.extend(report::places(&reporters.plugins, &config.root));
        Ok(leaves)
    }

    /// Starts only the servers of the config, for tests on another machine, and answers where they are. They run until
    /// [`Engine::abandon`].
    pub async fn serve(&mut self, mut options: Options, reader: mpsc::UnboundedSender<Output>) -> Result<Vec<String>> {
        let console = self.crew.launcher.console.clone();
        console.connect(Some(reader));
        options.ground.settle(Vec::new(), &mut options.env)?;
        self.crew.launcher.node = node::program(options.env.get(node::NAMED).map(String::as_str));
        self.crew.run = Some(Run::new(&options));
        let read = read_config(&mut self.crew, &options).await;
        self.abandon().await;
        let servers = read?.config.web_servers;
        let places = servers.iter().map(WebServer::place).collect::<Result<_>>()?;
        // They are on this computer, whatever the config was told.
        options.env.remove("EVERYTEST_ON");
        for started in start_servers(&servers, &console, &options).join_all().await {
            self.crew.servers.extend(started?);
        }
        Ok(places)
    }

    /// What the config has for Studio.
    pub(crate) async fn for_studio(&mut self, mut options: Options) -> Result<pages::Config> {
        options.ground.settle(Vec::new(), &mut options.env)?;
        self.crew.launcher.node = node::program(options.env.get(node::NAMED).map(String::as_str));
        self.crew.run = Some(Run::new(&options));
        let read = read_config(&mut self.crew, &options).await;
        self.abandon().await;
        let config = read?.config;
        let by = native::config_file(options.config.as_deref(), &self.crew.launcher.directory);
        let all = match &config.studio {
            serde_json::Value::Array(all) => all.as_slice(),
            one => std::slice::from_ref(one),
        };
        Ok(pages::Config {
            plugins: all.iter().filter_map(|one| Chosen::read(one, "studio").transpose()).collect::<Result<_>>()?,
            secrets: Chosen::read(&config.secrets, "secrets")?,
            by: by.unwrap_or_else(|| config.root.join("everytest.config.ts")),
            root: config.root,
        })
    }

    /// Has a signal that ends this process wait until what happened so far is in the record.
    pub fn write_before_the_end(&self) {
        ending::write_first(self.crew.launcher.console.clone());
    }

    /// Ends what an interrupted run left, without waiting for its tests.
    pub async fn abandon(&mut self) {
        self.crew.workers.clear();
        self.crew.launcher.console.settle().await;
        self.crew.stop().await;
    }

    /// Has the plugins end, and says which of them did not by themselves.
    pub async fn end(&mut self) -> Vec<String> {
        self.crew.launcher.plugins.end().await
    }

    /// Lets a kept test clean up after itself.
    pub async fn let_go(&mut self) {
        if let Some(kept) = self.kept.take() {
            self.crew.let_go(kept).await;
        }
    }
}

/// How far a kept test got when it was carried on.
enum Went {
    /// It has to start over, and why.
    Nowhere(String),
    /// It stopped again, and waits there.
    Further,
    ToTheEnd,
}

/// Runs a kept test on from where it stopped.
async fn carry_on(crew: &mut Crew, kept: &Kept, options: &Options) -> Result<Went> {
    let started = Instant::now();
    let console = crew.launcher.console.clone();
    let has_changed = kept.config.web_servers.iter().any(|server| {
        server.files(&kept.test.file).is_none_or(|files| {
            files.iter().any(|(path, now)| kept.files.get(path).is_none_or(|before| before != now && before.0 <= kept.began))
        })
    });
    let mut has_restarted = false;
    let mut has_test_changed = false;
    let mut is_further = false;
    // The plugin of a format never says what was repeated, so each way is tried once.
    let attempt = loop {
        console.of(kept.worker).began(&kept.test.id, 0, true, crew.place(kept.worker).1);
        crew.send(kept.worker, ToWorker::CarryOn { follow: console.follow() });
        let attempt = crew
            .expect(kept.worker, |message| match message {
                FromWorker::CarriedOn(attempt) => Some(*attempt),
                message => {
                    event::meanwhile(&kept.test.id, message).into_iter().for_each(|event| console.happened(|| event));
                    None
                }
            })
            .await;
        match &attempt {
            // The worker knows the changed test by now, so next it takes the app for what changed.
            Ok(CarriedOn { stuck: true, repeated: None, .. }) if !has_test_changed => has_test_changed = true,
            // It failed on the page from before the app changed, which says nothing about the app.
            Ok(CarriedOn { result: Some(result), repeated: None, .. })
                if !is_further && has_changed && options.live.is_none() && result.kept && result.status == Status::Failed =>
            {
                is_further = true;
            }
            Ok(CarriedOn { stuck: true, .. }) if has_changed && !has_restarted && !crew.servers.is_empty() => {
                let commands: Vec<_> = crew.servers.iter().map(|server| format!("`{}`", server.command())).collect();
                console.line(format_args!("  It stopped at the same step again, so {} is restarted.", commands.join(" and ")));
                match crew.restart_servers(options.color).await {
                    Ok(true) => has_restarted = true,
                    Ok(false) => {
                        break Err(Error::Setup("the server was restarted, and gives the tests other variables now".into()));
                    }
                    Err(error) => break Err(error),
                }
            }
            _ => break attempt,
        }
    };
    let problem = match attempt {
        Ok(CarriedOn { result: Some(result), .. }) if options.live.is_some() => {
            console.line(live(&result, &kept.config.root));
            return Ok(Went::Further);
        }
        // Steps done twice can be what makes a later one fail, so only a run from the start can tell.
        Ok(CarriedOn { result: Some(result), repeated, .. })
            if result.status == Status::Failed && repeated.map_or(has_changed, |steps| steps > 0) =>
        {
            let problem = match repeated {
                None => "it failed further on, and the app has changed too".to_owned(),
                Some(1) => "it failed further on, but after 1 step was done again, which can be the reason".to_owned(),
                Some(steps) => format!("it failed further on, but after {steps} steps were done again, which can be the reason"),
            };
            if has_restarted { format!("the server was restarted, and {problem}") } else { problem }
        }
        Ok(CarriedOn { result: Some(result), repeated, .. }) => {
            let how = match repeated {
                None => "from where the test stopped".to_owned(),
                Some(1) => "with the app as it is now, and 1 step done again".to_owned(),
                Some(steps) => format!("with the app as it is now, and {steps} steps done again"),
            };
            console.line(format_args!("  Carried on {how}:"));
            let (goes_on, passed) = (result.kept, result.status == Status::Passed);
            let tests = std::slice::from_ref(&kept.test);
            let reporters = Reporters::read(
                &kept.config.reporter,
                &options.env,
                &kept.config.root,
                &crew.launcher.directory,
                kept.config.shard,
            );
            let mut report = Report::new(&kept.config, &reporters, &options.env, tests, &console, options.color);
            report.again.clone_from(&options.again);
            report.config_file.clone_from(&options.config);
            report.longest = crew.longest;
            let tried = Tried { result, place: crew.place(kept.worker), began: SystemTime::now() };
            console.happened(|| tried.event(&kept.test, 0, true));
            report.record(kept.test.project, &kept.test.file, tried, true);
            if passed {
                console.line("  It passes from there on. Now the whole test from the start, which is the run that counts:");
                return Ok(Went::ToTheEnd);
            }
            report.finish(started.elapsed(), false)?;
            if goes_on {
                console.line(
                    "  This was not a run from the start: its page and data are those of the runs before. If the failure looks \
                     wrong, add `--continue never`, or `from_start` to a call, to run all of it from the start.",
                );
                return Ok(Went::Further);
            }
            "it cannot be carried on again".to_owned()
        }
        Ok(CarriedOn { problem, stuck, .. }) => {
            for server in kept.config.web_servers.iter().filter(|_| stuck && has_changed) {
                if let Some(url) = server.url().filter(|_| !crew.servers.iter().any(|running| running.is(server))) {
                    console.line(format_args!(
                        "  The server at {url} was already running, so it was not restarted. If it does not show changes by itself, restart it."
                    ));
                }
            }
            let is_same = !has_changed && !has_test_changed && !kept.config.web_servers.is_empty();
            match problem.unwrap_or_default() {
                problem if has_restarted => format!("the server was restarted, and {problem}"),
                problem if stuck && is_same => format!("{problem}, and no file has changed since"),
                // Why it could not be tried another way matters less.
                _ if has_test_changed => "it stopped at the same step again".to_owned(),
                _ if is_further && !stuck => "it failed further on, and the app has changed too".to_owned(),
                problem => problem,
            }
        }
        Err(error) => error.to_string(),
    };
    Ok(Went::Nowhere(problem))
}

/// A run that knows its config and its tests.
struct Opened {
    /// Workers that know the config and are free.
    idle: Vec<WorkerId>,
    config: Config,
    reporters: Reporters,
    servers: JoinSet<Result<Option<Running>>>,
    tests: Vec<Test>,
    /// Files our own runtime cannot run.
    for_node: HashSet<PathBuf>,
}

/// Which tests to look for.
#[derive(Clone)]
struct Wanted {
    projects: BTreeSet<usize>,
    filters: Vec<Filter>,
    grep: Option<String>,
    grep_invert: Option<String>,
    only_listed: Option<Vec<Listed>>,
    not_listed: Vec<Listed>,
    kept_back: Vec<PathBuf>,
}

/// A config, and the workers that know it.
struct Read {
    config: Config,
    idle: Vec<WorkerId>,
    first: WorkerId,
}

/// Reads the config, with Node if our own runtime cannot.
async fn read_config(crew: &mut Crew, options: &Options) -> Result<Read> {
    let console = crew.launcher.console.clone();
    let directory = crew.launcher.directory.clone();
    let asked = options.env.get("EVERYTEST_RUNTIME").map(String::as_str);
    let is_cypress = runtime::runs_cypress(&directory, options.config.as_deref(), &options.overrides);
    crew.longest = options.stage_timeout.map_or(Some(STAGE_TIMEOUT), |ms| (ms > 0).then(|| Duration::from_millis(ms.into())));
    let mut first = crew.hire(if is_cypress || asked == Some("node") { Runtime::Node } else { Runtime::Native })?;
    let mut idle = Vec::new();
    crew.until = None;
    let mut config = crew.ready(first).await?;
    if let Err(reasons) = config {
        crew.dismiss(first).await;
        first = crew.hire(Runtime::Node)?;
        config = crew.ready(first).await?;
        let settled = config.as_mut().ok().and_then(|config| config.settled.take());
        if let Some(run) = &mut crew.run
            && settled.is_some()
        {
            // Our own workers start from what Node read.
            run.settled = settled;
            idle.push(first);
            first = crew.hire(Runtime::Native)?;
            config = crew.ready(first).await?;
        } else {
            explain("Node runs the tests, as EveryTest cannot read their config yet:", &reasons, &directory, &console);
        }
    }
    let mut config = config.map_err(|reasons| Error::Setup(reasons.join("\n")))?;
    if !options.add_reporters.is_empty() {
        config.reporter = with_added(config.reporter, &options.add_reporters);
    }
    Ok(Read { config, idle, first })
}

/// Reads the config and finds the tests. Node does what our own runtime cannot.
async fn open(crew: &mut Crew, options: &Options) -> Result<Opened> {
    let console = crew.launcher.console.clone();
    let directory = crew.launcher.directory.clone();
    let asked = options.env.get("EVERYTEST_RUNTIME").map(String::as_str);
    let Read { mut config, mut idle, first } = read_config(crew, options).await?;
    if options.is_alone {
        config.workers.get_or_insert_with(|| "100%".into());
    }
    let is_cypress = || runtime::runs_cypress(&directory, options.config.as_deref(), &options.overrides);
    if options.live.is_some() && crew.runtime(first) == Some(Runtime::Node) && !is_cypress() {
        return Err(Error::Setup("steps cannot be tried where Node has to run the tests".into()));
    }
    idle.push(first);
    let limit = Duration::from_millis(config.global_timeout);
    crew.until = (!limit.is_zero()).then(|| (Instant::now() + limit, limit));
    let by = native::config_file(options.config.as_deref(), &directory);
    let named_by = by.clone().unwrap_or_else(|| config.root.join("everytest.config.ts"));
    // Who runs tests on another machine agreed on their own.
    let goes_by_lock = options.env.contains_key("CI") || options.env.contains_key("EVERYTEST_ON");
    keeper::keep(Chosen::read(&config.secrets, "secrets")?, &named_by, &config.root, goes_by_lock)?;
    let formats = match &config.formats {
        serde_json::Value::Array(all) => {
            all.iter().filter_map(|one| Chosen::read(one, "formats").transpose()).collect::<Result<_>>()?
        }
        one => Chosen::read(one, "formats")?.into_iter().collect::<Vec<_>>(),
    };
    let folders = config.described["projects"].as_array().into_iter().flatten();
    let folders: Vec<_> = folders.filter_map(|project| project["testDir"].as_str().map(PathBuf::from)).collect();
    let place = formats::Place { by: &named_by, root: &config.root, folders: &folders, env: &options.env, goes_by_lock };
    formats::read(formats, &place, |value| console.mask().add(value)).await?;
    for name in crew.launcher.plugins.stand_in(&config.plugins, &named_by, &config.root, goes_by_lock)? {
        console.error_line(format_args!("  {} stands in for the plugin {name}, as the config says", config.plugins[&name]));
    }

    let projects = projects_named(&options.projects, &config.projects)?;
    if !options.list && options.live.is_none() {
        for folder in output_folders(&config, &projects) {
            empty(&folder, &config, &directory, &console)?;
        }
    }

    let reporters = Reporters::read(&config.reporter, &options.env, &config.root, &directory, config.shard);
    if let Some(run) = &mut crew.run {
        run.leaves = leaves(&config, &reporters, options.tells_where.then_some(&directory));
    }
    if !options.list && options.live.is_none() {
        // A report that the command line names needs nobody's word.
        let by = by.filter(|_| options.overrides.get("reporter").is_none());
        let begin = |chosen| Told::begin(chosen, by.as_deref(), &config.root, &options.env, &console);
        console.report_to(reporters.plugins.iter().map(begin).collect::<Result<_>>()?);
    }
    console.set_quiet(config.quiet || reporters.is_for_a_program());
    // Servers take the longest to start, so they start while the tests are being collected.
    let servers = if options.list || crew.machines.is_some() {
        JoinSet::new()
    } else {
        if options.has_servers_afar {
            config.web_servers.clear();
        }
        config.web_servers.splice(0..0, options.ground.web_servers(&options.env));
        start_servers(&config.web_servers, &console, options)
    };
    let mut finder = Finder { crew, idle, first, asked, for_node: HashSet::new() };
    let wanted = Wanted {
        projects,
        filters: options.filters.clone(),
        grep: options.grep.clone(),
        grep_invert: options.grep_invert.clone(),
        only_listed: options.only_listed.clone(),
        not_listed: options.not_listed.clone(),
        kept_back: options.kept_back.clone(),
    };
    let mut tests = finder.select(wanted, &config, options, &console).await?;
    aside::mark(&mut tests, &config)?;
    let Finder { idle, for_node, .. } = finder;
    Ok(Opened { idle, config, reporters, servers, tests, for_node })
}

/// Where a run writes what is worth keeping, with all that is kept of it in `recorded`.
fn leaves(config: &Config, reporters: &Reporters, recorded: Option<&PathBuf>) -> Vec<PathBuf> {
    let folders = config.described["projects"].as_array().into_iter().flatten();
    let mut leaves: Vec<PathBuf> = folders.filter_map(|project| project["outputDir"].as_str().map(PathBuf::from)).collect();
    if leaves.is_empty() {
        leaves.push(config.root.join("test-results"));
    }
    leaves.extend(reporters.documents.iter().filter_map(|document| document.file.clone()));
    leaves.push(config.root.join(LAST_RUN));
    leaves.extend(recorded.map(|directory| directory.join(RUNS)));
    leaves.sort();
    leaves.dedup();
    leaves
}

/// Where the tests of `projects` put their files.
fn output_folders(config: &Config, projects: &BTreeSet<usize>) -> BTreeSet<PathBuf> {
    let folder = |index: &usize| config.described["projects"][index]["outputDir"].as_str().map(Path::new);
    // Without a slash at the end, which would follow a link.
    projects.iter().filter_map(folder).map(|folder| folder.components().collect()).collect()
}

/// Deletes what an earlier run left in an output folder.
fn empty(folder: &Path, config: &Config, directory: &Path, console: &Console) -> Result<()> {
    let failed = || Error::io(format!("cannot empty {}", folder.display()));
    let kind = match fs::symlink_metadata(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        found => found.map_err(failed())?.file_type(),
    };
    if !kind.is_dir() {
        // Windows deletes a link to a folder as it does a folder.
        let gone = fs::remove_file(folder).or_else(|error| fs::remove_dir(folder).map_err(|_| error));
        return gone.map_err(failed());
    }
    let folder = fs::canonicalize(folder).map_err(failed())?;
    let test_folders = config.described["projects"].as_array().into_iter().flatten();
    let precious = test_folders.filter_map(|project| project["testDir"].as_str().map(Path::new));
    if precious.chain([&*config.root, directory]).any(|path| fs::canonicalize(path).is_ok_and(|path| path.starts_with(&folder))) {
        console.error_line(format_args!("  ! {} is not emptied, as your tests are in it", folder.display()));
        return Ok(());
    }
    match fs::remove_dir_all(&folder) {
        // Something is mounted there, as in a container.
        Err(error) if error.kind() == io::ErrorKind::ResourceBusy => Ok(()),
        outcome => outcome.map_err(failed()),
    }
}

/// Finds tests with workers that know the config.
struct Finder<'c> {
    crew: &'c mut Crew,
    idle: Vec<WorkerId>,
    /// The worker that looks first.
    first: WorkerId,
    /// The runtime that has to do everything.
    asked: Option<&'c str>,
    /// Files our own runtime cannot run.
    for_node: HashSet<PathBuf>,
}

impl Finder<'_> {
    /// The tests this run can and should execute.
    async fn select(&mut self, wanted: Wanted, config: &Config, options: &Options, console: &Console) -> Result<Vec<Test>> {
        let projects = &config.projects;
        let is_all = wanted.filters.is_empty()
            && wanted.grep.is_none()
            && wanted.grep_invert.is_none()
            && wanted.only_listed.is_none()
            && wanted.not_listed.is_empty();
        let asked_for = wanted.projects.clone();
        let collected = self.find(wanted.clone()).await?;
        if collected.has_only && config.forbid_only {
            return Err(Error::Setup("test.only is forbidden, and a test uses it".into()));
        }
        let mut is_all = is_all && !collected.has_only;
        let mut tests = usable(collected, config, console)?;
        if options.live.is_some() {
            let is_for_others = |name: &String| {
                projects.iter().any(|project| project.dependencies.contains(name) || project.teardown.as_ref() == Some(name))
            };
            tests.retain(|test| asked_for.len() == 1 || !is_for_others(&projects[test.project].name));
            tests.truncate(1);
            tests.iter_mut().for_each(|test| test.retries = 0);
        }
        let found = tests.len();
        if let Some(reference) = &options.only_changed {
            let changed = options.changed.clone().map_or_else(|| changed_since(reference, &config.root), Ok)?;
            keep_changed(&mut tests, &changed);
        }
        let needed = |tests: &[Test]| {
            let given = tests.iter().map(|test| test.project).collect();
            if options.no_deps { BTreeSet::new() } else { needed(&given, projects) }
        };
        let machines = self.crew.machines.as_ref().map_or(1, |machines| machines.all.len());
        let workers = worker_count(config.workers.as_deref())? * machines;
        if let Some(shard) = config.shard.filter(|_| options.part.is_none()) {
            let everywhere = needed(&tests);
            tests.retain(|test| !everywhere.contains(&test.project));
            keep_shard(&mut tests, shard, weighs_without_skipped(&config.root))?;
        }
        if options.last_failed {
            let file = options.last_run(&self.crew.launcher.directory).unwrap_or_else(|| config.root.join(LAST_RUN));
            match failed_last(&file) {
                Some(failed) => keep_failed(&mut tests, &failed, projects, &config.root),
                None => {
                    console.error_line(format_args!("  ! There is no last run in {}, so nothing is left out", file.display()))
                }
            }
        }
        if let Some(only) = &options.only {
            keep_failed(&mut tests, only, projects, &config.root);
            let here: HashSet<_> = tests.iter().map(|test| test.id.as_str()).collect();
            match only.len() - here.len() {
                0 => {}
                _ if here.is_empty() => {
                    return Err(Error::Setup("none of the tests of that run are in this project as it is now".into()));
                }
                gone => console
                    .error_line(format_args!("  ! {gone} of {} tests of that run are not in this project any more", only.len())),
            }
        }
        divide(&mut tests, workers);
        is_all &= tests.len() == found;

        // What others depend on runs in full.
        let needed = needed(&tests);
        // Once, however often the others do.
        let is_wanted = |test: &Test| test.round == 0 || !needed.contains(&test.project);
        if !needed.is_empty() && !(is_all && needed.is_subset(&asked_for)) {
            tests.retain(|test| !needed.contains(&test.project));
            let kept_back = options.kept_back.clone();
            let all = Wanted {
                projects: needed.clone(),
                filters: Vec::new(),
                grep: None,
                grep_invert: None,
                only_listed: None,
                not_listed: Vec::new(),
                kept_back,
            };
            let mut others = usable(self.find(all).await?, config, console)?;
            divide(&mut others, workers);
            tests.extend(others);
            tests.sort_by(|a, b| (a.project, a.file.as_os_str()).cmp(&(b.project, b.file.as_os_str())));
        }
        tests.retain(is_wanted);
        let is_fine = options.pass_with_no_tests
            || options.only_changed.is_some()
            || options.only_listed.is_some()
            || !options.not_listed.is_empty()
            || config.shard.is_some();
        if tests.is_empty() && !is_fine {
            return Err(Error::Setup(self.nothing_found(wanted, config).await?));
        }
        Ok(tests)
    }

    /// Lines move when a file is edited, so whoever asked for one is told where the tests are.
    async fn nothing_found(&mut self, wanted: Wanted, config: &Config) -> Result<String> {
        const SHOWN: usize = 5;
        let [Filter { file, line: Some(line) }] = &wanted.filters[..] else { return Ok("no tests found".to_owned()) };
        let mut problem = format!("no tests found at {file}:{line}");
        let filters = vec![Filter { file: file.clone(), line: None }];
        let there = self.find(Wanted { filters, ..wanted }).await?.tests;
        let places: BTreeSet<_> = there.iter().map(|test| (&test.file, test.line)).collect();
        if !places.is_empty() {
            let place =
                |(file, line): &(&PathBuf, u32)| format!("{}:{line}", file.strip_prefix(&config.root).unwrap_or(file).display());
            let more = if places.len() > SHOWN { ", ..." } else { "" };
            let shown: Vec<_> = places.iter().take(SHOWN).map(place).collect();
            problem += &format!(". There are tests at {}{more}", shown.join(", "));
        }
        Ok(problem)
    }

    /// The tests in the files, of which Node reads those that our own runtime cannot.
    async fn find(&mut self, wanted: Wanted) -> Result<Collected> {
        let mut collected = self.crew.collect(self.first, wanted.clone()).await?;
        if !collected.left.is_empty() {
            let mut files: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
            for left in std::mem::take(&mut collected.left) {
                files.entry(left.file).or_default().extend(left.reasons);
            }
            let filters = files.keys().flat_map(|file| narrowed(&wanted.filters, file)).collect();
            let handed: Vec<_> = files.keys().cloned().collect();
            files.retain(|file, _| self.for_node.insert(file.clone()));
            self.explain(&files)?;
            let node = self.node().await?;
            let found = self.crew.collect(node, Wanted { filters, ..wanted }).await?;
            let is_silent = |file: &&PathBuf| {
                found.declared.get(*file).is_none_or(|count| *count == 0)
                    && !found.errors.iter().any(|error| error.file == **file)
            };
            if let Some(file) = handed.iter().find(is_silent) {
                let file = file.strip_prefix(&self.crew.launcher.directory).unwrap_or(file).display();
                return Err(Error::Setup(format!("EveryTest left ./{file} to Node, which found no tests in it")));
            }
            collected.add(found);
        }
        if self.crew.runtime(self.first) == Some(Runtime::Node) {
            self.for_node.extend(collected.tests.iter().map(|test| test.file.clone()));
        }
        Ok(collected)
    }

    fn explain(&self, files: &BTreeMap<PathBuf, Vec<String>>) -> Result<()> {
        if files.is_empty() {
            return Ok(());
        }
        let reasons = files.values().filter_map(|reasons| match &reasons[..] {
            [] => None,
            [only] => Some(only.clone()),
            [first, more @ ..] => Some(format!("{first} (and {} more)", more.len())),
        });
        let reasons: Vec<_> = reasons.collect();
        if self.asked == Some("native") {
            return Err(Error::Setup(format!("EveryTest cannot translate\n    {}", reasons.join("\n    "))));
        }
        let title = format!("Node runs {} of the test files, as EveryTest cannot translate them yet:", files.len());
        explain(&title, &reasons, &self.crew.launcher.directory, &self.crew.launcher.console);
        Ok(())
    }

    /// A worker in Node that knows the config.
    async fn node(&mut self) -> Result<WorkerId> {
        if let Some(node) = self.idle.iter().find(|worker| self.crew.runtime(**worker) == Some(Runtime::Node)) {
            return Ok(*node);
        }
        let node = self.crew.hire(Runtime::Node)?;
        self.crew.ready(node).await?.map_err(|reasons| Error::Setup(reasons.join("\n")))?;
        self.idle.push(node);
        Ok(node)
    }
}

/// The filters that select the same tests of one file, and nothing else.
fn narrowed(filters: &[Filter], file: &Path) -> Vec<Filter> {
    let file = file.to_string_lossy();
    let lines = filters.iter().filter(|filter| filter.matches(&file)).map(|filter| filter.line);
    let mut narrowed: Vec<_> = lines.map(|line| Filter { file: file.clone().into_owned(), line }).collect();
    if narrowed.is_empty() {
        narrowed.push(Filter { file: file.into_owned(), line: None });
    }
    narrowed
}

/// Says what could not be translated, so that it can be changed, or added to EveryTest.
fn explain(title: &str, reasons: &[String], directory: &Path, console: &Console) {
    const SHOWN: usize = 5;
    console.error_line(format_args!("  {title}"));
    let directory = format!("{}/", directory.display());
    for reason in reasons.iter().take(SHOWN) {
        console.error_line(format_args!("    {}", reason.replace(&directory, "")));
    }
    if reasons.len() > SHOWN {
        console.error_line(format_args!("    and {} more", reasons.len() - SHOWN));
    }
}

async fn run(crew: &mut Crew, options: Options, waited: Waited) -> Result<Outcome> {
    let began = SystemTime::now();
    let started = Instant::now();
    let console = crew.launcher.console.clone();
    let Opened { mut idle, config, reporters, servers, mut tests, for_node } = open(crew, &options).await?;
    console.happened(|| Event::Found {
        tests: tests.iter().map(|test| event::listed(test, &config.projects[test.project].name)).collect(),
    });
    if options.list {
        for test in &tests {
            let file = test.file.strip_prefix(&config.root).unwrap_or(&test.file);
            console.line(format_args!("  {}:{} › {}", file.display(), test.line, test.titles.join(" › ")));
        }
        console.line(format_args!("  {} tests", tests.len()));
        return Ok(Outcome::Finished(true));
    }
    if tests.is_empty() {
        console.line("  Nothing to run");
        return Ok(Outcome::Finished(true));
    }
    if let Some(machines) = crew.machines.take() {
        if let Some(seed) = &options.shuffle {
            console.error_line(format_args!("  In a random order; for the same one again: --shuffle={seed}"));
            shuffle(&mut tests, seed);
        }
        let mut report = Report::new(&config, &reporters, &options.env, &tests, &console, options.color);
        report.again.clone_from(&options.again);
        report.longest = crew.longest;
        report.last_run = options.last_run(&crew.launcher.directory);
        let all = tests.iter().map(|test| test.project).collect();
        let needed = if options.no_deps { BTreeSet::new() } else { needed(&all, &config.projects) };
        return share::run(&tests, &config, needed, report, &console, started, machines).await.map(Outcome::Finished);
    }
    match waited {
        Waited::Over(problem) => {
            let end = if problem.ends_with('?') { "" } else { "." };
            console.line(format_args!("  Starting over: {problem}{end}"));
        }
        Waited::Unknown if options.keep_after.is_some() && options.live.is_none() => {
            let goal = only_goal(&tests, &config.projects);
            if let Some(test) = goal.filter(|test| waited_last(test, &config.projects, &config.root)) {
                let file = test.file.strip_prefix(&config.root).unwrap_or(&test.file);
                console.error_line(format_args!(
                    "  This run is from the start, and {}:{} no longer waits: its time is over, or its session has ended.",
                    file.display(),
                    test.line
                ));
            }
        }
        _ => {}
    }

    let (started_servers, failed): (Vec<_>, Vec<_>) = servers.join_all().await.into_iter().partition(Result::is_ok);
    crew.servers.extend(started_servers.into_iter().flatten().flatten());
    if let Some(Err(error)) = failed.into_iter().next() {
        return Err(error);
    }
    let told = crew.told();
    if !told.is_empty() {
        // Workers that are there already do not know what the servers said.
        for worker in idle.drain(..) {
            crew.dismiss(worker).await;
        }
        if let Some(run) = &mut crew.run {
            run.env.extend(told);
        }
    }
    let goal = options
        .keep_after
        .filter(|_| !reporters.is_for_a_program() && options.part.is_none())
        .and_then(|_| only_goal(&tests, &config.projects))
        .cloned();
    let global = if config.global_setup || config.global_teardown { Some(crew.set_up(&mut idle).await?) } else { None };
    let mut formats: BTreeMap<usize, BTreeSet<PathBuf>> = BTreeMap::new();
    for test in &tests {
        if let Some(format) = formats::run_by(&test.file) {
            formats.entry(format).or_default().insert(test.file.clone());
        }
    }
    if let Some(run) = &mut crew.run {
        let set = formats::set_up(&formats, &run.env).await?;
        console.mask().read_env(&set);
        run.env.extend(set);
    }
    let work = Work {
        idle,
        config: &config,
        tests: &tests,
        for_node,
        reporters: &reporters,
        options: &options,
        has_goal: goal.is_some(),
        started,
    };
    let (passed, kept) = execute(crew, work).await?;
    if let (Some(worker), Some(test)) = (kept, goal) {
        let files = config.web_servers.iter().filter_map(|server| server.files(&test.file)).flatten().collect();
        return Ok(Outcome::Kept(Box::new(Kept {
            options,
            config,
            test,
            worker,
            global,
            formats,
            files,
            began,
            basis: Vec::new(),
        })));
    }
    if let Some(global) = global {
        crew.global(global, Stage::Teardown).await?.map_err(|reasons| Error::Setup(reasons.join("\n")))?;
    }
    formats::tear_down(&formats).await?;
    Ok(Outcome::Finished(passed))
}

/// The test a run is about, when it is about one: all others are there because its project depends on them.
fn only_goal<'a>(tests: &'a [Test], projects: &[Project]) -> Option<&'a Test> {
    let is_dependency = |test: &Test| projects.iter().any(|p| p.dependencies.contains(&projects[test.project].name));
    let mut goals = tests.iter().filter(|test| !is_dependency(test));
    goals.next().filter(|_| goals.next().is_none())
}

fn start_servers(servers: &[WebServer], console: &Console, options: &Options) -> JoinSet<Result<Option<Running>>> {
    let on = options.env.get("EVERYTEST_ON");
    servers.iter().cloned().map(|server| server.start(console.clone(), options.color, on.cloned())).collect()
}

/// The tests found, without those for browsers that are not driven yet.
fn usable(collected: Collected, config: &Config, console: &Console) -> Result<Vec<Test>> {
    if !collected.errors.is_empty() {
        let errors = load_errors(&collected.errors, &config.root);
        return Err(Error::Setup(format!("some test files could not be loaded\n{errors}")));
    }
    let mut unsupported = BTreeSet::new();
    let mut tests = collected.tests;
    tests.retain(|test| {
        let project = &config.projects[test.project];
        if project.browser != BROWSER {
            unsupported.insert((&project.name, &project.browser));
        }
        project.browser == BROWSER
    });
    for (name, browser) in unsupported {
        console.error_line(format_args!("  ! the project \"{name}\" was left out: EveryTest does not drive {browser} yet"));
    }
    Ok(tests)
}

pub fn worker_count(asked: Option<&str>) -> Result<usize> {
    let processors = processors();
    let Some(asked) = asked else { return Ok((processors / 2).max(1)) };
    let count = match asked.strip_suffix('%') {
        Some(share) => share.parse::<usize>().map(|share| processors * share / 100),
        None => asked.parse(),
    };
    count.map(|count| count.max(1)).map_err(|_| Error::Setup(format!("\"{asked}\" is not a number of workers")))
}

fn runtime_for(for_node: &HashSet<PathBuf>, file: &Path) -> Runtime {
    match formats::run_by(file) {
        Some(format) => Runtime::Format(format),
        None if for_node.contains(file) => Runtime::Node,
        None => Runtime::Native,
    }
}

/// What a run has to do once its tests are known.
struct Work<'r> {
    /// Workers that already know the config.
    idle: Vec<WorkerId>,
    config: &'r Config,
    tests: &'r [Test],
    /// Files our own runtime cannot run.
    for_node: HashSet<PathBuf>,
    reporters: &'r Reporters,
    options: &'r Options,
    /// Whether all of it is about one test.
    has_goal: bool,
    started: Instant,
}

/// Runs the tests to the end and prints the report.
async fn execute(crew: &mut Crew, work: Work<'_>) -> Result<(bool, Option<WorkerId>)> {
    let Work { mut idle, config, tests, for_node, reporters, options, has_goal, started } = work;
    let console = crew.launcher.console.clone();
    let mut report = Report::new(config, reporters, &options.env, tests, &console, options.color);
    report.again.clone_from(&options.again);
    report.config_file.clone_from(&options.config);
    report.longest = crew.longest;
    report.last_run = options.last_run(&crew.launcher.directory);
    let mut schedule = match &options.shuffle {
        None => Schedule::new(tests, &config.projects)?,
        Some(seed) => {
            console.error_line(format_args!("  In a random order; for the same one again: --shuffle={seed}"));
            let mut tests = tests.to_vec();
            shuffle(&mut tests, seed);
            Schedule::new(&tests, &config.projects)?
        }
    };
    let mut given = options.part.clone().map(Given::new);
    if given.is_some() {
        let all = tests.iter().map(|test| test.project).collect();
        schedule.hold(&if options.no_deps { BTreeSet::new() } else { needed(&all, &config.projects) });
        report.is_told = true;
    }
    // How many lines it has, and after which it was told that everything on them is done.
    let (mut lines, mut told) = (0, None);
    let limit = config.max_failures;
    let deadline = (config.global_timeout > 0).then(|| started + Duration::from_millis(config.global_timeout));
    let count = worker_count(config.workers.as_deref())?.min(schedule.width());
    report.workers = count;
    let known: Known = tests.iter().map(|test| ((test.project, test.file.as_path(), test.index), test)).collect();
    let named: HashMap<String, &Test> = match given {
        Some(_) => tests.iter().map(|test| (parts::name(test, &config.projects, &config.root), test)).collect(),
        None => HashMap::new(),
    };

    let mut plugins: BTreeMap<&Need, usize> = BTreeMap::new();
    for plugin in tests.iter().flat_map(|test| &test.plugins) {
        *plugins.entry(plugin).or_default() += 1;
    }
    for (plugin, sessions) in &plugins {
        crew.launcher.plugins.prepare(plugin, *sessions, count.min(*sessions));
    }
    if let Some(run) = &mut crew.run {
        run.plugins = plugins.into_keys().cloned().collect();
    }
    let queue = Queue::new(schedule, for_node, has_goal);
    // However this ends, as when somebody interrupts it.
    let _end = Ending(&queue);
    let mut busy: HashMap<WorkerId, Assignment> = HashMap::new();
    let mut starting: HashSet<WorkerId> = HashSet::new();
    let mut failures = 0;
    let mut kept = None;

    loop {
        {
            let mut left = queue.left();
            let Left { schedule, for_node, .. } = &mut *left;
            for worker in std::mem::take(&mut idle) {
                let runtime = crew.runtime(worker);
                let Some(group) = schedule.next(worker, |file| runtime == Some(runtime_for(for_node, file))) else {
                    idle.push(worker);
                    continue;
                };
                let Group { project, file, tests } = group.clone();
                let allowed = |index: usize| known.get(&(project, file.as_path(), index)).map_or(0, |test| test.retries);
                // The last attempt at the last test: nothing else will want this worker or what it uses.
                let keep = has_goal
                    && busy.is_empty()
                    && schedule.is_last()
                    && tests.iter().all(|turn| turn.attempt >= allowed(turn.index));
                let limits = tests.iter().map(|turn| {
                    known.get(&(project, file.as_path(), turn.index)).map_or((0, 0), |test| (test.timeout, test.retries))
                });
                let limits = limits.collect();
                crew.send(
                    worker,
                    ToWorker::Run { project, file, tests, limits, keep, follow: console.follow(), queue: queue.clone() },
                );
                busy.insert(worker, Assignment::new(group));
            }
            if schedule.is_done() {
                break;
            }
            let at_work = busy.len() + idle.len() + starting.len();
            let mut leaving = crew.testing().saturating_sub(at_work);
            // With everybody at work there is nobody to start or to stop.
            let is_settled = crew.testing() >= count && idle.is_empty();
            let runtimes = [Runtime::Node, Runtime::Native].into_iter().chain((0..formats::count()).map(Runtime::Format));
            for runtime in runtimes.filter(|_| !is_settled) {
                let waiting = schedule.waiting(|file| runtime_for(for_node, file) == runtime);
                let share = (count * waiting).div_ceil(schedule.waiting(|_| true).max(1));
                let on_the_way = starting.iter().filter(|worker| crew.runtime(**worker) == Some(runtime)).count();
                for _ in on_the_way..waiting.min(share) {
                    if crew.testing() < count {
                        starting.insert(crew.hire(runtime)?);
                    } else if leaving > 0 {
                        // Its successor starts once it is gone, as that one takes over its index and whatever tests keep there.
                        leaving -= 1;
                    } else if let Some(unfit) = idle.pop() {
                        crew.send(unfit, ToWorker::Stop {});
                    }
                }
            }
        }

        if queue.left().schedule.is_idle() && told != Some(lines) {
            console.idle(count, lines);
            told = Some(lines);
        }
        let news = async {
            let more = async {
                match &mut given {
                    Some(given) => given.more().await,
                    None => pending().await,
                }
            };
            tokio::select! {
                next = crew.next() => next.map(Ok),
                more = more => more.map(Err),
            }
        };
        let next = match deadline {
            Some(deadline) => timeout_at(deadline.into(), news).await,
            None => Ok(news.await),
        };
        let Ok(next) = next else {
            let seconds = config.global_timeout as f64 / 1000.0;
            console.error_line(format_args!("  ! The run took longer than its {seconds} s, and was stopped"));
            for (worker, assignment) in &busy {
                if let Some(result) = assignment.interrupted(console.of(*worker).take()) {
                    let tried = Tried { result, place: crew.place(*worker), began: assignment.began };
                    if let Some(test) = assignment.test(tried.result.index, &known) {
                        console.happened(|| tried.event(test, assignment.attempt(tried.result.index), true));
                    }
                    report.record(assignment.group.project, &assignment.group.file, tried, true);
                }
                crew.abort(*worker);
            }
            report.stopped = Some(format!("Timed out waiting {seconds}s for the test suite to run"));
            report.finish(started.elapsed(), false)?;
            return Ok((false, None));
        };
        let (worker, notice) = match next? {
            Ok(next) => next,
            Err(new) => {
                for line in new {
                    lines += 1;
                    let Some(names) = line else {
                        queue.left().schedule.give_no_more();
                        given = None;
                        break;
                    };
                    let find = |name: &String| {
                        named.get(name).copied().ok_or_else(|| Error::Setup(format!("the test \"{name}\" is not here")))
                    };
                    let together: Vec<&Test> = names.iter().map(find).collect::<Result<_>>()?;
                    let Some(first) = together.first() else {
                        queue.left().schedule.abandon_all();
                        continue;
                    };
                    let places: Vec<_> = together.iter().map(|test| test.index).collect();
                    queue.left().schedule.give(first.project, &first.file, &places);
                }
                continue;
            }
        };
        let message = match notice {
            Notice::Message(message) => *message,
            ended @ (Notice::Exited | Notice::Stuck(_)) => {
                let place = crew.place(worker);
                crew.abort(worker);
                starting.remove(&worker);
                idle.retain(|idle| *idle != worker);
                if let Some(mut assignment) = busy.remove(&worker) {
                    let why = if let Notice::Stuck(why) = ended { Some(why) } else { None };
                    let (result, remaining) = assignment.crashed(why, console.of(worker).take());
                    let attempt = assignment.attempt(result.index);
                    assignment.left_out(&remaining, true, &known).for_each(|test| report.leave_out(test));
                    let (again, is_retried) = assignment.again(remaining, true, &known);
                    let tried = Tried { result, place, began: assignment.began };
                    let test = assignment.test(tried.result.index, &known);
                    if let Some(test) = test {
                        console.happened(|| tried.event(test, attempt, !is_retried));
                    }
                    failures += usize::from(!test.is_some_and(Test::is_aside)) + assignment.broken - assignment.aside;
                    report.record(assignment.group.project, &assignment.group.file, tried, !is_retried);
                    let schedule = &mut queue.left().schedule;
                    if !is_retried {
                        schedule.abandon_dependents(assignment.group.project);
                    }
                    schedule.finish(assignment.group.project, again);
                }
                continue;
            }
        };
        match message {
            FromWorker::Ready(_) | FromWorker::Up => {
                starting.remove(&worker);
                idle.push(worker);
            }
            FromWorker::Begin { index } => {
                let runtime = crew.runtime(worker);
                if let Some(assignment) = busy.get_mut(&worker) {
                    assignment.running = Some(index);
                    assignment.has_ended = false;
                    assignment.began = SystemTime::now();
                    // Our own workers say so themselves, before the first step.
                    if runtime != Some(Runtime::Native)
                        && let Some(test) = assignment.test(index, &known)
                    {
                        let attempt = assignment.attempt(index);
                        console.of(worker).began(&test.id, attempt, false, crew.place(worker).1);
                    }
                }
            }
            FromWorker::StepBegan(StepBegan { index, .. })
            | FromWorker::StepEnded(StepEnded { index, .. })
            | FromWorker::Screen(Screen { index, .. }) => {
                let test = busy.get(&worker).and_then(|assignment| assignment.test(index, &known));
                let event = test.and_then(|test| event::meanwhile(&test.id, message));
                event.into_iter().for_each(|event| console.happened(|| event));
            }
            FromWorker::End(result) => {
                let Some(assignment) = busy.get_mut(&worker) else { continue };
                assignment.ended.insert(result.index);
                if options.live.is_some() && result.kept {
                    console.line("  Started from the beginning.");
                    console.line(live(&result, &config.root));
                    continue;
                }
                assignment.has_ended = true;
                let goes_on = formats::goes_on(&assignment.group.file);
                let attempt = assignment.attempt(result.index);
                if goes_on {
                    assignment.failed = None;
                }
                if goes_on || result.tries_again {
                    *assignment.tries.entry(result.index).or_default() += 1;
                }
                if result.status == Status::Failed && !result.is_final && !result.tries_again {
                    assignment.failed = Some(Turn { index: result.index, attempt });
                }
                let allowed = known
                    .get(&(assignment.group.project, assignment.group.file.as_path(), result.index))
                    .map_or(0, |test| test.retries);
                let is_over = !result.tries_again && assignment.failed.is_none_or(|turn| turn.attempt >= allowed);
                if goes_on && is_over && result.status == Status::Failed {
                    assignment.broken += 1;
                    assignment.aside += usize::from(assignment.test(result.index, &known).is_some_and(Test::is_aside));
                }
                let mut result = *result;
                // Our own workers have told what happened. The others say it now.
                let is_told = crew.runtime(worker) == Some(Runtime::Native);
                let test = assignment.test(result.index, &known).filter(|_| console.is_followed() && !is_told);
                let missed = test.map(|test| event::afterwards(&test.id, &mut result)).unwrap_or_default();
                missed.into_iter().for_each(|event| console.happened(|| event));
                let tried = Tried { result, place: crew.place(worker), began: assignment.began };
                if let Some(test) = assignment.test(tried.result.index, &known) {
                    console.happened(|| tried.event(test, attempt, is_over));
                }
                report.record(assignment.group.project, &assignment.group.file, tried, is_over);
            }
            FromWorker::Done { remaining, failed, kept: is_kept } => {
                let Some(assignment) = busy.remove(&worker) else { continue };
                for test in assignment.lost(&remaining, &known) {
                    console.error_line(format_args!("  ! {} ended without a result", report.title(test)));
                }
                assignment.left_out(&remaining, failed, &known).for_each(|test| report.leave_out(test));
                let is_aside = assignment.failed.and_then(|turn| assignment.test(turn.index, &known)).is_some_and(Test::is_aside);
                let (again, is_retried) = assignment.again(remaining, failed, &known);
                // Those of a file that goes on are counted already.
                let (broken, aside) = if formats::goes_on(&assignment.group.file) {
                    (assignment.broken, assignment.aside)
                } else {
                    (usize::from(failed && !is_retried), usize::from(failed && !is_retried && is_aside))
                };
                let schedule = &mut queue.left().schedule;
                if broken > 0 {
                    failures += broken - aside;
                    schedule.abandon_dependents(assignment.group.project);
                }
                schedule.finish(assignment.group.project, again);
                if limit > 0 && failures >= limit {
                    schedule.abandon_all();
                }
                if is_kept {
                    kept = Some(worker);
                } else if !failed {
                    idle.push(worker);
                } else {
                    crew.send(worker, ToWorker::Stop {});
                }
            }
            FromWorker::GoesOn(group) => {
                let Some(assignment) = busy.insert(worker, Assignment::new(group)) else { continue };
                for test in assignment.lost(&[], &known) {
                    console.error_line(format_args!("  ! {} ended without a result", report.title(test)));
                }
            }
            FromWorker::Broken(failure) => return Err(Error::Setup(describe(&failure, &config.root))),
            FromWorker::Untranslatable { reasons } => {
                let Some(assignment) = busy.remove(&worker) else { return Err(Error::Setup(reasons.join("\n"))) };
                explain(
                    "Node goes on with a test file, as EveryTest cannot translate it yet:",
                    &reasons,
                    &crew.launcher.directory,
                    &console,
                );
                let mut left = queue.left();
                left.for_node.insert(assignment.group.file.clone());
                left.schedule.finish(assignment.group.project, Some(assignment.rest(&known)));
                crew.send(worker, ToWorker::Stop {});
            }
            FromWorker::Call(_)
            | FromWorker::Pause { .. }
            | FromWorker::Secrets(_)
            | FromWorker::Doing(_)
            | FromWorker::NotCleanedUp { .. }
            | FromWorker::Collected(_)
            | FromWorker::GlobalDone { .. }
            | FromWorker::CarriedOn(_) => {}
        }
    }
    if options.live.is_some() && kept.is_some() {
        return Ok((true, kept));
    }
    for server in &mut crew.servers {
        if let Some(complaint) = server.complaint().await {
            console.error_line(format_args!("  ! {complaint}"));
        }
    }
    let passed = report.finish(started.elapsed(), config.fail_on_flaky_tests)?;
    // One of several machines knows nothing of the tests that others run, and says how each of its own went.
    Ok((passed || options.part.is_some(), kept))
}

/// The tests by where they are.
type Known<'a> = HashMap<(usize, &'a Path, TestIndex), &'a Test>;

/// Ends a queue once nobody looks after the run any more.
struct Ending<'q>(&'q Queue);

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// What a worker is doing.
struct Assignment {
    group: Group,
    running: Option<TestIndex>,
    /// Whether the result of that test is known.
    has_ended: bool,
    began: SystemTime,
    failed: Option<Turn>,
    ended: HashSet<TestIndex>,
    /// How often each test of a file that goes on ended here.
    tries: HashMap<TestIndex, u32>,
    /// How many of them failed for good.
    broken: usize,
    /// How many of those are set aside.
    aside: usize,
}

impl Assignment {
    fn new(group: Group) -> Self {
        Self {
            group,
            running: None,
            has_ended: false,
            began: SystemTime::now(),
            failed: None,
            ended: HashSet::new(),
            tries: HashMap::new(),
            broken: 0,
            aside: 0,
        }
    }

    fn test<'k>(&self, index: TestIndex, known: &'k Known) -> Option<&'k Test> {
        known.get(&(self.group.project, self.group.file.as_path(), index)).copied()
    }

    /// The tests that the worker says are over, without having said how they went.
    fn lost<'k>(&self, remaining: &[Turn], known: &'k Known) -> impl Iterator<Item = &'k Test> {
        let is_open = |turn: &&Turn| !self.ended.contains(&turn.index) && !remaining.iter().any(|left| left.index == turn.index);
        let find = |turn: &Turn| known.get(&(self.group.project, self.group.file.as_path(), turn.index)).copied();
        self.group.tests.iter().filter(is_open).filter_map(find)
    }

    /// The tests after a failed one that build on it, and so do not run this time.
    fn left_out<'k>(&self, remaining: &[Turn], failed: bool, known: &'k Known) -> impl Iterator<Item = &'k Test> {
        let find = |index| known.get(&(self.group.project, self.group.file.as_path(), index)).copied();
        let failed = self.failed.filter(|_| failed).and_then(|turn| find(turn.index)?.serial.as_ref());
        remaining
            .iter()
            .filter_map(move |turn| find(turn.index))
            .filter(move |test| failed.is_some() && test.serial.as_ref() == failed)
    }

    /// What still has to run after this ended, and whether the test that failed is a part of that.
    fn again(&self, mut remaining: Vec<Turn>, failed: bool, known: &Known) -> (Option<Group>, bool) {
        let group = &self.group;
        let find = |index| known.get(&(group.project, group.file.as_path(), index)).copied();
        let mut is_retried = false;
        if let Some((turn, test)) = self.failed.filter(|_| failed).and_then(|turn| Some((turn, find(turn.index)?))) {
            let is_together = |other: &Test| other.serial.is_some() && other.serial == test.serial;
            // Those after it build on it, so for them it is everything or nothing.
            remaining.retain(|turn| !find(turn.index).is_some_and(is_together));
            is_retried = turn.attempt < test.retries;
            if is_retried {
                let same_file = known.values().filter(|other| other.project == test.project && other.file == test.file);
                let mut again: Vec<_> = same_file.filter(|other| other.index == test.index || is_together(other)).collect();
                again.sort_by_key(|test| test.index);
                remaining.extend(again.iter().map(|test| Turn { index: test.index, attempt: turn.attempt + 1 }));
            }
        }
        ((!remaining.is_empty()).then(|| Group { tests: remaining, ..group.clone() }), is_retried)
    }

    /// The result of the test that took its worker down, and the tests it kept from running.
    fn crashed(&mut self, why: Option<String>, said: Vec<Output>) -> (TestResult, Vec<Turn>) {
        let turn = self.running.and_then(|index| self.turn(index)).unwrap_or(self.group.tests[0]);
        let index = turn.index;
        self.failed = Some(Turn { index, attempt: self.attempt(index) });
        let message = why.unwrap_or_else(|| "the worker process stopped while this test was running".to_owned());
        let failure = crate::worker::Failure { message, location: None, snippet: None };
        let result = TestResult { errors: vec![failure], ..untold(index, Status::Failed, said) };
        let remaining = self.group.tests.iter().copied().skip_while(|other| *other != turn).skip(1).collect();
        (result, remaining)
    }

    /// The result of the test that was running when the run had to end.
    fn interrupted(&self, said: Vec<Output>) -> Option<TestResult> {
        let index = self.running.filter(|_| !self.has_ended)?;
        let duration = self.began.elapsed().unwrap_or_default().as_secs_f64() * 1000.0;
        Some(TestResult { duration, ..untold(index, Status::Interrupted, said) })
    }

    /// The tests still to run when the worker turns out to be the wrong one.
    fn rest(&self, known: &Known) -> Group {
        let block = |turn: &Turn| {
            known.get(&(self.group.project, self.group.file.as_path(), turn.index)).and_then(|test| test.serial.clone())
        };
        let tests = &self.group.tests;
        let reached = tests.iter().position(|turn| Some(turn.index) == self.running).unwrap_or(0);
        let serial = tests.get(reached).and_then(block);
        let first = tests.iter().position(|turn| serial.is_some() && block(turn) == serial).unwrap_or(reached);
        Group { tests: tests[first..].to_vec(), ..self.group.clone() }
    }

    /// How often a test failed before.
    fn attempt(&self, index: TestIndex) -> u32 {
        self.turn(index).map_or(0, |turn| turn.attempt) + self.tries.get(&index).copied().unwrap_or(0)
    }

    fn turn(&self, index: TestIndex) -> Option<Turn> {
        self.group.tests.iter().copied().find(|turn| turn.index == index)
    }
}

/// A result that the worker could not tell.
fn untold(index: TestIndex, status: Status, said: Vec<Output>) -> TestResult {
    TestResult {
        index,
        status,
        duration: 0.0,
        errors: Vec::new(),
        steps: Vec::new(),
        phases: Vec::new(),
        page_errors: Vec::new(),
        page: None,
        views: Vec::new(),
        annotations: Vec::new(),
        attachments: Vec::new(),
        video_starts: Vec::new(),
        said,
        timeout: None,
        expected: "passed".to_owned(),
        is_final: false,
        tries_again: false,
        is_told: false,
        kept: false,
    }
}

/// The worker processes: those of the current run, and unused ones waiting for the next.
struct Crew {
    launcher: Launcher,
    notices: mpsc::UnboundedReceiver<(WorkerId, Notice)>,
    /// They run Node.
    waiting: VecDeque<(WorkerId, Worker)>,
    workers: HashMap<WorkerId, Hired>,
    next: WorkerId,
    run: Option<Run>,
    /// What the current or kept run started.
    servers: Vec<Running>,
    /// The machines that the next run is shared between.
    machines: Option<Machines>,
    services: Vec<Served>,
    /// When what is not a test has to be done, and the limit that says so.
    until: Option<(Instant, Duration)>,
    /// How long anything may take that has no limit of its own.
    longest: Option<Duration>,
}

struct Hired {
    worker: Worker,
    runtime: Runtime,
    /// `None` for a worker that runs no tests.
    parallel_index: Option<usize>,
    /// Never repeated within a run.
    index: usize,
}

/// What a worker does right now.
pub struct Busy {
    what: String,
    since: Instant,
    /// Once it has to be done.
    until: Option<Instant>,
    is_told: bool,
}

#[derive(Debug, PartialEq)]
pub enum Late {
    Stuck(String),
    Long(String),
}

impl Busy {
    /// Whoever sets no limit wants none, and then there is nothing to say.
    pub fn of(doing: &Doing) -> Option<Self> {
        (!doing.what.is_empty()).then(|| Self::new(doing))
    }

    fn new(Doing { what, left }: &Doing) -> Self {
        let since = Instant::now();
        Self { what: what.clone(), since, until: left.map(|left| since + Duration::from_millis(left)), is_told: false }
    }

    pub fn without_limit(what: &str) -> Self {
        Self::new(&Doing { what: what.to_owned(), left: None })
    }

    /// What there is to say about the time it takes, once.
    pub fn late(&mut self, longest: Option<Duration>) -> Option<Late> {
        /// Workers end what is late themselves, unless its code never waits.
        const NOTICES_WITHIN: Duration = Duration::from_secs(5);
        const LONG: Duration = Duration::from_secs(30);
        let what = &self.what;
        match self.until {
            Some(until) if until.elapsed() >= NOTICES_WITHIN => {
                let late = NOTICES_WITHIN.as_secs();
                Some(Late::Stuck(format!(
                    "{what}, and {late} s later its code still did not wait for anything: is it an endless loop?"
                )))
            }
            None if longest.is_some_and(|longest| self.since.elapsed() >= longest) => {
                let limit = longest.unwrap_or_default().as_secs_f64();
                Some(Late::Stuck(format!("{what} took longer than {limit} s. --stage-timeout sets another limit")))
            }
            None if !self.is_told && self.since.elapsed() >= LONG => {
                self.is_told = true;
                Some(Late::Long(format!("{what} takes longer than {} s", LONG.as_secs())))
            }
            _ => None,
        }
    }
}

/// What every worker of the current run starts from.
struct Run {
    config: Option<PathBuf>,
    overrides: serde_json::Value,
    keep_after: Option<u32>,
    live: Option<PathBuf>,
    debug: bool,
    env: HashMap<String, String>,
    started: usize,
    most_at_once: usize,
    /// What the tests need.
    plugins: Vec<Need>,
    most_in_node: usize,
    /// The config as Node read it, for workers that cannot read it.
    settled: Option<Json>,
    leaves: Vec<PathBuf>,
    /// Whether everything that belongs to no single test could end.
    is_clean: bool,
}

impl Run {
    fn new(options: &Options) -> Self {
        Self {
            config: options.config.clone(),
            overrides: options.overrides.clone(),
            keep_after: options.keep_after,
            live: options.live.clone(),
            debug: options.debug,
            env: options.env.clone(),
            started: 0,
            most_at_once: 0,
            plugins: Vec::new(),
            most_in_node: 0,
            settled: None,
            leaves: Vec::new(),
            is_clean: true,
        }
    }
}

impl Crew {
    fn launch(&mut self, runtime: Runtime) -> Result<(WorkerId, Worker)> {
        let id = self.next;
        self.next += 1;
        let directory = &self.launcher.directory;
        let is_cypress = match &self.run {
            Some(run) => runtime::runs_cypress(directory, run.config.as_deref(), &run.overrides),
            None => runtime::is_cypress(directory, None),
        };
        Ok((id, self.launcher.launch(id, runtime, if is_cypress { "cypress/worker.mjs" } else { "worker.mjs" })?))
    }

    fn launch_node(&mut self) -> Result<()> {
        let launched = self.launch(Runtime::Node)?;
        self.waiting.push_back(launched);
        Ok(())
    }

    fn hire(&mut self, runtime: Runtime) -> Result<WorkerId> {
        let waiting = if runtime == Runtime::Node { self.waiting.pop_front() } else { None };
        let (id, worker) = match waiting {
            Some(waiting) => waiting,
            None => self.launch(runtime)?,
        };
        let Some(run) = &mut self.run else { return Err(Error::Setup("no run needs a worker".into())) };
        let taken: BTreeSet<_> = self.workers.values().filter_map(|hired| hired.parallel_index).collect();
        let parallel_index = (0..).find(|index| !taken.contains(index)).unwrap_or_default();
        let start = Start {
            config: run.config.clone(),
            overrides: run.overrides.clone(),
            keep_after: run.keep_after,
            live: run.live.clone(),
            debug: run.debug,
            env: run.env.clone(),
            worker_index: run.started,
            parallel_index,
            settled: run.settled.clone().filter(|_| runtime == Runtime::Native),
        };
        *worker.work.lock().unwrap() = Some(Busy::without_limit("Loading the config"));
        let _ = worker.outbox.send(ToWorker::Start(start));
        run.started += 1;
        self.workers.insert(id, Hired { worker, runtime, parallel_index: Some(parallel_index), index: run.started });
        run.most_at_once = run.most_at_once.max(self.workers.len());
        run.most_in_node = run.most_in_node.max(self.workers.values().filter(|hired| hired.runtime == Runtime::Node).count());
        Ok(id)
    }

    fn runtime(&self, worker: WorkerId) -> Option<Runtime> {
        self.workers.get(&worker).map(|hired| hired.runtime)
    }

    /// A worker's index and its parallel index.
    fn place(&self, worker: WorkerId) -> (usize, usize) {
        self.workers.get(&worker).map_or((0, 0), |hired| (hired.index, hired.parallel_index.unwrap_or(0)))
    }

    /// How many workers run tests, or are about to, or have just stopped.
    fn testing(&self) -> usize {
        self.workers.values().filter(|hired| hired.parallel_index.is_some()).count()
    }

    /// Ends a worker without waiting for its test.
    fn abort(&mut self, worker: WorkerId) {
        self.send(worker, ToWorker::Abort {});
        self.workers.remove(&worker);
    }

    async fn dismiss(&mut self, worker: WorkerId) {
        self.leave(&[worker]).await;
    }

    /// Lets workers clean up, and waits until they are gone.
    async fn leave(&mut self, workers: &[WorkerId]) {
        workers.iter().for_each(|worker| self.send(*worker, ToWorker::Stop {}));
        let mut leaving = JoinSet::new();
        while workers.iter().any(|worker| self.workers.contains_key(worker)) {
            match self.next().await {
                Ok((worker, Notice::Exited)) => {
                    leaving.extend(self.workers.remove(&worker).map(|hired| hired.worker.gone()));
                }
                Ok((worker, Notice::Stuck(why))) => {
                    self.launcher.console.error_line(format_args!("  ! {why}"));
                    self.abort(worker);
                }
                Ok((_, Notice::Message(_))) => {}
                Err(_) => workers.iter().for_each(|worker| drop(self.workers.remove(worker))),
            }
        }
        leaving.join_all().await;
    }

    /// The config, or why a worker cannot read it.
    async fn ready(&mut self, worker: WorkerId) -> Result<std::result::Result<Config, Vec<String>>> {
        self.expect(worker, |message| match message {
            FromWorker::Ready(config) => Some(Ok(*config)),
            FromWorker::Untranslatable { reasons } => Some(Err(reasons)),
            _ => None,
        })
        .await
    }

    async fn collect(&mut self, worker: WorkerId, wanted: Wanted) -> Result<Collected> {
        let Wanted { projects, filters, grep, grep_invert, only_listed, not_listed, kept_back } = wanted;
        self.send(worker, ToWorker::Collect { projects, filters, grep, grep_invert, only_listed, not_listed, kept_back });
        self.expect(worker, |message| if let FromWorker::Collected(collected) = message { Some(collected) } else { None }).await
    }

    /// Runs the global setup and answers which worker did. It runs no tests, and does the teardown as well, which
    /// may use what setup left in memory.
    async fn set_up(&mut self, idle: &mut Vec<WorkerId>) -> Result<WorkerId> {
        let mut worker = match idle.pop() {
            Some(worker) => worker,
            None => self.hire(Runtime::Native)?,
        };
        if let Err(reasons) = self.global(worker, Stage::Setup).await? {
            let console = self.launcher.console.clone();
            explain(
                "Node runs the global setup, as EveryTest cannot translate it yet:",
                &reasons,
                &self.launcher.directory,
                &console,
            );
            idle.push(worker);
            let in_node = idle.iter().position(|worker| self.runtime(*worker) == Some(Runtime::Node));
            worker = match in_node {
                Some(at) => idle.remove(at),
                None => {
                    let worker = self.hire(Runtime::Node)?;
                    self.ready(worker).await?.map_err(|reasons| Error::Setup(reasons.join("\n")))?;
                    worker
                }
            };
            self.global(worker, Stage::Setup).await?.map_err(|reasons| Error::Setup(reasons.join("\n")))?;
        }
        if let Some(hired) = self.workers.get_mut(&worker) {
            hired.parallel_index = None;
        }
        // The others were there before it, and know nothing of the environment it left.
        for worker in idle.drain(..) {
            self.dismiss(worker).await;
        }
        Ok(worker)
    }

    fn send(&self, worker: WorkerId, message: ToWorker) {
        if let Some(hired) = self.workers.get(&worker) {
            // A worker that is gone announces itself as exited.
            let _ = hired.worker.outbox.send(message);
        }
    }

    async fn next(&mut self) -> Result<(WorkerId, Notice)> {
        let check = std::time::Duration::from_secs(1);
        loop {
            if let Some((worker, why)) = self.stuck() {
                return Ok((worker, Notice::Stuck(why)));
            }
            match tokio::time::timeout(check, self.notices.recv()).await {
                Ok(Some((id, notice))) if let Some(hired) = self.workers.get_mut(&id) => match &notice {
                    Notice::Message(message) if let FromWorker::Doing(doing) = &**message => {
                        *hired.worker.work.lock().unwrap() = Busy::of(doing);
                    }
                    Notice::Message(message) if let FromWorker::NotCleanedUp { why } = &**message => {
                        self.launcher.console.error_line(format_args!("  ! {why}"));
                        self.run.iter_mut().for_each(|run| run.is_clean = false);
                    }
                    _ => {
                        // A worker of our own has said so itself, and may do something else by now.
                        if hired.runtime != Runtime::Native {
                            *hired.worker.work.lock().unwrap() = None;
                        }
                        return Ok((id, notice));
                    }
                },
                // One that was never used, or belonged to an earlier run.
                Ok(Some((id, _))) => self.waiting.retain(|(waiting, _)| *waiting != id),
                Ok(None) => return Err(Error::Setup("every worker is gone".into())),
                // One that dies before connecting would otherwise be waited for forever.
                Err(_) if self.workers.values_mut().any(|hired| hired.worker.has_exited()) => {
                    return Err(Error::Setup(node::complaint(&self.launcher.node)));
                }
                Err(_) => {}
            }
        }
    }

    /// A worker that did not even notice that its time is up. Says as well what takes long and has no limit.
    fn stuck(&mut self) -> Option<(WorkerId, String)> {
        for (worker, hired) in &mut self.workers {
            let late = hired.worker.work.lock().unwrap().as_mut().and_then(|doing| doing.late(self.longest));
            match late {
                Some(Late::Stuck(why)) => return Some((*worker, why)),
                Some(Late::Long(what)) => self.launcher.console.error_line(format_args!("  ! {what}")),
                None => {}
            }
        }
        None
    }

    /// Waits for one kind of message from a worker, while no other has anything to say.
    async fn expect<T>(&mut self, worker: WorkerId, pick: impl Fn(FromWorker) -> Option<T>) -> Result<T> {
        loop {
            let next = match self.until {
                None => self.next().await,
                Some((until, limit)) => match timeout_at(until.into(), self.next()).await {
                    Ok(next) => next,
                    Err(_) => {
                        let doing = self.workers.get_mut(&worker).and_then(|hired| hired.worker.work.lock().unwrap().take());
                        // It would not hear that it should stop.
                        self.abort(worker);
                        let doing = doing.map(|doing| format!(": {} did not end", doing.what)).unwrap_or_default();
                        let limit = limit.as_secs_f64();
                        return Err(Error::Setup(format!("the run took longer than its globalTimeout of {limit} s{doing}")));
                    }
                },
            };
            match next? {
                (from, Notice::Exited) => {
                    self.workers.remove(&from);
                    if from == worker {
                        return Err(Error::Setup("the worker stopped unexpectedly".into()));
                    }
                }
                (from, Notice::Stuck(why)) => {
                    self.abort(from);
                    if from == worker {
                        return Err(Error::Setup(why));
                    }
                }
                (from, Notice::Message(message)) => {
                    if let FromWorker::Broken(failure) = &*message {
                        return Err(Error::Setup(describe(failure, &self.launcher.directory)));
                    }
                    if let Some(found) = pick(*message).filter(|_| from == worker) {
                        return Ok(found);
                    }
                }
            }
        }
    }

    /// Runs the global setup or teardown; what it sets in the environment is there for later workers.
    async fn global(&mut self, worker: WorkerId, stage: Stage) -> Result<std::result::Result<(), Vec<String>>> {
        let (what, is_last) = if let Stage::Setup = stage { ("The global setup", false) } else { ("The global teardown", true) };
        if let Some((until, limit)) = self.until.as_mut().filter(|_| is_last) {
            // It follows a run that may have used all of it.
            *until = Instant::now() + *limit;
        }
        if let Some(hired) = self.workers.get_mut(&worker) {
            *hired.worker.work.lock().unwrap() = Some(Busy::without_limit(what));
        }
        self.send(worker, ToWorker::Global { stage });
        let done = self.expect(worker, |message| match message {
            FromWorker::GlobalDone { env } => Some(Ok(env)),
            FromWorker::Untranslatable { reasons } => Some(Err(reasons)),
            _ => None,
        });
        let env = match done.await? {
            Ok(env) => env,
            Err(reasons) => return Ok(Err(reasons)),
        };
        if let Some(run) = &mut self.run {
            self.launcher.console.mask().read_env(&env);
            run.env = env;
        }
        Ok(Ok(()))
    }

    /// Ends a kept run the way it would have ended otherwise.
    async fn let_go(&mut self, kept: Kept) {
        self.leave(&[kept.worker]).await;
        if let Some(global) = kept.global
            && let Err(error) = self.global(global, Stage::Teardown).await
        {
            self.launcher.console.error_line(format_args!("  ! {error}"));
        }
        if let Err(error) = formats::tear_down(&kept.formats).await {
            self.launcher.console.error_line(format_args!("  ! {error}"));
        }
        self.stop().await;
    }

    /// Answers whether what the servers print gives the tests the same variables as before.
    async fn restart_servers(&mut self, color: bool) -> Result<bool> {
        let console = &self.launcher.console;
        let before = self.told();
        let restarting: JoinSet<_> = self.servers.drain(..).map(|server| server.restart(console.clone(), color)).collect();
        for restarted in restarting.join_all().await {
            self.servers.extend(restarted?);
        }
        Ok(self.told() == before)
    }

    /// The variables that what the servers printed gives to the tests.
    fn told(&self) -> HashMap<String, String> {
        self.servers.iter().flat_map(|server| server.told.clone()).collect()
    }

    /// Stops the workers, then the servers. The next run may need their ports at once.
    async fn stop(&mut self) {
        self.leave(&self.workers.keys().copied().collect::<Vec<_>>()).await;
        let stopping: JoinSet<()> = self.servers.drain(..).map(Running::stop).collect();
        stopping.join_all().await;
        let stopping: JoinSet<()> = self.services.drain(..).map(Served::stop).collect();
        stopping.join_all().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_filters() {
        assert_eq!(Filter::from("tests/a.spec.ts:12"), Filter { file: "tests/a.spec.ts".into(), line: Some(12) });
        assert_eq!(Filter::from("login"), Filter { file: "login".into(), line: None });
    }

    #[test]
    fn finds_files_by_a_part_of_their_path() {
        let file = Path::new("shop").join("tests").join("a.spec.ts");
        for part in ["tests/a.spec.ts", "shop/tests", "A\\.spec"] {
            assert!(Filter::from(part).matches(&file.to_string_lossy()), "{part}");
        }
        #[cfg(windows)]
        assert!(Filter::from(r"C:\shop\tests/a.spec.ts:3").matches(r"C:\shop\tests\a.spec.ts"));
        assert!(!Filter::from("tests/b.spec.ts").matches(&file.to_string_lossy()));
    }

    #[test]
    fn counts_workers() {
        assert_eq!(worker_count(Some("3")).unwrap(), 3);
        assert!(worker_count(Some("1%")).unwrap() >= 1);
        assert!(worker_count(Some("many")).is_err());
    }

    #[test]
    fn says_once_what_takes_long_without_a_limit() {
        let mut loading = Busy::without_limit("Loading a.spec.ts");
        assert_eq!(loading.late(Some(STAGE_TIMEOUT)), None);
        loading.since -= Duration::from_secs(30);
        assert_eq!(loading.late(Some(STAGE_TIMEOUT)), Some(Late::Long("Loading a.spec.ts takes longer than 30 s".into())));
        assert_eq!(loading.late(Some(STAGE_TIMEOUT)), None);
        loading.since -= STAGE_TIMEOUT;
        assert_eq!(loading.late(None), None);
        assert!(matches!(loading.late(Some(STAGE_TIMEOUT)), Some(Late::Stuck(why)) if why.contains("took longer than 1800 s")));
    }

    #[test]
    fn a_worker_has_time_to_notice_its_limit() {
        let mut test = Busy::new(&Doing { what: "Test timeout of 1000ms exceeded".into(), left: Some(1000) });
        test.until = test.until.map(|until| until - Duration::from_secs(5));
        assert_eq!(test.late(None), None);
        test.until = test.until.map(|until| until - Duration::from_secs(1));
        assert!(
            matches!(test.late(None), Some(Late::Stuck(why)) if why.starts_with("Test timeout of 1000ms exceeded, and 5 s later"))
        );
    }

    fn turn(index: TestIndex, attempt: u32) -> Turn {
        Turn { index, attempt }
    }

    fn tests(serial: &[Option<&str>], retries: u32) -> Vec<Test> {
        let test = |(index, serial): (usize, &Option<&str>)| Test {
            project: 0,
            file: "a".into(),
            index,
            group: "a".into(),
            serial: serial.map(ToOwned::to_owned),
            retries,
            ..Test::default()
        };
        serial.iter().enumerate().map(test).collect()
    }

    fn known(tests: &[Test]) -> Known<'_> {
        tests.iter().map(|test| ((0, test.file.as_path(), test.index), test)).collect()
    }

    fn assignment(tests: &[Test], failed: usize) -> Assignment {
        let tests = tests.iter().map(|test| turn(test.index, 0)).collect();
        Assignment {
            group: Group { project: 0, file: "a".into(), tests },
            running: None,
            has_ended: false,
            began: SystemTime::now(),
            failed: Some(turn(failed, 0)),
            ended: HashSet::new(),
            tries: HashMap::new(),
            broken: 0,
            aside: 0,
        }
    }

    #[test]
    fn names_the_tests_without_a_result() {
        let tests = tests(&[None; 4], 0);
        let assignment = Assignment { ended: HashSet::from([0, 2]), ..assignment(&tests, 2) };
        let lost: Vec<_> = assignment.lost(&[turn(3, 0)], &known(&tests)).map(|test| test.index).collect();
        assert_eq!(lost, [1]);
    }

    #[test]
    fn retries_the_failed_test_after_the_rest() {
        let tests = tests(&[None; 3], 1);
        let (again, is_retried) = assignment(&tests, 1).again(vec![turn(2, 0)], true, &known(&tests));
        assert_eq!((again.unwrap().tests, is_retried), (vec![turn(2, 0), turn(1, 1)], true));
    }

    #[test]
    fn restarts_a_serial_block_as_a_whole() {
        let blocks = [None, Some("block"), Some("block"), Some("block"), None];
        let rest = || vec![turn(3, 0), turn(4, 0)];
        let retried = tests(&blocks, 1);
        let (again, _) = assignment(&retried, 2).again(rest(), true, &known(&retried));
        assert_eq!(again.unwrap().tests, [turn(4, 0), turn(1, 1), turn(2, 1), turn(3, 1)]);
        let given_up = tests(&blocks, 0);
        let (again, is_retried) = assignment(&given_up, 2).again(rest(), true, &known(&given_up));
        assert_eq!((again.unwrap().tests, is_retried), (vec![turn(4, 0)], false));
    }

    #[test]
    fn hands_over_what_is_left() {
        let tests = tests(&[None, Some("block"), Some("block")], 0);
        let first = |running| Assignment { running, ..assignment(&tests, 0) }.rest(&known(&tests)).tests[0].index;
        assert_eq!([None, Some(0), Some(1), Some(2)].map(first), [0, 0, 1, 1]);
    }
}
