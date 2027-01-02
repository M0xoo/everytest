//! Finds tests and runs them, as the engine asks.

use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    fmt::Write,
    fs,
    ops::ControlFlow,
    path::{Path, PathBuf, is_separator},
    rc::Rc,
    thread::LocalKey,
    time::Duration,
};

use everytest_language::{Imported, Name};
use everytest_protocol::phase;
use sha1::{Digest, Sha1};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep, timeout},
};

use super::{
    World, artifacts,
    config::{self, Config, Patterns, Project},
    declare::{Condition, Hook, Mark, Order, Reason, Suite, Test, annotation, apply, info_members},
    files,
    fixtures::{self, Life, Pool, Table, UNSUPPORTED_OPTIONS},
    glance,
    interpret::{call_and_wait, wanted_fixtures},
    journal::{Chance, Journal},
    modules::{self, Gap},
    process,
    steps::{self, LastCall, RunningTest, record, spend, tenths},
    value::{self, Fields, Flow, Local, Place, Stop, Value},
    values::unpack,
    web::{Bytes, to_base64},
};
use crate::{
    Event, Filter, Listed, event, formats,
    plugins::Need,
    report::{self, relative},
    run::worker_count,
    schedule::{Group, Queue},
    worker,
    worker::{
        CarriedOn, Collected, Failure, FromWorker, LeftOver, LoadError, Location, PageView, Stage, Start, Status, SubjectView,
        SuitePlace, TestIndex, TestResult, ToWorker,
    },
};

type Send = dyn Fn(FromWorker);

thread_local! {
    /// `test.info()` in a hook that belongs to no test, with its names and with the functions that are always the same.
    static HOOK_INFO: Fields = ["project", "config", "workerIndex", "parallelIndex", "annotations", "attachments", "errors"]
        .map(|name| (Name::from(name), Value::Undefined))
        .into_iter()
        .chain(info_members())
        .collect();
    /// The same for a test.
    static TEST_INFO: Fields = {
        let own = [
            "title", "testId", "tags", "annotations", "repeatEachIndex", "snapshotDir", "snapshotSuffix", "status",
            "duration", "titlePath", "file", "line", "column", "retry", "timeout", "outputDir", "outputPath",
            "expectedStatus",
        ];
        let mut fields = HOOK_INFO.with(Fields::clone);
        fields.extend(own.map(|name| (Name::from(name), Value::Undefined)));
        fields
    };
}

/// What follows a test has no limit where only we are at work.
const EVIDENCE: &str = "Saving what a test left to see";

pub async fn work(
    world: Rc<World>,
    directory: PathBuf,
    mut jobs: mpsc::UnboundedReceiver<ToWorker>,
    send: impl Fn(FromWorker) + 'static,
) {
    let mut worker = Worker {
        pool: Pool::new(Life::Worker, None),
        world,
        directory,
        config: None,
        teardowns: Vec::new(),
        place: (0, 0),
        keep_after: None,
        live: None,
    };
    'jobs: while let Some(job) = jobs.recv().await {
        let outcome = match job {
            ToWorker::Start(start) => worker.start(start).await.map(|config| send(FromWorker::Ready(Box::new(config)))),
            ToWorker::Collect { projects, filters, grep, grep_invert, only_listed, not_listed, kept_back } => worker
                .collect(
                    &projects,
                    &filters,
                    [grep.as_deref(), grep_invert.as_deref()],
                    (only_listed.as_deref(), &not_listed),
                    &kept_back,
                )
                .await
                .map(|collected| send(FromWorker::Collected(collected))),
            ToWorker::Global { stage } => worker.global(stage).await.map(|env| send(FromWorker::GlobalDone { env })),
            ToWorker::Run { project, file, tests, mut keep, queue, .. } => {
                let mut next = Some(Group { project, file, tests });
                while let Some(group) = next {
                    match worker.run(group, keep, &queue, &send, &mut jobs).await {
                        ControlFlow::Break(()) => break 'jobs,
                        ControlFlow::Continue(after) => next = after,
                    }
                    keep = false;
                    // Somebody may want to end this.
                    tokio::task::yield_now().await;
                }
                Ok(())
            }
            _ => break,
        };
        match outcome {
            Ok(()) => {}
            Err(Refusal::Gaps(gaps)) => send(FromWorker::Untranslatable { reasons: gaps }),
            Err(Refusal::Broken(failure)) => send(FromWorker::Broken(failure)),
        }
    }
    let mut problems = worker.pool.tear_down(&worker.world).await;
    problems.extend(process::exit(&worker.world).await);
    for stop in problems {
        send(FromWorker::NotCleanedUp { why: stop.message() });
    }
}

/// Why a file is not run.
enum Refusal {
    /// It may be fine, but uses what is not there yet.
    Gaps(Vec<String>),
    Broken(Failure),
}

impl Refusal {
    /// What to say when Node is no way out.
    fn into_failure(self) -> Failure {
        match self {
            Self::Broken(failure) => failure,
            Self::Gaps(reasons) => {
                let message = format!("EveryTest cannot run this yet:\n  {}", reasons.join("\n  "));
                Failure { message, location: None, snippet: None }
            }
        }
    }
}

impl From<Stop> for Refusal {
    fn from(stop: Stop) -> Self {
        match &stop {
            Stop::Thrown(Value::Error(error)) if error.is_gap => {
                let place =
                    error.at.as_ref().map(|at| format!("{}:{}: ", at.file.display(), at.position.line)).unwrap_or_default();
                Self::Gaps(vec![format!("{place}{}", error.message)])
            }
            _ => Self::Broken(failure(&stop)),
        }
    }
}

fn no_gaps(gaps: &[Gap]) -> Result<(), Refusal> {
    if gaps.is_empty() {
        return Ok(());
    }
    let reasons = gaps.iter().map(|gap| format!("{}:{}: {}", gap.file.display(), gap.obstacle.at.line, gap.obstacle.what));
    Err(Refusal::Gaps(reasons.collect()))
}

/// The error as a report shows it.
fn failure(stop: &Stop) -> Failure {
    let at = if let Stop::Thrown(Value::Error(error)) = stop { error.at.as_ref() } else { None };
    let location = at.map(|at| Location { file: at.file.to_path_buf(), line: at.position.line, column: at.position.column });
    let name = match stop {
        Stop::Thrown(Value::Error(error)) if &*error.name != "Error" => format!("{}: ", error.name),
        _ => String::new(),
    };
    Failure { message: name + &stop.message(), snippet: location.as_ref().and_then(snippet), location }
}

pub fn snippet(location: &Location) -> Option<String> {
    let source = fs::read_to_string(&location.file).ok()?;
    let mut shown = Vec::new();
    let from = location.line.saturating_sub(2).max(1);
    for (number, text) in (1..).zip(source.lines()).filter(|(number, _)| (from..=location.line + 1).contains(number)) {
        let is_it = number == location.line;
        shown.push(format!("{} {number:>4} | {text}", if is_it { '>' } else { ' ' }));
        if is_it {
            shown.push(format!("       | {}^", " ".repeat(location.column.saturating_sub(1) as usize)));
        }
    }
    Some(shown.join("\n"))
}

struct Worker {
    world: Rc<World>,
    directory: PathBuf,
    config: Option<Rc<Config>>,
    /// What the global setup wants done at the very end.
    teardowns: Vec<Value>,
    pool: Rc<Pool>,
    /// The worker's index and its parallel index.
    place: (usize, usize),
    /// How many milliseconds into a test a failure is worth carrying on from.
    keep_after: Option<f64>,
    /// The file whose test is done step by step.
    live: Option<PathBuf>,
}

