//! Finds tests and runs them, as the engine asks.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use everytest_language::Name;
use tokio::{sync::mpsc, time::timeout};

use super::{
    World,
    config::{self, Config, Patterns, Project},
    declare::{Hook, Order, Suite, Test, apply, info_members},
    fixtures::{Life, Pool, Table, UNSUPPORTED_OPTIONS},
    interpret::{call_and_wait, wanted_fixtures},
    modules::{self, Gap},
    steps::{RunningTest, record, tenths},
    value::{self, Fields, Flow, Stop, Value},
    values::unpack,
};
use crate::{
    Filter,
    worker::{Collected, Failure, FromWorker, LeftOver, LoadError, Location, PageView, Stage, Start, Status, TestIndex, TestResult, ToWorker},
    worker,
};

type Send = dyn Fn(FromWorker);

pub async fn work(world: Rc<World>, directory: PathBuf, mut jobs: mpsc::UnboundedReceiver<ToWorker>, send: impl Fn(FromWorker) + 'static) {
    let mut worker = Worker { pool: Pool::new(Life::Worker, None), world, directory, config: None, teardowns: Vec::new(), place: (0, 0) };
    while let Some(job) = jobs.recv().await {
        let outcome = match job {
            ToWorker::Start(start) => worker.start(start).await.map(|config| send(FromWorker::Ready(config))),
            ToWorker::Collect { filters, grep, grep_invert } => {
                worker.collect(&filters, grep.as_deref(), grep_invert.as_deref()).await.map(|collected| send(FromWorker::Collected(collected)))
            }
            ToWorker::Global { stage } => worker.global(stage).await.map(|env| send(FromWorker::GlobalDone { env })),
            ToWorker::Run { project, file, tests, attempt, .. } => {
                worker.run(project, &file, &tests, attempt, &send).await;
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
    for stop in worker.pool.tear_down(&worker.world).await {
        worker.world.console.error_line(format_args!("  ! {}", stop.message()));
    }
}

/// Why a file is not run.
enum Refusal {
    /// It may be fine, but uses what is not there yet.
    Gaps(Vec<String>),
    Broken(Failure),
}

impl From<Stop> for Refusal {
    fn from(stop: Stop) -> Self {
        match &stop {
            Stop::Thrown(Value::Error(error)) if error.is_gap => {
                let place = error.at.as_ref().map(|at| format!("{}:{}: ", at.file.display(), at.position.line)).unwrap_or_default();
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
    Failure { message: stop.message(), snippet: location.as_ref().and_then(snippet), location }
}

fn snippet(location: &Location) -> Option<String> {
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

/// Every file below a directory, in the order of their paths.
fn files(directory: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![directory.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if name == "node_modules" || name.to_string_lossy().starts_with(".git") {
                continue;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(entry.path()),
                Ok(_) => found.push(entry.path()),
                Err(_) => {}
            }
        }
    }
    found.sort_by(|a, b| a.as_os_str().cmp(b.as_os_str()));
    found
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
}

/// A suite whose tests run right now.
struct Open {
    suite: Rc<Suite>,
    is_entered: bool,
}

impl Worker {
    async fn start(&mut self, start: Start) -> Result<worker::Config, Refusal> {
        if let Value::Object(environment) = &self.world.environment {
            let own = [("TEST_WORKER_INDEX", start.worker_index), ("TEST_PARALLEL_INDEX", start.parallel_index)];
            let mut fields = environment.fields.borrow_mut();
            fields.extend(start.env.iter().map(|(name, value)| (Name::from(name.as_str()), value.as_str().into())));
            fields.extend(own.map(|(name, value)| (Name::from(name), value.to_string().into())));
        }
        self.place = (start.worker_index, start.parallel_index);
        let file = config::find(start.config.as_deref(), &self.directory)?;
        let value = match &file {
            _ if start.settled.is_some() => unpack(start.settled.as_ref()),
            Some(file) => {
                no_gaps(&self.world.modules.read(file)?)?;
                let exports = self.world.modules.exports(&self.world, file).await?;
                let config = exports.borrow().get("default").cloned();
                config.unwrap_or_default()
            }
            None => Value::object(Fields::new()),
        };
        let root = file.as_deref().and_then(Path::parent).unwrap_or(&self.directory);
        let config = config::settle(&value, root, start.isolate)?;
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
            let work = exports.borrow().get("default").cloned().unwrap_or_default();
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
        Ok(self.tests(file).await?)
    }

    async fn collect(&self, filters: &[Filter], grep: Option<&str>, grep_invert: Option<&str>) -> Result<Collected, Refusal> {
        let config = self.config();
        let pattern = |text: Option<&str>| Patterns::from_text(text);
        let (grep, grep_invert) = (pattern(grep)?, pattern(grep_invert)?);
        let mut left: Vec<LeftOver> = Vec::new();
        let mut errors: Vec<LoadError> = Vec::new();
        let mut chosen = Vec::new();
        for (index, project) in config.projects.iter().enumerate() {
            for path in files(&project.test_dir) {
                let shown = path.to_string_lossy();
                if !project.matches.match_any(&shown) || project.ignores.match_any(&shown) {
                    continue;
                }
                let local = path.strip_prefix(&config.root).unwrap_or(&path).to_string_lossy();
                let wanted: Vec<_> = filters.iter().filter(|filter| shown.contains(&filter.file)).collect();
                if !filters.is_empty() && wanted.is_empty() || errors.iter().any(|error| error.file == path) || left.iter().any(|left| left.file == path) {
                    continue;
                }
                let loaded = match self.load(&path).await {
                    Ok(tests) => tests.iter().try_for_each(|test| self.find_gaps(test, project)).map(|()| tests).map_err(Refusal::from),
                    refused => refused,
                };
                let tests = match loaded {
                    Ok(tests) => tests,
                    Err(Refusal::Broken(failure)) => {
                        errors.push(LoadError { file: path, failure });
                        continue;
                    }
                    Err(Refusal::Gaps(reasons)) => {
                        left.push(LeftOver { file: path, reasons });
                        continue;
                    }
                };
                let lines: Vec<_> = wanted.iter().filter_map(|filter| filter.line).collect();
                for (at, test) in tests.iter().enumerate() {
                    let titles = test.titles();
                    let full = format!("{} {local} {}", project.name, titles.join(" "));
                    let is_left_out = |only: &Patterns, never: &Patterns| {
                        (!only.is_empty() && !only.match_any(&full)) || never.match_any(&full)
                    };
                    if !lines.is_empty() && !lines.contains(&test.place.position.line)
                        || is_left_out(&project.grep, &project.grep_invert)
                        || is_left_out(&grep, &grep_invert)
                    {
                        continue;
                    }
                    let (key, serial) = group(test, project, at);
                    let described = worker::Test {
                        project: index,
                        file: path.clone(),
                        index: at,
                        titles,
                        line: test.place.position.line,
                        group: format!("{index}:{}:{key}", path.display()),
                        serial,
                        retries: test.setting(|suite| suite.retries.get()).unwrap_or(project.retries),
                    };
                    chosen.push((described, test.is_chosen()));
                }
            }
        }
        // It may have been fine in an earlier project.
        chosen.retain(|(test, _)| !left.iter().any(|left| left.file == test.file));
        let has_only = chosen.iter().any(|(_, is_chosen)| *is_chosen);
        let tests = chosen.into_iter().filter(|(_, is_chosen)| *is_chosen || !has_only).map(|(test, _)| test).collect();
        Ok(Collected { tests, errors, has_only, left })
    }

    /// Whether a test asks for something this worker cannot give it.
    fn find_gaps(&self, test: &Test, project: &Project) -> Flow<()> {
        let table = self.table(&test.layers, &test.suites, project)?;
        for name in UNSUPPORTED_OPTIONS {
            if !Pool::option(&table, name).is_nothing() {
                return Err(Stop::gap(format_args!("the option \"{name}\"")).at(|| test.place.clone()));
            }
        }
        let bodies = test.suites.iter().flat_map(|suite| {
            let hooks = &suite.hooks;
            let all = [&hooks.before_all, &hooks.before_each, &hooks.after_each, &hooks.after_all].map(|hooks| hooks.borrow().clone());
            all.into_iter().flatten().map(|hook| hook.body.clone())
        });
        for body in bodies.chain([test.body.clone()]) {
            for name in wanted_fixtures(&body)? {
                super::fixtures::check(&table, &name).map_err(|stop| stop.at(|| test.place.clone()))?;
            }
        }
        Ok(())
    }

    fn config(&self) -> Rc<Config> {
        self.config.clone().unwrap_or_else(|| {
            let nothing = Value::object(Fields::new());
            Rc::new(config::settle(&nothing, &self.directory, None).unwrap_or_else(|_| unreachable!("an empty config is a valid one")))
        })
    }

    fn table(&self, layers: &[Value], suites: &[Rc<Suite>], project: &Project) -> Flow<Table> {
        let uses: Vec<_> = suites.iter().flat_map(|suite| suite.uses.borrow().clone()).collect();
        self.world.tables.borrow_mut().resolve(layers, &project.options, &uses)
    }

    // --- running tests ---

    async fn run(&mut self, project: usize, file: &Path, tests: &[TestIndex], attempt: u32, send: &Send) {
        let project = Rc::clone(&self.config().projects[project]);
        *self.world.project.borrow_mut() = Some(Rc::clone(&project));
        let all = match self.load(file).await {
            Ok(all) => all,
            Err(Refusal::Gaps(reasons)) => return send(FromWorker::Untranslatable { reasons }),
            Err(Refusal::Broken(failure)) => {
                let failed = TestResult { errors: vec![failure], ..result(tests[0], Status::Failed, Duration::ZERO) };
                send(FromWorker::End(failed));
                return send(FromWorker::Done { remaining: tests[1..].to_vec(), failed: true, kept: false });
            }
        };
        let mut open: Vec<Open> = Vec::new();
        value::missed();
        for (position, index) in tests.iter().enumerate() {
            let test = &all[*index];
            let shared = open.iter().zip(&test.suites).take_while(|(open, suite)| Rc::ptr_eq(&open.suite, suite)).count();
            self.leave(&mut open, shared, &project).await;
            open.extend(test.suites[shared..].iter().map(|suite| Open { suite: Rc::clone(suite), is_entered: false }));

            send(FromWorker::Begin { index: *index });
            let mut result = self.run_test(*index, test, &project, attempt, &mut open).await;
            // After a failure the engine carries on in a fresh worker, as leftovers could spoil the rest.
            if position == tests.len() - 1 || result.status == Status::Failed {
                let errors = self.leave(&mut open, 0, &project).await;
                if !errors.is_empty() {
                    result.status = Status::Failed;
                    result.errors.extend(errors.iter().map(failure));
                }
            }
            let reasons = value::missed();
            if !reasons.is_empty() {
                // Whatever came of it says nothing about the test.
                self.leave(&mut open, 0, &project).await;
                self.pool.tear_down(&self.world).await;
                return send(FromWorker::Untranslatable { reasons });
            }
            let has_failed = result.status == Status::Failed;
            send(FromWorker::End(result));
            if has_failed {
                self.pool.tear_down(&self.world).await;
                return send(FromWorker::Done { remaining: tests[position + 1..].to_vec(), failed: true, kept: false });
            }
        }
        send(FromWorker::Done { remaining: Vec::new(), failed: false, kept: false });
    }

    /// Leaves suites until `keep` are open.
    async fn leave(&self, open: &mut Vec<Open>, keep: usize, project: &Project) -> Vec<Stop> {
        let mut errors = Vec::new();
        while open.len() > keep {
            let Some(Open { suite, is_entered: true }) = open.pop() else { continue };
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
        let own = self.world.test().map(|test| test.info.clone());
        let info = own.unwrap_or_else(|| Value::object(self.common_info(project)));
        let pool = Pool::new(Life::Hook, Some(Rc::clone(&self.pool)));
        let before = self.world.table.replace(Some(Rc::clone(&table)));
        let outcome = record(&self.world, || title.to_owned(), "hook", pool.call(&self.world, &hook.body, &table, &info)).await;
        let errors = pool.tear_down(&self.world).await;
        *self.world.table.borrow_mut() = before;
        outcome?;
        errors.into_iter().next().map_or(Ok(()), Err)
    }

    fn common_info(&self, project: &Project) -> Fields {
        let mut fields = Fields::from_iter([
            (Name::from("project"), config::describe(project)),
            ("workerIndex".into(), self.place.0.into()),
            ("parallelIndex".into(), self.place.1.into()),
            ("annotations".into(), Value::list([])),
            ("attachments".into(), Value::list([])),
            ("errors".into(), Value::list([])),
        ]);
        fields.extend(info_members());
        fields
    }

    /// What `test.info()` gives.
    fn info(&self, test: &Test, project: &Project, attempt: u32, limit: Duration) -> Value {
        let titles = test.titles();
        let file = test.place.file.strip_prefix(&project.test_dir).unwrap_or(&test.place.file).display().to_string();
        let slug = format!("{}-{}", test.place.file.file_name().unwrap_or_default().to_string_lossy(), titles.join("-"));
        let mut folder = String::new();
        for character in slug.chars().take(100) {
            if character.is_ascii_alphanumeric() || character == '_' { folder.push(character) } else if !folder.ends_with('-') { folder.push('-') }
        }
        let output = project.output_dir.join(folder);
        let folder = output.clone();
        let output_path = Value::pure("outputPath", move |parts| {
            let path = parts.iter().fold(folder.clone(), |path, part| path.join(part.to_text()));
            Ok(path.display().to_string().into())
        });
        let mut fields = self.common_info(project);
        fields.extend([
            (Name::from("title"), test.title.as_str().into()),
            ("titlePath".into(), Value::list([file].into_iter().chain(titles).map(Value::from))),
            ("file".into(), test.place.file.display().to_string().into()),
            ("line".into(), f64::from(test.place.position.line).into()),
            ("column".into(), f64::from(test.place.position.column).into()),
            ("retry".into(), f64::from(attempt).into()),
            ("timeout".into(), (limit.as_secs_f64() * 1000.0).into()),
            ("outputDir".into(), output.display().to_string().into()),
            ("outputPath".into(), output_path),
            ("expectedStatus".into(), "passed".into()),
        ]);
        Value::object(fields)
    }

    async fn run_test(&self, index: TestIndex, test: &Rc<Test>, project: &Rc<Project>, attempt: u32, open: &mut [Open]) -> TestResult {
        let limit = test.setting(|suite| suite.timeout.get()).unwrap_or(project.timeout);
        let running = RunningTest::new(self.info(test, project, attempt, limit), limit);
        let table = match self.table(&test.layers, &test.suites, project) {
            Ok(table) => table,
            Err(stop) => return TestResult { errors: vec![failure(&stop)], ..result(index, Status::Failed, Duration::ZERO) },
        };
        *self.world.test.borrow_mut() = Some(Rc::clone(&running));
        *self.world.table.borrow_mut() = Some(Rc::clone(&table));
        let mut attempt = Attempt { worker: self, test, running, table, pool: Pool::new(Life::Test, Some(Rc::clone(&self.pool))), errors: Vec::new(), is_skipped: false };

        let is_ready = attempt.guard(attempt.set_up(project, open)).await;
        let is_ready = attempt.note(is_ready);
        if is_ready {
            let body = attempt.guard(async { attempt.pool.call(&self.world, &test.body, &attempt.table, &attempt.running.info).await.map(drop) }).await;
            attempt.note(body);
        }
        let page = attempt.examine().await;
        let result = attempt.finish(index, project, is_ready, page).await;
        *self.world.test.borrow_mut() = None;
        result
    }
}

/// Tests that must stay together and in order: a file, unless it runs in parallel.
fn group(test: &Test, project: &Project, index: usize) -> (String, bool) {
    if let Some(depth) = test.suites.iter().position(|suite| suite.order.get() == Some(Order::Serial)) {
        let titles: Vec<_> = test.suites[..=depth].iter().map(|suite| suite.title.as_str()).filter(|title| !title.is_empty()).collect();
        return (format!("serial:{}:{}", depth + 1, titles.join(">")), true);
    }
    let order = test.setting(|suite| suite.order.get());
    let is_parallel = order == Some(Order::Parallel) || (order.is_none() && project.is_fully_parallel);
    (if is_parallel { format!("test:{index}") } else { "file".to_owned() }, false)
}

fn result(index: TestIndex, status: Status, duration: Duration) -> TestResult {
    TestResult {
        index,
        status,
        duration: tenths(duration),
        errors: Vec::new(),
        steps: Vec::new(),
        page_errors: Vec::new(),
        page: None,
        kept: false,
    }
}

/// One run of one test.
struct Attempt<'w> {
    worker: &'w Worker,
    test: &'w Rc<Test>,
    running: Rc<RunningTest>,
    table: Table,
    pool: Rc<Pool>,
    errors: Vec<Stop>,
    is_skipped: bool,
}

impl Attempt<'_> {
    fn world(&self) -> &Rc<World> {
        &self.worker.world
    }

    /// Runs a part of the test for as long as the test may take.
    async fn guard(&self, work: impl Future<Output = Flow<()>>) -> Flow<()> {
        tokio::select! {
            biased;
            outcome = work => outcome,
            reason = self.running.over() => Err(reason),
        }
    }

    /// Remembers how a part went, and answers whether the test can go on.
    fn note(&mut self, outcome: Flow<()>) -> bool {
        match outcome {
            Ok(()) => return true,
            Err(Stop::Skipped) => self.is_skipped = true,
            Err(stop) => self.errors.push(stop),
        }
        false
    }

    async fn set_up(&self, project: &Project, open: &mut [Open]) -> Flow<()> {
        let marks = self.test.suites.iter().flat_map(|suite| suite.marks.borrow().clone());
        for mark in marks.chain(self.test.mark) {
            apply(mark, &self.running)?;
        }
        let info = &self.running.info;
        for suite in &self.test.suites {
            let conditions = suite.conditions.borrow().clone();
            for condition in conditions {
                let table = self.worker.table(&condition.layers, &self.test.suites, project)?;
                if self.pool.call(self.world(), &condition.holds, &table, info).await?.is_true() {
                    apply(condition.mark, &self.running)?;
                }
            }
        }
        for depth in 0..open.len() {
            if std::mem::replace(&mut open[depth].is_entered, true) {
                continue;
            }
            let suites: Vec<_> = open[..=depth].iter().map(|open| Rc::clone(&open.suite)).collect();
            let hooks = suites[depth].hooks.before_all.borrow().clone();
            for hook in hooks {
                self.worker.run_hook(&hook, "beforeAll hook", project, &suites).await?;
            }
        }
        self.pool.set_up_automatic(self.world(), &self.table, info).await?;
        for suite in &self.test.suites {
            let hooks = suite.hooks.before_each.borrow().clone();
            for hook in hooks {
                self.call(&hook, project).await?;
            }
        }
        Ok(())
    }

    async fn call(&self, hook: &Hook, project: &Project) -> Flow<()> {
        let table = self.worker.table(&hook.layers, &self.test.suites, project)?;
        self.pool.call(self.world(), &hook.body, &table, &self.running.info).await.map(drop)
    }

    fn has_failed(&self) -> bool {
        !self.errors.is_empty() || !self.running.soft_errors.borrow().is_empty()
    }

    /// Looks at the page while it still shows what went wrong.
    async fn examine(&self) -> Option<Box<PageView>> {
        if !self.has_failed() || self.is_skipped {
            return None;
        }
        let last = self.running.last_call.borrow().clone()?;
        timeout(Duration::from_secs(2), last.page.look(self.world(), last.target)).await.ok().flatten().map(Box::new)
    }

    /// Runs what follows the test and answers how everything went.
    async fn finish(mut self, index: TestIndex, project: &Project, is_ready: bool, page: Option<Box<PageView>>) -> TestResult {
        if let Value::Object(info) = &self.running.info {
            let status = if self.is_skipped { "skipped" } else if self.has_failed() { "failed" } else { "passed" };
            let mut info = info.fields.borrow_mut();
            info.insert("status".into(), status.into());
            if let Some(Stop::Thrown(error)) = self.errors.first() {
                info.insert("error".into(), error.clone());
            }
        }
        // Clean-up gets its own time, so a test that ran out still leaves nothing behind.
        self.running.set_limit(self.running.started.elapsed() + project.timeout);
        if !self.is_skipped || is_ready {
            for suite in self.test.suites.iter().rev() {
                let hooks = suite.hooks.after_each.borrow().clone();
                for hook in hooks {
                    let outcome = self.call(&hook, project).await;
                    self.note(outcome);
                }
            }
        }
        let contexts = self.running.contexts.take();
        let page_errors: Vec<_> = contexts.iter().flat_map(|context| context.errors.take()).collect();
        self.errors.extend(self.pool.tear_down(self.world()).await);
        self.errors.extend(self.running.soft_errors.take());

        let has_failed = !self.errors.is_empty();
        let mut status = if has_failed { Status::Failed } else if self.is_skipped { Status::Skipped } else { Status::Passed };
        if self.running.should_fail.get() && status != Status::Skipped {
            if has_failed {
                self.errors.clear();
                status = Status::Passed;
            } else {
                self.errors.push(Stop::error("Expected to fail, but passed"));
                status = Status::Failed;
            }
        }
        let is_failure = status == Status::Failed;
        TestResult {
            errors: self.errors.iter().map(failure).collect(),
            steps: self.running.timeline.steps(),
            page_errors: if is_failure { page_errors } else { Vec::new() },
            page: page.filter(|_| is_failure),
            ..result(index, status, self.running.started.elapsed())
        }
    }
}
