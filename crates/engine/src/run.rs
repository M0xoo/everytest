//! One run, from reading the config to the last report line.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    thread::available_parallelism,
    time::Instant,
};

use everytest_protocol::Forecast;
use serde::{Deserialize, Serialize};
use tokio::{sync::mpsc, task::JoinSet};

use crate::{
    Error, Result,
    output::{Console, Output},
    report::{Report, describe, load_error},
    schedule::{Group, Schedule},
    web_server::{Running, WebServer},
    worker::{
        CarriedOn, Collected, Config, FromWorker, Launcher, Notice, Project, Runtime, Stage, Start, Status, Test, TestResult, ToWorker,
        Worker, WorkerId,
    },
};

const SUPPORTED_BROWSER: &str = "chromium";

/// A part of a path, and optionally one line in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filter {
    pub file: String,
    pub line: Option<u32>,
}

impl From<&str> for Filter {
    fn from(text: &str) -> Self {
        match text.rsplit_once(':').and_then(|(file, line)| Some((file, line.parse().ok()?))) {
            Some((file, line)) => Self { file: file.to_owned(), line: Some(line) },
            None => Self { file: text.to_owned(), line: None },
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Options {
    pub config: Option<PathBuf>,
    pub filters: Vec<Filter>,
    pub grep: Option<String>,
    pub grep_invert: Option<String>,
    pub projects: Vec<String>,
    /// A count, or a share of the processors such as `50%`.
    pub workers: Option<String>,
    pub retries: Option<u32>,
    pub max_failures: Option<usize>,
    pub list: bool,
    /// Replaces the `isolate` option of every project.
    pub isolate: Option<bool>,
    /// Keeps a single test that fails after this many milliseconds, so that the next run can carry on from there.
    pub keep_after: Option<u32>,
    /// The environment tests see.
    pub env: HashMap<String, String>,
    pub color: bool,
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
    servers: Vec<Option<Running>>,
}

/// Variables that differ from one command to the next without meaning anything to a test.
const PASSING_VARIABLES: &[&str] = &["_", "COLUMNS", "LINES", "OLDPWD", "SHLVL"];

impl Kept {
    /// Whether `options` ask for the same run again.
    fn is_for(&self, options: &Options) -> bool {
        let essence = |options: &Options| {
            let mut options = Options { color: false, ..options.clone() };
            options.env.retain(|name, _| !PASSING_VARIABLES.contains(&name.as_str()));
            options
        };
        essence(&self.options) == essence(options)
    }
}

enum Outcome {
    Finished(bool),
    Kept(Box<Kept>),
}

impl Engine {
    pub fn new(directory: PathBuf) -> Result<Self> {
        let (inbox, notices) = mpsc::unbounded_channel();
        let launcher = Launcher {
            directory,
            plugins: Arc::default(),
            inbox,
            console: Console::default(),
        };
        Ok(Self {
            crew: Crew { launcher, notices, waiting: VecDeque::new(), workers: HashMap::new(), next: 0, run: None, runtime: Runtime::default() },
            kept: None,
        })
    }

    /// Gets ready for a run with this many workers before anyone asks for it.
    pub fn prepare(&mut self, workers: usize) -> Result<()> {
        self.crew.launcher.plugins.prepare(SUPPORTED_BROWSER, Forecast { sessions: workers, at_once: workers });
        // Our own workers are there at once; only those in Node are worth starting early.
        while self.crew.runtime == Runtime::Node && self.crew.waiting.len() < workers {
            self.crew.launch()?;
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
        self.crew.launcher.plugins.drop_outdated();
        if let Some(kept) = self.kept.take() {
            if kept.is_for(&options) && carry_on(&mut self.crew, &kept, &options).await? {
                self.kept = Some(kept);
                console.connect(None);
                return Ok(false);
            }
            self.crew.let_go(kept).await;
        }
        self.crew.run = Some(Run {
            config: options.config.clone(),
            isolate: options.isolate,
            keep_after: options.keep_after,
            env: options.env.clone(),
            started: 0,
            most_at_once: 0,
        });
        let passed = match run(&mut self.crew, options).await {
            Ok(Outcome::Kept(kept)) => {
                self.kept = Some(*kept);
                Ok(false)
            }
            Ok(Outcome::Finished(passed)) => {
                self.crew.stop().await;
                Ok(passed)
            }
            Err(error) => {
                self.crew.stop().await;
                Err(error)
            }
        };
        console.connect(None);
        passed
    }

    /// Lets a kept test clean up after itself.
    pub async fn let_go(&mut self) {
        if let Some(kept) = self.kept.take() {
            self.crew.let_go(kept).await;
        }
    }
}

/// Runs a kept test on from where it stopped, and answers whether it stopped again, further on.
async fn carry_on(crew: &mut Crew, kept: &Kept, options: &Options) -> Result<bool> {
    let started = Instant::now();
    let console = crew.launcher.console.clone();
    crew.send(kept.worker, ToWorker::CarryOn {});
    let attempt = crew.expect(|message| if let FromWorker::CarriedOn(attempt) = message { Some(attempt) } else { None }).await;
    let problem = match attempt {
        Ok(CarriedOn { result: Some(result), saved, .. }) => {
            console.line(format_args!("  Carried on from where the test stopped, which saved {:.1}s:", saved / 1000.0));
            let (goes_on, passed) = (result.kept, result.status == Status::Passed);
            let tests = std::slice::from_ref(&kept.test);
            let mut report = Report::new(&kept.config.root, &kept.config.projects, tests, &console, options.color);
            report.record(kept.test.project, &kept.test.file, result);
            if passed {
                console.line("  It passes from there on. To be sure, once more from the start:");
                return Ok(false);
            }
            report.finish(started.elapsed())?;
            if goes_on {
                return Ok(true);
            }
            "it cannot be carried on again".to_owned()
        }
        Ok(CarriedOn { problem, .. }) => problem.unwrap_or_default(),
        Err(error) => error.to_string(),
    };
    console.line(format_args!("  Starting over: {problem}."));
    Ok(false)
}

/// A run that knows its config and its tests.
struct Opened {
    first: WorkerId,
    config: Config,
    servers: JoinSet<Result<Option<Running>>>,
    collected: Collected,
}

/// Reads the config and finds the tests, or answers why this runtime cannot run them.
async fn open(crew: &mut Crew, runtime: Runtime, options: &Options) -> Result<std::result::Result<Opened, Vec<String>>> {
    if crew.runtime != runtime {
        crew.runtime = runtime;
        for (_, unused) in crew.waiting.drain(..) {
            unused.stop().await;
        }
    }
    if let Some(run) = &mut crew.run {
        run.started = 0;
    }
    let first = crew.hire()?;
    let ready = crew.expect(|message| match message {
        FromWorker::Ready(config) => Some(Ok(config)),
        FromWorker::Untranslatable { reasons } => Some(Err(reasons)),
        _ => None,
    });
    let config = match ready.await? {
        Ok(config) => config,
        Err(reasons) => return Ok(Err(reasons)),
    };
    // Servers take the longest to start, so they start while the tests are being collected. Our own runtime
    // collects at once, and may yet find that it cannot run them.
    let start = |servers| if options.list { JoinSet::new() } else { start_servers(servers) };
    let early = (runtime == Runtime::Node).then(|| start(&config.web_servers));
    let (filters, grep, grep_invert) = (options.filters.clone(), options.grep.clone(), options.grep_invert.clone());
    crew.send(first, ToWorker::Collect { filters, grep, grep_invert });
    let collected = crew.expect(|message| match message {
        FromWorker::Collected(collected) => Some(Ok(collected)),
        FromWorker::Untranslatable { reasons } => Some(Err(reasons)),
        _ => None,
    });
    let collected = match collected.await? {
        Ok(collected) => collected,
        Err(reasons) => return Ok(Err(reasons)),
    };
    let servers = early.unwrap_or_else(|| start(&config.web_servers));
    Ok(Ok(Opened { first, config, servers, collected }))
}

/// Says what could not be translated, so that it can be changed, or added to EveryTest.
fn explain(reasons: &[String], directory: &Path, console: &Console) {
    const SHOWN: usize = 5;
    if reasons.is_empty() {
        return;
    }
    console.error_line("  Node runs these tests, as EveryTest cannot translate them yet:");
    let directory = format!("{}/", directory.display());
    for reason in reasons.iter().take(SHOWN) {
        console.error_line(format_args!("    {}", reason.replace(&directory, "")));
    }
    if reasons.len() > SHOWN {
        console.error_line(format_args!("    and {} more", reasons.len() - SHOWN));
    }
}

async fn run(crew: &mut Crew, options: Options) -> Result<Outcome> {
    let started = Instant::now();
    let console = crew.launcher.console.clone();
    let is_node = options.env.get("EVERYTEST_RUNTIME").is_some_and(|runtime| runtime == "node");
    let opened = if is_node { Err(Vec::new()) } else { open(crew, Runtime::Native, &options).await? };
    let Opened { first, config, servers, collected } = match opened {
        Ok(opened) => opened,
        Err(reasons) => {
            explain(&reasons, &crew.launcher.directory, &console);
            crew.stop().await;
            open(crew, Runtime::Node, &options).await?.map_err(|_| Error::Setup("Node cannot run these tests either".into()))?
        }
    };
    let tests = select(collected, &config, &options, &console)?;
    if options.list {
        for test in &tests {
            let file = test.file.strip_prefix(&config.root).unwrap_or(&test.file);
            console.line(format_args!("  {}:{} › {}", file.display(), test.line, test.titles.join(" › ")));
        }
        console.line(format_args!("  {} tests", tests.len()));
        return Ok(Outcome::Finished(true));
    }

    let servers: Vec<Option<Running>> = servers.join_all().await.into_iter().collect::<Result<_>>()?;
    let goal = options.keep_after.and_then(|_| only_goal(&tests, &config.projects)).cloned();
    let mut idle = vec![first];
    let global = (config.global_setup || config.global_teardown).then_some(first);
    if global.is_some() {
        // Teardown may use what setup left in memory, so one worker does both and runs no tests.
        idle.clear();
        crew.global(first, Stage::Setup).await?;
        if let Some(hired) = crew.workers.get_mut(&first) {
            hired.parallel_index = None;
        }
    }
    let (passed, kept) = execute(crew, idle, &config, &tests, &options, goal.is_some(), started).await?;
    if let (Some(worker), Some(test)) = (kept, goal) {
        return Ok(Outcome::Kept(Box::new(Kept { options, config, test, worker, global, servers })));
    }
    if global.is_some() {
        crew.global(first, Stage::Teardown).await?;
    }
    Ok(Outcome::Finished(passed))
}

/// The test a run is about, when it is about one: all others are there because its project depends on them.
fn only_goal<'a>(tests: &'a [Test], projects: &[Project]) -> Option<&'a Test> {
    let is_dependency = |test: &Test| projects.iter().any(|p| p.dependencies.contains(&projects[test.project].name));
    let mut goals = tests.iter().filter(|test| !is_dependency(test));
    goals.next().filter(|_| goals.next().is_none())
}

fn start_servers(servers: &[WebServer]) -> JoinSet<Result<Option<Running>>> {
    servers.iter().cloned().map(WebServer::start).collect()
}

/// Leaves the tests this run can and should execute.
fn select(collected: Collected, config: &Config, options: &Options, console: &Console) -> Result<Vec<Test>> {
    if !collected.errors.is_empty() {
        let errors: String = collected.errors.iter().map(|error| load_error(error, &config.root)).collect();
        return Err(Error::Setup(format!("some test files could not be loaded\n{errors}")));
    }
    if collected.has_only && config.forbid_only {
        return Err(Error::Setup("the config forbids test.only, and a test uses it".into()));
    }
    let wanted = wanted_projects(config, &options.projects)?;
    let mut unsupported = BTreeSet::new();
    let mut tests = collected.tests;
    tests.retain(|test| {
        let project = &config.projects[test.project];
        if !wanted.contains(&test.project) {
            return false;
        }
        if project.browser != SUPPORTED_BROWSER {
            unsupported.insert((&project.name, &project.browser));
        }
        project.browser == SUPPORTED_BROWSER
    });
    for (name, browser) in unsupported {
        console.error_line(format_args!("  ! the project \"{name}\" was left out: EveryTest does not drive {browser} yet"));
    }
    if tests.is_empty() {
        return Err(Error::Setup("no tests found".into()));
    }
    if let Some(retries) = options.retries {
        for test in &mut tests {
            test.retries = retries;
        }
    }
    Ok(tests)
}

/// The projects asked for, with everything they depend on.
fn wanted_projects(config: &Config, names: &[String]) -> Result<BTreeSet<usize>> {
    if names.is_empty() {
        return Ok((0..config.projects.len()).collect());
    }
    let mut wanted = BTreeSet::new();
    let mut pending: Vec<&String> = names.iter().collect();
    while let Some(name) = pending.pop() {
        let index = config
            .projects
            .iter()
            .position(|project| project.name == *name)
            .ok_or_else(|| Error::Setup(format!("there is no project \"{name}\"")))?;
        if wanted.insert(index) {
            pending.extend(&config.projects[index].dependencies);
        }
    }
    Ok(wanted)
}

fn worker_count(asked: Option<&str>) -> Result<usize> {
    let processors = available_parallelism().map_or(1, usize::from);
    let Some(asked) = asked else { return Ok((processors / 2).max(1)) };
    let count = match asked.strip_suffix('%') {
        Some(share) => share.parse::<usize>().map(|share| processors * share / 100),
        None => asked.parse(),
    };
    count.map(|count| count.max(1)).map_err(|_| Error::Setup(format!("\"{asked}\" is not a number of workers")))
}

/// Runs the tests to the end and prints the report. `idle` are workers that already know the config.
async fn execute(
    crew: &mut Crew,
    mut idle: Vec<WorkerId>,
    config: &Config,
    tests: &[Test],
    options: &Options,
    has_goal: bool,
    started: Instant,
) -> Result<(bool, Option<WorkerId>)> {
    let console = crew.launcher.console.clone();
    let mut report = Report::new(&config.root, &config.projects, tests, &console, options.color);
    let mut schedule = Schedule::new(tests, &config.projects)?;
    let limit = options.max_failures.unwrap_or(config.max_failures);
    let count = worker_count(options.workers.as_deref().or(config.workers.as_deref()))?.min(schedule.width());
    let retries: HashMap<_, _> = tests.iter().map(|t| ((t.project, t.file.as_path(), t.index), t.retries)).collect();

    crew.launcher.plugins.prepare(SUPPORTED_BROWSER, Forecast { sessions: tests.len(), at_once: count });
    for _ in idle.len()..count {
        crew.hire()?;
    }
    let mut busy: HashMap<WorkerId, Assignment> = HashMap::new();
    let mut failures = 0;
    let mut kept = None;

    loop {
        while let Some(&worker) = idle.last() {
            let Some(group) = schedule.next() else { break };
            idle.pop();
            let Group { project, file, tests, attempt, serial } = group.clone();
            let allowed = |index: &usize| retries.get(&(project, file.as_path(), *index)).copied().unwrap_or(0);
            // The last attempt at the last test: nothing else will want this worker or what it uses.
            let keep = has_goal && busy.is_empty() && schedule.is_last() && tests.iter().all(|test| attempt >= allowed(test));
            crew.send(worker, ToWorker::Run { project, file, tests, attempt, serial, keep });
            busy.insert(worker, Assignment { group, running: None, failed: None });
        }
        if schedule.is_done() {
            break;
        }

        let (worker, notice) = crew.next().await?;
        let message = match notice {
            Notice::Message(message) => message,
            Notice::Exited => {
                crew.workers.remove(&worker);
                if let Some(mut assignment) = busy.remove(&worker) {
                    let (result, remaining) = assignment.crashed();
                    report.record(assignment.group.project, &assignment.group.file, result);
                    failures += 1;
                    schedule.finish(assignment.again(remaining, true, &retries));
                }
                // Only now, as the next one takes over its index and whatever tests keep there.
                if !schedule.is_done() {
                    crew.hire()?;
                }
                continue;
            }
        };
        match message {
            FromWorker::Ready(_) => idle.push(worker),
            FromWorker::Begin { index } => {
                if let Some(assignment) = busy.get_mut(&worker) {
                    assignment.running = Some(index);
                }
            }
            FromWorker::End(result) => {
                let Some(assignment) = busy.get_mut(&worker) else { continue };
                if result.status == Status::Failed {
                    assignment.failed = Some(result.index);
                }
                report.record(assignment.group.project, &assignment.group.file, result);
            }
            FromWorker::Done { remaining, failed, kept: is_kept } => {
                let Some(assignment) = busy.remove(&worker) else { continue };
                let again = assignment.again(remaining, failed, &retries);
                if failed && !again.iter().any(|group| group.attempt > assignment.group.attempt) {
                    failures += 1;
                    schedule.abandon_dependents();
                }
                schedule.finish(again);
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
            FromWorker::Broken(failure) => return Err(Error::Setup(describe(&failure, &config.root))),
            FromWorker::Untranslatable { reasons } => return Err(Error::Setup(reasons.join("\n"))),
            FromWorker::Call(_) | FromWorker::Collected(_) | FromWorker::GlobalDone { .. } | FromWorker::CarriedOn(_) => {}
        }
    }
    Ok((report.finish(started.elapsed())?, kept))
}

type Retries<'a> = HashMap<(usize, &'a Path, usize), u32>;

/// What a worker is doing.
struct Assignment {
    group: Group,
    running: Option<usize>,
    failed: Option<usize>,
}

impl Assignment {
    /// The groups that still have to run after this one ended.
    fn again(&self, remaining: Vec<usize>, failed: bool, retries: &Retries) -> Vec<Group> {
        let group = &self.group;
        let retry = self.failed.filter(|index| {
            let allowed = retries.get(&(group.project, group.file.as_path(), *index)).copied().unwrap_or(0);
            failed && group.attempt < allowed
        });
        if group.serial {
            // Later tests build on earlier ones, so it is everything or nothing.
            return retry.map(|_| Group { attempt: group.attempt + 1, ..group.clone() }).into_iter().collect();
        }
        let retried = retry.map(|index| Group { tests: vec![index], attempt: group.attempt + 1, ..group.clone() });
        let rest = (!remaining.is_empty()).then(|| Group { tests: remaining, ..group.clone() });
        rest.into_iter().chain(retried).collect()
    }

    /// The result of the test that took its worker down, and the tests it kept from running.
    fn crashed(&mut self) -> (TestResult, Vec<usize>) {
        let index = self.running.unwrap_or(self.group.tests[0]);
        self.failed = Some(index);
        let message = "the worker process stopped while this test was running".to_owned();
        let failure = crate::worker::Failure { message, location: None, snippet: None };
        let result = TestResult {
            index,
            status: Status::Failed,
            duration: 0.0,
            errors: vec![failure],
            steps: Vec::new(),
            page_errors: Vec::new(),
            page: None,
            kept: false,
        };
        let remaining = self.group.tests.iter().copied().skip_while(|test| *test != index).skip(1).collect();
        (result, remaining)
    }
}

/// The worker processes: those of the current run, and unused ones waiting for the next.
struct Crew {
    launcher: Launcher,
    notices: mpsc::UnboundedReceiver<(WorkerId, Notice)>,
    waiting: VecDeque<(WorkerId, Worker)>,
    workers: HashMap<WorkerId, Hired>,
    next: WorkerId,
    run: Option<Run>,
    /// What runs the tests of the current run, or ran those of the last one.
    runtime: Runtime,
}

struct Hired {
    worker: Worker,
    /// `None` for a worker that runs no tests.
    parallel_index: Option<usize>,
}

/// What every worker of the current run starts from.
struct Run {
    config: Option<PathBuf>,
    isolate: Option<bool>,
    keep_after: Option<u32>,
    env: HashMap<String, String>,
    started: usize,
    most_at_once: usize,
}

impl Crew {
    fn launch(&mut self) -> Result<()> {
        self.waiting.push_back((self.next, self.launcher.launch(self.next, self.runtime)?));
        self.next += 1;
        Ok(())
    }

    fn hire(&mut self) -> Result<WorkerId> {
        if self.waiting.is_empty() {
            self.launch()?;
        }
        let (Some((id, worker)), Some(run)) = (self.waiting.pop_front(), &mut self.run) else {
            return Err(Error::Setup("no run needs a worker".into()));
        };
        let taken: BTreeSet<_> = self.workers.values().filter_map(|hired| hired.parallel_index).collect();
        let parallel_index = (0..).find(|index| !taken.contains(index)).unwrap_or_default();
        let start = Start {
            config: run.config.clone(),
            isolate: run.isolate,
            keep_after: run.keep_after,
            env: run.env.clone(),
            worker_index: run.started,
            parallel_index,
        };
        let _ = worker.outbox.send(ToWorker::Start(start));
        run.started += 1;
        run.most_at_once = run.most_at_once.max(self.workers.len() + 1);
        self.workers.insert(id, Hired { worker, parallel_index: Some(parallel_index) });
        Ok(id)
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
            match tokio::time::timeout(check, self.notices.recv()).await {
                Ok(Some((id, notice))) if self.workers.contains_key(&id) => return Ok((id, notice)),
                // One that was never used, or belonged to an earlier run.
                Ok(Some((id, _))) => self.waiting.retain(|(waiting, _)| *waiting != id),
                Ok(None) => return Err(Error::Setup("every worker is gone".into())),
                // One that dies before connecting would otherwise be waited for forever.
                Err(_) if self.workers.values_mut().any(|hired| hired.worker.has_exited()) => {
                    return Err(Error::Setup(
                        "a worker stopped before it could connect; is Node.js 22.15 or newer installed?".into(),
                    ));
                }
                Err(_) => {}
            }
        }
    }

    /// Waits for one kind of message, while only one worker is running.
    async fn expect<T>(&mut self, pick: impl Fn(FromWorker) -> Option<T>) -> Result<T> {
        loop {
            match self.next().await? {
                (_, Notice::Exited) => return Err(Error::Setup("the worker stopped unexpectedly".into())),
                (_, Notice::Message(FromWorker::Broken(failure))) => {
                    return Err(Error::Setup(describe(&failure, &self.launcher.directory)));
                }
                (_, Notice::Message(message)) => {
                    if let Some(found) = pick(message) {
                        return Ok(found);
                    }
                }
            }
        }
    }

    /// Runs the global setup or teardown; what it sets in the environment is there for later workers.
    async fn global(&mut self, worker: WorkerId, stage: Stage) -> Result<()> {
        self.send(worker, ToWorker::Global { stage });
        let env = self.expect(|message| if let FromWorker::GlobalDone { env } = message { Some(env) } else { None }).await?;
        if let Some(run) = &mut self.run {
            run.env = env;
        }
        Ok(())
    }

    /// Ends a kept run the way it would have ended otherwise.
    async fn let_go(&mut self, kept: Kept) {
        if let Some(hired) = self.workers.remove(&kept.worker) {
            hired.worker.stop().await;
        }
        if let Some(global) = kept.global
            && let Err(error) = self.global(global, Stage::Teardown).await
        {
            self.launcher.console.error_line(format_args!("  ! {error}"));
        }
        self.stop().await;
        for server in kept.servers.into_iter().flatten() {
            server.stop().await;
        }
    }

    async fn stop(&mut self) {
        let stopping: JoinSet<()> = self.workers.drain().map(|(_, hired)| hired.worker.stop()).collect();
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
    fn counts_workers() {
        assert_eq!(worker_count(Some("3")).unwrap(), 3);
        assert!(worker_count(Some("1%")).unwrap() >= 1);
        assert!(worker_count(Some("many")).is_err());
    }

    fn assignment(serial: bool, failed: usize) -> Assignment {
        let group = Group { project: 0, file: "a".into(), tests: vec![0, 1, 2], attempt: 0, serial };
        Assignment { group, running: None, failed: Some(failed) }
    }

    #[test]
    fn retries_the_failed_test_and_carries_on() {
        let retries = HashMap::from([((0, Path::new("a"), 1), 1)]);
        let again = assignment(false, 1).again(vec![2], true, &retries);
        assert_eq!(again.iter().map(|g| (g.tests.clone(), g.attempt)).collect::<Vec<_>>(), [(vec![2], 0), (vec![1], 1)]);
    }

    #[test]
    fn restarts_a_serial_group_as_a_whole() {
        let retries = HashMap::from([((0, Path::new("a"), 1), 1)]);
        let again = assignment(true, 1).again(vec![2], true, &retries);
        assert_eq!(again.iter().map(|g| (g.tests.clone(), g.attempt)).collect::<Vec<_>>(), [(vec![0, 1, 2], 1)]);
        assert!(assignment(true, 1).again(vec![2], true, &HashMap::new()).is_empty());
    }
}