/// A suite whose tests run right now.
struct Open {
    suite: Rc<Suite>,
    is_entered: bool,
    /// What its conditions said that are the same for all of its tests.
    marks: Vec<Reason>,
}

impl Worker {
    async fn start(&mut self, start: Start) -> Result<worker::Config, Refusal> {
        if let Value::Object(environment) = &self.world.environment {
            let own = [("TEST_WORKER_INDEX", start.worker_index), ("TEST_PARALLEL_INDEX", start.parallel_index)];
            let mut fields = environment.fields.borrow_mut();
            fields.extend(start.env.iter().map(|(name, value)| (Name::from(name.as_str()), value.as_str().into())));
            fields.extend(own.map(|(name, value)| (Name::from(name), value.to_string().into())));
        }
        process::name_node(&self.world);
        self.place = (start.worker_index, start.parallel_index);
        self.keep_after = start.keep_after.map(f64::from);
        self.live = start.live;
        let file = config::find(start.config.as_deref(), &self.directory)?;
        let tsconfig = start.overrides["tsconfig"].as_str().map(|named| self.directory.join(named));
        let is_named = tsconfig.is_some();
        tsconfig.into_iter().for_each(|tsconfig| self.world.modules.use_tsconfig(tsconfig));
        let value = match &file {
            _ if start.settled.is_some() => unpack(start.settled.as_ref()),
            Some(file) => {
                no_gaps(&self.world.modules.read(file)?)?;
                let default = Imported::Name("default".into());
                let exports = self.world.modules.exports(&self.world, file).await?;
                exports.get(&default).unwrap_or_default()
            }
            None => Value::object(Fields::default()),
        };
        let root = file.as_deref().and_then(Path::parent).unwrap_or(&self.directory);
        if let Some(tsconfig) = config::tsconfig(&value, root)?.filter(|_| !is_named) {
            self.world.modules.use_tsconfig(tsconfig);
        }
        let config = config::settle(&config::replaced(&value, &start.overrides)?, root, &self.world.environment)?;
        let announced = config.announce();
        self.config = Some(Rc::new(config));
        Ok(announced)
    }

    /// Runs the global setup or teardown and answers the environment it leaves for later workers.
    async fn global(&mut self, stage: Stage) -> Result<HashMap<String, String>, Refusal> {
        let config = self.config();
        let files = match stage {
            Stage::Setup => &config.global_setup,
            Stage::Teardown => &config.global_teardown,
        };
        if let Stage::Setup = stage {
            // All of them, before the first one leaves anything behind.
            for file in config.global_setup.iter().chain(&config.global_teardown) {
                no_gaps(&self.world.modules.read(&modules::find(file))?)?;
            }
        } else {
            for teardown in std::mem::take(&mut self.teardowns).into_iter().rev() {
                call_and_wait(&self.world, &teardown, Vec::new()).await?;
            }
        }
        for file in files {
            let file = modules::find(file);
            let exports = self.world.modules.exports(&self.world, &file).await?;
            let work = exports.get(&Imported::Name("default".into())).unwrap_or_default();
            let after = call_and_wait(&self.world, &work, vec![config.value.clone()]).await?;
            if after.is_function() {
                self.teardowns.push(after);
            }
        }
        let Value::Object(environment) = &self.world.environment else { return Ok(HashMap::new()) };
        Ok(environment.fields.borrow().iter().map(|(name, value)| (name.to_string(), value.to_text())).collect())
    }

    // --- finding tests ---

    /// The tests of a file, in the order they run. Every worker finds the same ones.
    async fn tests(&self, file: &Path) -> Flow<Vec<Rc<Test>>> {
        let exports = self.world.modules.suite(&self.world, file).await?;
        Ok(exports.tests())
    }

    async fn load(&self, file: &Path) -> Result<Vec<Rc<Test>>, Refusal> {
        no_gaps(&self.world.modules.read(file)?)?;
        let shown = file.strip_prefix(&self.directory).unwrap_or(file).display();
        self.world.line.doing(format!("Loading {shown}"), None);
        Ok(self.tests(file).await?)
    }

    async fn collect(
        &self,
        projects: &BTreeSet<usize>,
        filters: &[Filter],
        [grep, grep_invert]: [Option<&str>; 2],
        (only_listed, not_listed): (Option<&[Listed]>, &[Listed]),
        kept_back: &[PathBuf],
    ) -> Result<Collected, Refusal> {
        let config = self.config();
        let grep = Patterns::from_option("--grep", grep)?;
        let grep_invert = Patterns::from_option("--grep-invert", grep_invert)?;
        let mut left: Vec<LeftOver> = Vec::new();
        let mut errors: Vec<LoadError> = Vec::new();
        let mut chosen = Vec::new();
        let test_root = config.test_root();
        let from_tests = |path: &Path| relative(path, &test_root).replace('\\', "/");
        for (index, project) in config.projects.iter().enumerate().filter(|(index, _)| projects.contains(index)) {
            let is_missing = |path: &&PathBuf| {
                let shown = path.to_string_lossy();
                files::would_take(&project.test_dir, project.respects_git_ignore, path)
                    && project.matches.match_path(&shown)
                    && !project.ignores.match_path(&shown)
                    && (filters.is_empty() || filters.iter().any(|filter| filter.matches(&shown)))
                    && only_listed.is_none_or(|listed| listed.iter().any(|listed| listed.file == from_tests(path)))
                    && !path.exists()
                    && !errors.iter().any(|error| error.file == **path)
            };
            let missing: Vec<_> = kept_back.iter().filter(is_missing).cloned().collect();
            errors.extend(missing.into_iter().map(|file| {
                let failure = Failure { message: worker::KEPT_BACK.to_owned(), location: None, snippet: None };
                LoadError { file, failure }
            }));
            let live = self.live.as_ref().filter(|_| !filters.is_empty());
            let mut paths =
                live.map_or_else(|| files::scripts(&project.test_dir, project.respects_git_ignore), |file| vec![file.clone()]);
            paths.retain(|path| {
                let shown = path.to_string_lossy();
                let claimed = formats::translated(path);
                let is_test = claimed.is_some() || project.matches.match_path(&shown);
                !claimed.is_some_and(|claimed| claimed.imported)
                    && (live.is_some() || is_test && !project.ignores.match_path(&shown))
                    && (filters.is_empty() || filters.iter().any(|filter| filter.matches(&shown)))
                    && only_listed.is_none_or(|listed| listed.iter().any(|listed| listed.file == from_tests(path)))
            });
            let threads = worker_count(config.workers.as_deref()).unwrap_or(1);
            self.world.modules.read_ahead(&paths, threads);
            for path in paths {
                let shown = path.to_string_lossy();
                let claimed = formats::translated(&path);
                let local = path.strip_prefix(&config.root).unwrap_or(&path).to_string_lossy();
                let wanted: Vec<_> = filters.iter().filter(|filter| filter.matches(&shown)).collect();
                if errors.iter().any(|error| error.file == path) || left.iter().any(|left| left.file == path) {
                    continue;
                }
                let loaded = match self.load(&path).await {
                    Ok(tests) => {
                        let needs = tests.iter().map(|test| self.needs(test, project)).collect::<Flow<Vec<_>>>();
                        needs.map(|needs| tests.into_iter().zip(needs).collect::<Vec<_>>()).map_err(Refusal::from)
                    }
                    Err(refusal) => Err(refusal),
                };
                let tests = match loaded {
                    Ok(tests) => {
                        if let Some(claimed) = claimed.filter(|claimed| claimed.tests != tests.len()) {
                            let message = format!(
                                "{} says that there are {} tests in it, and wrote {}",
                                claimed.plugin,
                                claimed.tests,
                                tests.len()
                            );
                            errors.push(LoadError { file: path, failure: Failure { message, location: None, snippet: None } });
                            continue;
                        }
                        tests
                    }
                    Err(Refusal::Gaps(reasons)) if !self.world.modules.is_ours(&path) => {
                        left.push(LeftOver { file: path, reasons });
                        continue;
                    }
                    Err(refusal) => {
                        errors.push(LoadError { file: path, failure: refusal.into_failure() });
                        continue;
                    }
                };
                let is_wanted =
                    |line| wanted.is_empty() || wanted.iter().any(|filter| filter.line.is_none_or(|only| only == line));
                let count = tests.len();
                let listed_as = from_tests(&path);
                for (at, (test, plugins)) in tests.into_iter().enumerate() {
                    let (titles, tags) = (test.titles(), test.untold_tags());
                    let place = [project.name.as_ref(), &*local];
                    let full =
                        place.into_iter().chain(titles.iter().chain(&tags).map(AsRef::as_ref)).collect::<Vec<_>>().join(" ");
                    let is_left_out = |only: &Patterns, never: &Patterns| {
                        (!only.is_empty() && !only.match_any(&full)) || never.match_any(&full)
                    };
                    let is_in = |listed: &Listed| listed.includes(project.name.as_ref(), &listed_as, &titles);
                    if !is_wanted(test.place.position.line)
                        || live.is_none() && is_left_out(&project.grep, &project.grep_invert)
                        || is_left_out(&grep, &grep_invert)
                        || only_listed.is_some_and(|listed| !listed.iter().any(is_in))
                        || not_listed.iter().any(is_in)
                    {
                        continue;
                    }
                    plugins.iter().for_each(|plugin| self.world.line.plugins.warm_up(plugin));
                    let company = Company::of(&test, project, at);
                    for round in 0..project.rounds as usize {
                        let described = worker::Test {
                            project: index,
                            file: path.clone(),
                            index: round * count + at,
                            titles: titles.clone(),
                            tags: tags.clone(),
                            all_tags: test.tags(),
                            line: test.place.position.line,
                            column: test.place.position.column,
                            id: test_id(&test, project, round),
                            suites: test.suites.iter().filter_map(|suite| suite_place(suite)).collect(),
                            annotations: annotations(&test).iter().chain(&marks(&test)).filter_map(Value::to_json).collect(),
                            timeout: test.setting(|suite| suite.timeout.get()).unwrap_or(project.timeout).as_millis() as u64,
                            group: format!("{index}:{}:{}:{round}", path.display(), company.group),
                            is_divisible: company.is_divisible,
                            serial: company.serial.as_ref().map(|serial| format!("{serial}:{round}")),
                            retries: test.setting(|suite| suite.retries.get()).unwrap_or(project.retries),
                            round,
                            plugins: plugins.clone(),
                            aside: None,
                        };
                        chosen.push((described, test.is_chosen()));
                    }
                }
            }
            self.world.modules.forget_ahead();
        }
        // It may have been fine in an earlier project.
        chosen.retain(|(test, _)| !left.iter().any(|left| left.file == test.file));
        let has_only = chosen.iter().any(|(_, is_chosen)| *is_chosen);
        let tests = chosen.into_iter().filter(|(_, is_chosen)| *is_chosen || !has_only).map(|(test, _)| test).collect();
        Ok(Collected { tests, errors, has_only, left, declared: HashMap::new() })
    }

    /// Whether a test asks for something this worker cannot give it.
    /// The plugins a test needs, unless there is a gap that keeps it from running.
    fn needs(&self, test: &Test, project: &Project) -> Flow<BTreeSet<Need>> {
        let table = self.table(&test.layers, &test.suites, project)?;
        for name in UNSUPPORTED_OPTIONS {
            if !Pool::option(&table, name).is_nothing() {
                return Err(Stop::gap(format_args!("the option \"{name}\"")).at(|| test.place.clone()));
            }
        }
        // What is wrong with a function is for the test to tell.
        let mut wanted = wanted_fixtures(&test.body).unwrap_or_default();
        for suite in &test.suites {
            for hook in [&suite.hooks.before_all, &suite.hooks.before_each, &suite.hooks.after_each, &suite.hooks.after_all] {
                for hook in &*hook.borrow() {
                    wanted.extend(wanted_fixtures(&hook.body).unwrap_or_default());
                }
            }
        }
        fixtures::plugins(&table, &wanted)
    }

    fn config(&self) -> Rc<Config> {
        self.config.clone().unwrap_or_else(|| {
            let nothing = Value::object(Fields::default());
            Rc::new(
                config::settle(&nothing, &self.directory, &nothing)
                    .unwrap_or_else(|_| unreachable!("an empty config is a valid one")),
            )
        })
    }

    fn table(&self, layers: &[Value], suites: &[Rc<Suite>], project: &Project) -> Flow<Table> {
        let uses: Vec<_> = suites.iter().flat_map(|suite| suite.uses.borrow().clone()).collect();
        self.world.tables.borrow_mut().resolve(layers, &project.options, &uses)
    }

    // --- running tests ---

    /// Runs tests of one file, and answers with those to go on with. The answer is to stop when that was asked for in the
    /// meantime.
    async fn run(
        &mut self,
        Group { project: place, file, tests }: Group,
        keep: bool,
        queue: &Queue,
        send: &Send,
        jobs: &mut mpsc::UnboundedReceiver<ToWorker>,
    ) -> ControlFlow<(), Option<Group>> {
        let file = &*file;
        let project = Rc::clone(&self.config().projects[place]);
        *self.world.project.borrow_mut() = Some(Rc::clone(&project));
        let all = match self.load(file).await {
            Ok(all) => all,
            Err(Refusal::Gaps(reasons)) if !self.world.modules.is_ours(file) => {
                send(FromWorker::Untranslatable { reasons });
                return ControlFlow::Continue(None);
            }
            Err(refusal) => {
                let failure = refusal.into_failure();
                let failed = TestResult { errors: vec![failure], ..result(tests[0].index, Status::Failed, Duration::ZERO) };
                send(FromWorker::End(Box::new(failed)));
                send(FromWorker::Done { remaining: tests[1..].to_vec(), failed: true, kept: false });
                return ControlFlow::Continue(None);
            }
        };
        let mut open: Vec<Open> = Vec::new();
        value::missed();
        for (position, turn) in tests.iter().enumerate() {
            let test = &all[turn.index % all.len()];
            open.extend(test.suites[open.len()..].iter().map(|suite| Open {
                suite: Rc::clone(suite),
                is_entered: false,
                marks: Vec::new(),
            }));

            let is_live = keep && self.live.as_deref() == Some(file);
            send(FromWorker::Begin { index: turn.index });
            let mut attempt = match self.begin(test, &project, turn.attempt, turn.index / all.len()) {
                Ok(attempt) => attempt,
                Err(stop) => {
                    send(FromWorker::End(Box::new(TestResult {
                        errors: vec![failure(&stop)],
                        ..result(turn.index, Status::Failed, Duration::ZERO)
                    })));
                    send(FromWorker::Done { remaining: tests[position + 1..].to_vec(), failed: true, kept: false });
                    return ControlFlow::Continue(None);
                }
            };
            self.world.console.began(&attempt.running.id, turn.attempt, false, self.place.1);
            let set_up = attempt.guard(spend(&self.world, phase::ENGINE, None, attempt.set_up(&project, &mut open))).await;
            attempt.is_ready = attempt.note(set_up);
            attempt.body_start = attempt.running.elapsed();
            if attempt.is_ready {
                let journal = (keep && !is_live).then(|| Journal::new(attempt.running.started));
                attempt.run_body(journal).await;
            }
            spend(&self.world, phase::EVIDENCE, None, attempt.examine()).await;
            let is_kept = attempt.is_worth_keeping() && value::has_missed_nothing();
            if is_kept {
                attempt.leave_so_far().await;
            }
            if is_live && attempt.is_ready || is_kept {
                attempt.pause();
                send(FromWorker::End(Box::new(attempt.result(turn.index, true))));
                send(FromWorker::Done { remaining: Vec::new(), failed: true, kept: true });
                while let Some(ToWorker::CarryOn { .. }) = jobs.recv().await {
                    send(FromWorker::CarriedOn(Box::new(attempt.carry_on(turn.index).await)));
                }
                // Whoever kept it is done with it.
                attempt.finish(&project).await;
                self.leave(&mut open, 0, &project).await;
                return ControlFlow::Break(());
            }
            attempt.finish(&project).await;
            let mut result = attempt.result(turn.index, false);
            // After a failure the engine carries on in a fresh worker, as leftovers could spoil the rest.
            let next = tests.get(position + 1).filter(|_| result.status != Status::Failed);
            let shared = next.map_or(0, |next| {
                let suites = &all[next.index % all.len()].suites;
                open.iter().zip(suites).take_while(|(open, suite)| Rc::ptr_eq(&open.suite, suite)).count()
            });
            let errors = self.leave(&mut open, shared, &project).await;
            if !errors.is_empty() {
                result.status = Status::Failed;
                result.errors.extend(errors.iter().map(failure));
            }
            let reasons = value::missed();
            let is_told = result.errors.iter().any(|error| reasons.iter().any(|reason| error.message.contains(reason)));
            if let [reason, ..] = &reasons[..]
                && !is_told
            {
                // It went on with something else than JavaScript has there.
                result.status = Status::Failed;
                result.errors.insert(0, failure(&Stop::error(reason)));
            }
            if !reasons.is_empty() && !self.world.modules.is_ours(file) {
                // Whatever came of it says nothing about the test.
                self.leave(&mut open, 0, &project).await;
                self.pool.tear_down(&self.world).await;
                send(FromWorker::Untranslatable { reasons });
                return ControlFlow::Continue(None);
            }
            let has_failed = result.status == Status::Failed;
            if has_failed {
                result.errors.extend(self.leave(&mut open, 0, &project).await.iter().map(failure));
            }
            send(FromWorker::End(Box::new(result)));
            if has_failed {
                self.pool.tear_down(&self.world).await;
                send(FromWorker::Done { remaining: tests[position + 1..].to_vec(), failed: true, kept: false });
                return ControlFlow::Continue(None);
            }
        }
        let next = queue.go_on(self.world.line.worker, place);
        send(match &next {
            Some(group) => FromWorker::GoesOn(group.clone()),
            None => FromWorker::Done { remaining: Vec::new(), failed: false, kept: false },
        });
        ControlFlow::Continue(next)
    }

    /// Leaves suites until `keep` are open.
    async fn leave(&self, open: &mut Vec<Open>, keep: usize, project: &Project) -> Vec<Stop> {
        let mut errors = Vec::new();
        while open.len() > keep {
            let Some(Open { suite, is_entered: true, .. }) = open.pop() else { continue };
            let suites: Vec<_> = open.iter().map(|open| Rc::clone(&open.suite)).chain([Rc::clone(&suite)]).collect();
            let hooks = suite.hooks.after_all.borrow().clone();
            for hook in hooks {
                errors.extend(self.run_hook(&hook, "afterAll hook", project, &suites).await.err());
            }
        }
        errors
    }

    /// Runs a hook that belongs to no single test.
    async fn run_hook(&self, hook: &Hook, title: &str, project: &Project, suites: &[Rc<Suite>]) -> Flow<()> {
        let table = self.table(&hook.layers, suites, project)?;
        let own = self.world.test().map(|test| test.info.clone()).or_else(|| self.world.last_info.borrow().clone());
        let info = own.unwrap_or_else(|| Value::object(self.common_info(project, &HOOK_INFO)));
        let pool = Pool::new(Life::Hook, Some(Rc::clone(&self.pool)));
        let before = self.world.table.replace(Some(Rc::clone(&table)));
        let work = spend(&self.world, phase::CODE, Some(title), pool.call(&self.world, &hook.body, &table, &info));
        let work = record(&self.world, || title.to_owned(), "hook", work);
        let outcome = if self.world.test().is_some() {
            work.await
        } else {
            let shown = title.trim_end_matches(" hook").to_owned();
            let exceeded = move |time: Duration| format!("\"{shown}\" hook timeout of {}ms exceeded", time.as_millis());
            // It hears of what fails where nothing waits.
            let alone = RunningTest::new(info.clone(), Duration::ZERO, false, |_, _| {});
            *self.world.hook.borrow_mut() = Some(Rc::clone(&alone));
            let work = async {
                tokio::select! {
                    biased;
                    outcome = work => outcome,
                    reason = alone.over() => Err(reason),
                }
            };
            let outcome = steps::within(&self.world, project.timeout, exceeded, work).await;
            *self.world.hook.borrow_mut() = None;
            outcome
        };
        let errors = pool.tear_down(&self.world).await;
        if let Some(test) = self.world.test() {
            test.has_changed();
        }
        *self.world.table.borrow_mut() = before;
        outcome?;
        errors.into_iter().next().map_or(Ok(()), Err)
    }

    fn common_info(&self, project: &Project, blank: &'static LocalKey<Fields>) -> Fields {
        let mut fields = blank.with(Fields::clone);
        let common: [(&str, Value); 7] = [
            ("project", project.describe()),
            ("config", self.config().describe()),
            ("workerIndex", self.place.0.into()),
            ("parallelIndex", self.place.1.into()),
            ("annotations", Value::list([])),
            ("attachments", Value::list([])),
            ("errors", Value::list([])),
        ];
        common.into_iter().for_each(|(name, value)| fields[name] = value);
        fields
    }

    /// What `test.info()` gives.
    fn info(&self, test: &Test, project: &Project, attempt: u32, round: usize, limit: Duration) -> Value {
        let titles = test.titles();
        let file = test.place.file.strip_prefix(&project.test_dir).unwrap_or(&test.place.file).display().to_string();
        let snapshots = project.snapshot_dir.join(format!("{file}-snapshots"));
        let title = titles.join(" ");
        let mut shown = self.world.for_a_name(&title);
        if shown != title {
            // Without what is hidden, it could be the title of another test.
            shown += &format!(" {}", &hash(&title)[..5]);
        }
        let mut folder = shortened(&format!("{}-{}", without_kind(&file).replace(is_separator, "-"), for_path(&shown)), hash);
        // Runs of a test that may exist next to each other.
        if !project.name.is_empty() {
            folder += &format!("-{}", for_path(&project.name));
        }
        if attempt > 0 {
            folder += &format!("-retry{attempt}");
        }
        if round > 0 {
            folder += &format!("-repeat{round}");
        }
        let output = project.output_dir.join(folder);
        let folder = output.clone();
        let output_path = Value::pure("outputPath", move |parts| {
            let path = parts.iter().fold(folder.clone(), |path, part| path.join(part.to_text()));
            // The test is about to write there.
            fs::create_dir_all(path.parent().filter(|_| !parts.is_empty()).unwrap_or(&folder))
                .map_err(|error| Stop::error(format!("testInfo.outputPath(): {error}")))?;
            Ok(path.display().to_string().into())
        });
        let mut fields = self.common_info(project, &TEST_INFO);
        let own: [(&str, Value); 18] = [
            ("title", test.title.as_str().into()),
            ("testId", test_id(test, project, round).into()),
            ("tags", Value::list(test.tags().into_iter().map(Value::from))),
            ("annotations", Value::list(annotations(test))),
            ("repeatEachIndex", (round as f64).into()),
            ("snapshotDir", snapshots.display().to_string().into()),
            ("snapshotSuffix", super::process::platform().into()),
            ("status", "passed".into()),
            ("duration", 0.0.into()),
            ("titlePath", Value::list([file].into_iter().chain(titles).map(Value::from))),
            ("file", test.place.file.display().to_string().into()),
            ("line", f64::from(test.place.position.line).into()),
            ("column", f64::from(test.place.position.column).into()),
            ("retry", f64::from(attempt).into()),
            ("timeout", (limit.as_secs_f64() * 1000.0).into()),
            ("outputDir", output.display().to_string().into()),
            ("outputPath", output_path),
            ("expectedStatus", "passed".into()),
        ];
        own.into_iter().for_each(|(name, value)| fields[name] = value);
        Value::object(fields)
    }

    fn running(&self, info: Value, limit: Duration) -> Rc<RunningTest> {
        let world = Rc::downgrade(&self.world);
        RunningTest::new(info, limit, self.world.console.is_debugged(), move |what, left| {
            if let Some(world) = world.upgrade() {
                world.line.doing(what, left);
            }
        })
    }

    fn begin(&self, test: &Rc<Test>, project: &Rc<Project>, attempt: u32, round: usize) -> Flow<Attempt<'_>> {
        let limit = test.setting(|suite| suite.timeout.get()).unwrap_or(project.timeout);
        let running = self.running(self.info(test, project, attempt, round, limit), limit);
        let table = self.table(&test.layers, &test.suites, project)?;
        *self.world.test.borrow_mut() = Some(Rc::clone(&running));
        *self.world.table.borrow_mut() = Some(Rc::clone(&table));
        Ok(Attempt {
            worker: self,
            project: Rc::clone(project),
            attempt,
            round,
            test: Rc::clone(test),
            running,
            table,
            pool: Pool::new(Life::Test, Some(Rc::clone(&self.pool))),
            errors: Vec::new(),
            status: Status::Passed,
            is_skipped: false,
            is_ready: false,
            is_settled: false,
            body_start: 0.0,
            page: None,
            views: Vec::new(),
            page_errors: Vec::new(),
            journal: None,
            chance: Rc::default(),
        })
    }
}

/// What a test has to stay together with.
struct Company {
    group: String,
    is_divisible: bool,
    serial: Option<String>,
}

impl Company {
    fn of(test: &Test, project: &Project, index: usize) -> Self {
        let order = |suite: &Rc<Suite>| {
            let is_file = Rc::ptr_eq(suite, &test.suites[0]);
            suite.order.get().or_else(|| (is_file && project.is_fully_parallel).then_some(Order::Parallel))
        };
        let name = |fits: fn(Order) -> bool| {
            let depth = test.suites.iter().position(|suite| order(suite).is_some_and(fits))?;
            let titles: Vec<_> = test.suites[..=depth].iter().map(|suite| suite.title.as_str()).collect();
            Some(format!("{depth}:{}", titles.join(">")))
        };
        let serial = name(|order| order == Order::Serial);
        let is_hooked = test
            .suites
            .iter()
            .any(|suite| !suite.hooks.before_all.borrow().is_empty() || !suite.hooks.after_all.borrow().is_empty());
        let (group, is_divisible) = if !test.suites.iter().any(|suite| order(suite) == Some(Order::Parallel)) {
            ("file".to_owned(), false)
        } else if let Some(name) = name(|order| order != Order::Parallel) {
            (format!("suite:{name}"), false)
        } else if is_hooked {
            ("hooks".to_owned(), true)
        } else {
            (format!("test:{index}"), false)
        };
        Self { group, is_divisible, serial }
    }
}

fn result(index: TestIndex, status: Status, duration: Duration) -> TestResult {
    TestResult {
        index,
        status,
        duration: tenths(duration),
        errors: Vec::new(),
        steps: Vec::new(),
        phases: Vec::new(),
        page_errors: Vec::new(),
        page: None,
        views: Vec::new(),
        annotations: Vec::new(),
        attachments: Vec::new(),
        video_starts: Vec::new(),
        said: Vec::new(),
        timeout: None,
        expected: "passed".to_owned(),
        is_final: false,
        is_told: false,
        tries_again: false,
        kept: false,
    }
}

fn annotations(test: &Test) -> Vec<Value> {
    let of_suites = test.suites.iter().flat_map(|suite| {
        let is_serial = suite.order.get() == Some(Order::Serial);
        let serial = is_serial.then(|| annotation(&"serial".into(), &Value::Undefined, suite.place.as_ref()));
        serial.into_iter().chain(suite.details.annotations.iter().cloned())
    });
    of_suites.chain(test.details.annotations.iter().cloned()).collect()
}

/// The marks that do not depend on what the test gets.
fn marks(test: &Test) -> Vec<Value> {
    let said = |mark: Mark, text: &Value, place: Option<&Place>| annotation(&mark.name().into(), text, place);
    let mut all = Vec::new();
    for suite in &test.suites {
        all.extend(suite.marks.borrow().iter().map(|reason| said(reason.mark, &reason.text, reason.place.as_ref())));
    }
    all.extend(test.mark.map(|mark| said(mark, &Value::Undefined, Some(&test.place))));
    all
}

fn suite_place(suite: &Suite) -> Option<SuitePlace> {
    let at = suite.place.as_ref().filter(|_| !suite.title.is_empty())?.position;
    Some(SuitePlace { title: suite.title.clone(), line: at.line, column: at.column })
}

fn hash(text: &str) -> String {
    let mut digits = String::with_capacity(20);
    for byte in &Sha1::digest(text)[..10] {
        let _ = write!(digits, "{byte:02x}");
    }
    digits
}

/// What Playwright calls a test: the same for as long as its file, its titles and its project are.
fn test_id(test: &Test, project: &Project, round: usize) -> String {
    let file =
        test.place.file.strip_prefix(&project.test_dir).unwrap_or(&test.place.file).display().to_string().replace('\\', "/");
    let path: Vec<_> = [file.clone()].into_iter().chain(test.titles()).collect();
    let round = if round > 0 { format!(" (repeat:{round})") } else { String::new() };
    format!("{}-{}", hash(&file), hash(&format!("[project={}]{}{round}", project.name, path.join("\u{1e}"))))
}

/// The name of a test file without the ending that makes it one.
fn without_kind(file: &str) -> &str {
    let name = file.rsplit_once('.').map_or(file, |(name, _)| name);
    name.strip_suffix(".spec").or_else(|| name.strip_suffix(".test")).unwrap_or(file)
}

/// Text with a dash for whatever is awkward in a path.
fn for_path(text: &str) -> String {
    let mut path = String::new();
    for character in text.chars() {
        if character.is_ascii() && !character.is_ascii_alphanumeric() && character != '-' {
            if !path.ends_with(AWKWARD) {
                path.push(AWKWARD);
            }
        } else {
            path.push(character);
        }
    }
    path.replace(AWKWARD, "-")
}

/// Stands for awkward characters, next to dashes that were there before.
const AWKWARD: char = '\0';

/// A name of a folder that is not too long, and still its own.
fn shortened(name: &str, hash: impl Fn(&str) -> String) -> String {
    const LONGEST: usize = 60;
    let characters: Vec<char> = name.chars().collect();
    if characters.len() <= LONGEST {
        return name.to_owned();
    }
    let middle = format!("-{}-", &hash(name)[..5]);
    let left = LONGEST - middle.len();
    let (start, end) = (left / 2, left - left / 2);
    let text = |part: &[char]| part.iter().collect::<String>();
    text(&characters[..start]) + &middle + &text(&characters[characters.len() - end..])
}

/// One run of one test.
struct Attempt<'w> {
    worker: &'w Worker,
    project: Rc<Project>,
    /// How often the test failed before.
    attempt: u32,
    /// Which run of it this is, when every test runs several times.
    round: usize,
    test: Rc<Test>,
    running: Rc<RunningTest>,
    table: Table,
    pool: Rc<Pool>,
    errors: Vec<Stop>,
    status: Status,
    is_skipped: bool,
    is_ready: bool,
    /// Whether the test's function came to an end, in whatever way.
    is_settled: bool,
    /// Milliseconds before the test's function began.
    body_start: f64,
    page: Option<Box<PageView>>,
    views: Vec<SubjectView>,
    page_errors: Vec<String>,
    journal: Option<Rc<Journal>>,
    chance: Rc<Chance>,
}

impl Attempt<'_> {
    fn world(&self) -> &Rc<World> {
        &self.worker.world
    }

    /// Runs a part of the test for as long as the test may take.
    fn guard(&self, work: impl Future<Output = Flow<()>>) -> impl Future<Output = Flow<()>> {
        let work = Box::pin(work);
        async move {
            tokio::select! {
                biased;
                outcome = self.running.watch(work, &self.world().is_looping) => outcome,
                reason = self.running.over() => Err(reason),
            }
        }
    }

    /// Remembers how a part went, and answers whether the test can go on.
    fn note(&mut self, outcome: Flow<()>) -> bool {
        let limit = self.running.take_out_of_time();
        let is_in_time = limit.is_none();
        if let Some(limit) = &limit {
            // What went wrong before comes first, as the first error says how the test ended.
            self.errors.extend(self.running.soft_errors.take());
            self.errors.push(limit.clone());
        }
        match outcome {
            Ok(()) => return is_in_time,
            Err(Stop::Skipped) => self.is_skipped = true,
            Err(stop) if limit.is_some_and(|limit| limit.message() == stop.message()) => {}
            Err(stop) => self.errors.push(stop),
        }
        false
    }

    fn annotate(&self) -> Flow<()> {
        let marks = self.test.suites.iter().flat_map(|suite| suite.marks.borrow().clone());
        let own = self.test.mark.map(|mark| Reason { mark, text: Value::Undefined, place: Some(self.test.place.clone()) });
        for reason in marks.chain(own) {
            apply(&reason, &self.running)?;
        }
        Ok(())
    }

    async fn set_up(&self, project: &Project, open: &mut [Open]) -> Flow<()> {
        self.annotate()?;
        spend(self.world(), phase::EVIDENCE, None, artifacts::begin_trace(self.world(), &self.running)).await?;
        let info = &self.running.info;
        for reason in open.iter().flat_map(|open| &open.marks) {
            apply(reason, &self.running)?;
        }
        for depth in 0..open.len() {
            if std::mem::replace(&mut open[depth].is_entered, true) {
                continue;
            }
            let suites: Vec<_> = open[..=depth].iter().map(|open| Rc::clone(&open.suite)).collect();
            for condition in self.conditions(&suites[depth], project, true)? {
                if self.holds(&condition, project).await? {
                    open[depth].marks.push(condition.reason.clone());
                    apply(&condition.reason, &self.running)?;
                }
            }
            let hooks = suites[depth].hooks.before_all.borrow().clone();
            for hook in hooks {
                self.worker.run_hook(&hook, "beforeAll hook", project, &suites).await?;
            }
        }
        self.pool.set_up_automatic(self.world(), &self.table, info).await?;
        for suite in &self.test.suites {
            for condition in self.conditions(suite, project, false)? {
                if self.holds(&condition, project).await? {
                    apply(&condition.reason, &self.running)?;
                }
            }
            let hooks = suite.hooks.before_each.borrow().clone();
            for hook in hooks {
                self.call(&hook, "beforeEach hook", project).await?;
            }
        }
        Ok(())
    }

    /// The conditions of a suite that are asked once for all of its tests, or those that are asked for each.
    fn conditions(&self, suite: &Suite, project: &Project, is_shared: bool) -> Flow<Vec<Rc<Condition>>> {
        let mut chosen = Vec::new();
        for condition in &*suite.conditions.borrow() {
            let table = self.worker.table(&condition.layers, &self.test.suites, project)?;
            if fixtures::are_shared(&table, &wanted_fixtures(&condition.holds)?) == is_shared {
                chosen.push(Rc::clone(condition));
            }
        }
        Ok(chosen)
    }

    async fn holds(&self, condition: &Condition, project: &Project) -> Flow<bool> {
        let table = self.worker.table(&condition.layers, &self.test.suites, project)?;
        let work = self.pool.call(self.world(), &condition.holds, &table, &self.running.info);
        Ok(spend(self.world(), phase::CODE, None, work).await?.is_true())
    }

    async fn call(&self, hook: &Hook, title: &str, project: &Project) -> Flow<()> {
        let table = self.worker.table(&hook.layers, &self.test.suites, project)?;
        let work = self.pool.call(self.world(), &hook.body, &table, &self.running.info);
        spend(self.world(), phase::CODE, Some(title), work).await.map(drop)
    }

    fn has_failed(&self) -> bool {
        !self.errors.is_empty() || !self.running.soft_errors.borrow().is_empty()
    }

    /// Runs the test's own function.
    async fn run_body(&mut self, journal: Option<Rc<Journal>>) {
        self.journal.clone_from(&journal);
        let settled = Cell::new(false);
        let work = async {
            // Fixtures stay as they are when the test runs again, so what they do is not part of the journal.
            let body = &self.test.body;
            let wanted = wanted_fixtures(body)?;
            let values = self.pool.values(self.world(), &wanted, &self.table, &self.running.info);
            let values = spend(self.world(), phase::ENGINE, None, values).await?;
            let _held = journal.is_some().then(|| self.chance.hold());
            *self.world().journal.borrow_mut() = journal;
            let work = call_and_wait(self.world(), body, vec![values, self.running.info.clone()]);
            let outcome = spend(self.world(), phase::CODE, None, work).await;
            settled.set(true);
            outcome.map(drop)
        };
        let outcome = self.guard(work).await;
        *self.world().journal.borrow_mut() = None;
        self.is_settled = settled.get();
        self.note(outcome);
    }

    /// Looks at the page while it still shows what went wrong.
    async fn examine(&mut self) {
        let console = &self.worker.world.console;
        let is_shown = console.is_pictured() || self.worker.live.is_some();
        if self.is_skipped || !self.has_failed() && !is_shown {
            return;
        }
        self.world().line.doing(EVIDENCE.to_owned(), None);
        if console.is_followed() {
            glance::take_last(self.world(), &self.running).await;
        }
        let connections = self.running.connections.borrow().clone();
        for connection in connections {
            let mut view = timeout(Duration::from_secs(2), connection.look(self.world())).await.ok().flatten();
            if let Some(view) = &mut view {
                let view = event::of_subject(view);
                console.happened(|| Event::Seen { test: self.running.id.clone(), view });
            }
            self.views.extend(view);
        }
        let Some(last) = self.running.last_call.borrow().clone() else { return };
        self.page = timeout(Duration::from_secs(2), last.page.look(self.world(), last.target)).await.ok().flatten().map(Box::new);
        if let Some(page) = &mut self.page {
            if let Some(unloaded) = &mut page.unloaded {
                unloaded.asked = self.running.started.elapsed().as_secs_f64() * 1000.0 - unloaded.asked;
            }
            let view = event::of_page(page);
            console.happened(|| Event::Seen { test: self.running.id.clone(), view });
        }
    }

    /// Whether the test stopped in a way, and late enough, that carrying on from there is worth something.
    fn is_worth_keeping(&self) -> bool {
        let has_failed =
            self.is_ready && !self.errors.is_empty() && self.is_settled && !self.is_skipped && !self.running.should_fail.get();
        let saving = self.journal.as_ref().filter(|_| has_failed).and_then(|journal| journal.saving(true, self.body_start));
        saving.zip(self.worker.keep_after).is_some_and(|(saving, least)| saving >= least)
    }

    async fn leave_so_far(&mut self) {
        self.tell_outcome();
        let left = artifacts::leave_so_far(self.world(), &self.running).await;
        self.note(left);
    }

    /// Lets nothing count towards the test until it goes on.
    fn pause(&mut self) {
        self.status = if self.has_failed() { Status::Failed } else { Status::Passed };
        self.errors.extend(self.running.soft_errors.take());
        self.take_page_errors();
        *self.world().test.borrow_mut() = None;
    }

    fn take_page_errors(&mut self) {
        self.page_errors.extend(self.running.contexts.borrow().iter().flat_map(|context| context.errors.take()));
    }

    /// Runs the test again from where it stopped.
    async fn carry_on(&mut self, index: TestIndex) -> CarriedOn {
        let refused = |problem: String| CarriedOn { problem: Some(problem), result: None, stuck: false, repeated: None };
        if self.worker.live.is_some() {
            return self.step(index).await.unwrap_or_else(refused);
        }
        let (test, has_changed) = match self.find_changes().await {
            Ok(found) => found,
            Err(problem) => return refused(problem),
        };
        let Some(before) = self.journal.clone() else { return refused("it was not recorded".into()) };
        let (Some(resume), Some(saved)) = (before.resume_at(has_changed), before.saving(has_changed, self.body_start)) else {
            let connections = self.running.connections.borrow().clone();
            return refused(match connections.iter().find_map(|connection| connection.same_app(&self.worker.directory)) {
                Some(app) if !has_changed => format!("neither the test nor {app} has changed. Did you build it?"),
                _ if before.uses_plugins.get() => {
                    "the test uses a terminal, an app or another plugin, and only a page can be loaded again".into()
                }
                _ => "the test uses more than one page, and only one can be loaded again".into(),
            });
        };
        if self.worker.keep_after.is_none_or(|least| saved < least) {
            return refused("that is as quick as carrying on".into());
        }
        if before.entries.borrow()[..resume.keep].iter().any(|entry| entry.end.is_none()) {
            return refused("a step it did not wait for is still running".into());
        }
        if let Err(stop) = self.replace(test) {
            return refused(stop.message());
        }
        if let Err(stop) = artifacts::go_on(self.world(), &self.running).await {
            self.pause();
            return refused(stop.message());
        }

        // Going on for longer than it takes to get here again would be slower than starting over.
        let patience = Duration::from_secs_f64(before.patience(self.body_start) / 1000.0);
        let addresses: Vec<_> =
            before.entries.borrow().iter().filter_map(|entry| entry.page.clone()).map(|page| (page.url(), page)).collect();
        let (page, stored) = (resume.page.clone(), resume.stored.clone());
        let (world, chance, running) = (Rc::clone(self.world()), Rc::clone(&self.chance), Rc::clone(&self.running));
        let began = Rc::new(Cell::new(None));
        let starts = Rc::clone(&began);
        let go_live = Box::new(move || -> Local<()> {
            Box::pin(async move {
                chance.forget_rest();
                for (url, page) in addresses {
                    page.restore(url);
                }
                starts.set(Some(Instant::now()));
                if let Some(page) = page {
                    page.reload(&world, stored).await;
                }
            })
        });
        let repeated = (!has_changed).then(|| before.stopped_at().saturating_sub(resume.keep));
        let journal = before.go_on(running.started, resume, saved, go_live);
        let watching = {
            let (journal, running) = (Rc::clone(&journal), Rc::clone(&running));
            tokio::task::spawn_local(async move {
                const OFTEN: Duration = Duration::from_millis(20);
                while !journal.is_ahead.get() {
                    if began.get().is_some_and(|began: Instant| began.elapsed() > patience) {
                        return running.give_up(Stop::error("it got no further"));
                    }
                    sleep(OFTEN).await;
                }
            })
        };
        value::missed();
        self.run_body(Some(Rc::clone(&journal))).await;
        watching.abort();

        let is_ahead = journal.is_ahead.get();
        if is_ahead {
            self.examine().await;
        }
        let mut stuck = false;
        let problem = if !value::has_missed_nothing() {
            Some("it now uses something that only Node can run")
        } else if journal.diverged.get() || journal.is_replaying() {
            Some("the test changed before the step it stopped at")
        } else if !self.errors.is_empty() && !is_ahead && !journal.has_got_there() {
            Some("an earlier step failed when it was done again")
        } else if !self.errors.is_empty() && !is_ahead {
            stuck = journal.is_stuck();
            Some("it stopped at the same step again")
        } else {
            None
        };
        if let Some(problem) = problem {
            self.pause();
            return CarriedOn { stuck, repeated, ..refused(problem.to_owned()) };
        }
        // One that is still busy, or stopped somewhere odd, cannot be carried on a second time.
        let is_kept = self.is_worth_keeping();
        self.leave_so_far().await;
        self.pause();
        CarriedOn { problem: None, result: Some(self.result(index, is_kept)), stuck, repeated }
    }

    /// Does what the file of a live test says now, with the fixtures as the steps before left them.
    async fn step(&mut self, index: TestIndex) -> Result<CarriedOn, String> {
        let modules = &self.worker.world.modules;
        let file = Rc::clone(&self.test.place.file);
        if let Some(other) = modules.changed().iter().find(|path| **path != *file) {
            return Err(format!("{} changed", other.strip_prefix(&self.worker.directory).unwrap_or(other).display()));
        }
        modules.forget(&file);
        let done = |result| Ok(CarriedOn { problem: None, result: Some(result), stuck: false, repeated: None });
        let test = match self.worker.load(&file).await {
            Ok(tests) => tests.first().cloned().ok_or("the file has no test")?,
            Err(refusal) => {
                let errors = vec![refusal.into_failure()];
                return done(TestResult { errors, kept: true, ..result(index, Status::Failed, Duration::ZERO) });
            }
        };
        let before = Rc::clone(&self.running);
        self.replace(test).map_err(|stop| stop.message())?;
        let last_page = before.last_call.borrow().as_ref().map(|last| LastCall { page: Rc::clone(&last.page), target: None });
        *self.running.last_call.borrow_mut() = last_page;
        self.run_body(None).await;
        self.examine().await;
        self.pause();
        done(self.result(index, true))
    }

    /// Puts `test` in the place of the one that stopped, with everything around it as it was.
    fn replace(&mut self, test: Rc<Test>) -> Flow<()> {
        let limit = self.running.limit();
        let running = self.worker.running(self.worker.info(&test, &self.project, self.attempt, self.round, limit), limit);
        running.contexts.swap(&self.running.contexts);
        running.connections.swap(&self.running.connections);
        running.artifacts.take_over(&self.running.artifacts);
        self.running = Rc::clone(&running);
        self.test = test;
        self.errors.clear();
        self.page = None;
        self.views.clear();
        self.page_errors.clear();
        *self.world().test.borrow_mut() = Some(running);
        self.annotate()
    }

    /// The test to carry on with, and whether it is another one than before; or why there is none.
    async fn find_changes(&self) -> Result<(Rc<Test>, bool), String> {
        let modules = &self.worker.world.modules;
        let file = &*self.test.place.file;
        let changed = modules.changed();
        if let Some(other) = changed.iter().find(|path| *path != file) {
            return Err(format!("{} changed", other.strip_prefix(&self.worker.directory).unwrap_or(other).display()));
        }
        if changed.is_empty() {
            return Ok((Rc::clone(&self.test), false));
        }
        let position =
            self.worker.tests(file).await.ok().and_then(|tests| tests.iter().position(|test| Rc::ptr_eq(test, &self.test)));
        let around = |test: &Test, source: String| {
            let Value::Function(body) = &test.body else { return None };
            let span = body.function.span;
            Some((source.get(..span.start)?.to_owned(), source.get(span.end..)?.to_owned()))
        };
        let before = around(&self.test, modules.source(file));
        modules.forget(file);
        let tests = match self.worker.load(file).await {
            Ok(tests) => tests,
            Err(Refusal::Broken(failure)) => return Err(format!("the test file no longer loads: {}", failure.message)),
            Err(Refusal::Gaps(_)) => return Err("the test file now needs Node".to_owned()),
        };
        // Hooks, fixtures and helpers have already run as they were.
        let test = position.and_then(|position| tests.get(position));
        match test.filter(|test| before.is_some() && around(test, modules.source(file)) == before) {
            Some(test) => Ok((Rc::clone(test), true)),
            None => Err(format!(
                "{} changed outside of this test",
                file.strip_prefix(&self.worker.directory).unwrap_or(file).display()
            )),
        }
    }

    /// A list of `test.info()`.
    fn told(&self, name: &str) -> Vec<serde_json::Value> {
        let Value::List(list) = self.running.info.field(name) else { return Vec::new() };
        list.borrow().iter().filter_map(Value::to_json).collect()
    }

    /// What the test says about itself, and why its failure has no picture.
    fn annotations(&self) -> Vec<serde_json::Value> {
        let lacks =
            self.running.lacks_picture.get().map(|why| serde_json::json!({ "type": event::NO_PICTURE, "description": why }));
        self.told("annotations").into_iter().chain(lacks).collect()
    }

    /// What the test attached, with bodies in base64.
    fn attachments(&self) -> Vec<serde_json::Value> {
        let mut told = self.told("attachments");
        let Value::List(list) = self.running.info.field("attachments") else { return told };
        for (attachment, value) in told.iter_mut().zip(&*list.borrow()) {
            if let Some(body) = value.field("body").as_host::<Bytes>() {
                attachment["body"] = to_base64(&body.content()).into();
            }
        }
        told
    }

    fn result(&self, index: TestIndex, is_kept: bool) -> TestResult {
        let is_shown = self.status == Status::Failed || self.worker.live.is_some();
        TestResult {
            errors: self.errors.iter().map(failure).collect(),
            steps: self.running.timeline.steps(),
            phases: self.running.timeline.phases(),
            page_errors: if is_shown { self.page_errors.clone() } else { Vec::new() },
            page: self.page.clone().filter(|_| is_shown),
            views: if is_shown { self.views.clone() } else { Vec::new() },
            annotations: self.annotations(),
            attachments: self.attachments(),
            video_starts: super::artifacts::video_starts(&self.running),
            timeout: self.running.info.field("timeout").as_number().map(|limit| limit as u64),
            expected: self.running.info.field("expectedStatus").to_text(),
            is_final: self.running.is_final.get(),
            kept: is_kept,
            ..result(index, self.status, self.running.started.elapsed())
        }
    }

    /// Says in `test.info()` how it went so far.
    fn tell_outcome(&self) {
        let status = if self.is_skipped {
            "skipped"
        } else if self.has_failed() {
            "failed"
        } else {
            "passed"
        };
        self.running.tell("duration", self.running.elapsed().into());
        self.running.tell("status", status.into());
        if let Some(Stop::Thrown(error)) = self.errors.first() {
            self.running.tell("error", error.clone());
        }
        let soft = self.running.soft_errors.borrow();
        let errors = self.errors.iter().chain(&*soft).filter_map(|stop| match stop {
            Stop::Thrown(error) => Some(error.clone()),
            _ => None,
        });
        self.running.tell("errors", Value::list(errors.collect::<Vec<_>>()));
    }

    /// Runs what follows the test.
    async fn finish(&mut self, project: &Project) {
        *self.world().test.borrow_mut() = Some(Rc::clone(&self.running));
        self.tell_outcome();
        // Clean-up gets its own time, so a test that ran out still leaves nothing behind.
        let (own, general) = (self.running.limit(), project.timeout);
        let time = if own.is_zero() || general.is_zero() { Duration::ZERO } else { own.max(general) };
        self.running.allow_clean_up(time);
        self.world().line.doing(EVIDENCE.to_owned(), None);
        spend(self.world(), phase::EVIDENCE, None, artifacts::take_pictures(self.world(), &self.running)).await;
        if !self.is_skipped || self.is_ready {
            let suites = self.test.suites.iter().rev();
            let hooks: Vec<_> = suites.flat_map(|suite| suite.hooks.after_each.borrow().clone()).collect();
            for hook in hooks {
                let had_failed = self.has_failed();
                self.running.allow_clean_up(time);
                let outcome = self.guard(self.call(&hook, "afterEach hook", project)).await;
                self.note(outcome);
                if !had_failed && self.has_failed() && self.worker.world.console.is_followed() {
                    spend(self.world(), phase::EVIDENCE, None, glance::take_last(self.world(), &self.running)).await;
                }
            }
        }
        self.take_page_errors();
        self.tell_outcome();
        self.running.allow_clean_up(time);
        let torn_down = spend(self.world(), phase::ENGINE, None, self.pool.tear_down(self.world())).await;
        self.errors.extend(torn_down);
        self.world().line.doing(EVIDENCE.to_owned(), None);
        self.tell_outcome();
        spend(self.world(), phase::EVIDENCE, None, artifacts::take_pictures(self.world(), &self.running)).await;
        artifacts::settle_pictures(self.world(), &self.running);
        spend(self.world(), phase::EVIDENCE, None, artifacts::settle_trace(self.world(), &self.running)).await;
        self.errors.extend(self.running.soft_errors.take());

        let has_failed = !self.errors.is_empty();
        self.status = if has_failed {
            Status::Failed
        } else if self.is_skipped {
            Status::Skipped
        } else {
            Status::Passed
        };
        if self.running.should_fail.get() && self.status != Status::Skipped {
            if !has_failed {
                self.errors.push(Stop::error("Expected to fail, but passed"));
                self.status = Status::Failed;
            } else if !report::is_out_of_time(&self.errors[0].message()) {
                self.status = Status::Passed;
            }
        }
        *self.world().last_info.borrow_mut() = Some(self.running.info.clone());
        *self.world().test.borrow_mut() = None;
    }
}
