//! A worker for test files whose plugin runs them itself. It says how each test went; what runs, how often, and what counts as
//! passed is decided here as for any other.

use std::{
    collections::VecDeque,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

use everytest_protocol::{
    Method, PluginError, SECRET, SessionId,
    format::{
        BEGAN, Batch, Began, CARRY_ON, CarriedOn, ENDED, Ended, HAPPENED, Happened, KIND, PRINTED, Printed, RUN, Station, Step,
        Turn as Asked, USE, USED, Used, Worker as Place,
    },
    from_json,
};
use tokio::{
    sync::{mpsc, oneshot},
    time::{sleep_until, timeout},
};

use crate::{
    formats::{self, Runner},
    native::snippet,
    output::{Console, Output},
    plugin::{Event, Plugin},
    plugins::Plugins,
    worker::{
        self, Call, Failure, FromWorker, Inbox, Location, Notice, Outbox, PageView, Start, Status, TestResult, ToWorker, Turn,
        WorkerId,
    },
};

/// How long a plugin has to open, and to end.
const PATIENCE: Duration = Duration::from_secs(60);
const GOODBYE: Duration = Duration::from_secs(10);

/// How much longer than its time a test may take before the plugin counts as stuck.
const GRACE: Duration = Duration::from_secs(5);

pub fn launch(
    id: WorkerId,
    runner: Arc<Runner>,
    plugins: Arc<Plugins>,
    inbox: Inbox,
    console: Console,
) -> (Outbox, oneshot::Receiver<()>) {
    let (outbox, mail) = mpsc::unbounded_channel();
    let (finished, is_finished) = oneshot::channel();
    let desk = Desk { id, runner, outbox: outbox.clone(), plugins, inbox, console };
    tokio::spawn(async move {
        desk.work(mail).await;
        desk.plugins.release(id);
        let _ = desk.inbox.send((id, Notice::Exited));
        let _ = finished.send(());
    });
    (outbox, is_finished)
}

struct Desk {
    id: WorkerId,
    runner: Arc<Runner>,
    outbox: Outbox,
    plugins: Arc<Plugins>,
    inbox: Inbox,
    console: Console,
}

struct Running {
    plugin: Plugin,
    session: SessionId,
    events: mpsc::UnboundedReceiver<Event>,
}

/// Why nothing more can be asked of a plugin.
struct Lost;

impl Desk {
    async fn work(&self, mut mail: mpsc::UnboundedReceiver<ToWorker>) {
        let Some(ToWorker::Start(start)) = mail.recv().await else { return };
        let mut running = match self.open(start).await {
            Ok(running) => running,
            Err(problem) => {
                let message = format!("the plugin {}: {problem}", self.runner.name);
                return self.send(FromWorker::Broken(Failure { message, location: None, snippet: None }));
            }
        };
        self.send(FromWorker::Up);
        while let Some(message) = mail.recv().await {
            let done = match message {
                ToWorker::Run { file, tests, limits, keep, .. } => {
                    self.run(&mut running, &mut mail, &file, &tests, &limits, keep).await
                }
                ToWorker::CarryOn { .. } => self.carry_on(&mut running, &mut mail).await,
                ToWorker::Stop {} => break,
                _ => Ok(()),
            };
            if done.is_err() {
                running.plugin.kill();
                return;
            }
        }
        running.plugin.tell(Method::Close, running.session);
        if !running.plugin.hang_up(GOODBYE).await {
            self.console.error_line(format_args!("  ! the plugin {} did not end, and was ended", self.runner.name));
        }
    }

    async fn open(&self, start: Start) -> Result<Running, String> {
        let name = &self.runner.name;
        let plugin = Plugin::start(&self.runner.program, name).await.map_err(|error| error.to_string())?;
        if !plugin.manifest.kinds.iter().any(|kind| kind == KIND) {
            return Err(format!("its `kinds` do not have \"{KIND}\""));
        }
        let station = Station {
            directory: self.runner.directory.clone(),
            options: self.runner.options.clone(),
            env: start.env.into_iter().collect(),
            worker: Place { index: start.worker_index, parallel_index: start.parallel_index },
        };
        let opened = timeout(PATIENCE, plugin.open(&station)).await;
        let opened = opened.map_err(|_| format!("`open` was not answered in {} s", PATIENCE.as_secs()))?;
        let (session, events) = opened.map_err(|error| error.message)?;
        Ok(Running { plugin, session, events })
    }

    fn send(&self, message: FromWorker) {
        let _ = self.inbox.send((self.id, Notice::Message(Box::new(message.with_output(&self.console)))));
    }

    /// Has the plugin run `tests`, and takes its word for no more than how each of them went.
    async fn run(
        &self,
        running: &mut Running,
        mail: &mut mpsc::UnboundedReceiver<ToWorker>,
        file: &Path,
        tests: &[Turn],
        limits: &[(u64, u32)],
        keep: bool,
    ) -> Result<(), Lost> {
        let goes_on = formats::goes_on(file);
        let keep = keep && !goes_on;
        let turns = tests.iter().zip(limits).map(|(turn, (timeout, retries))| Asked {
            index: turn.index,
            attempt: turn.attempt,
            retries: if goes_on { retries.saturating_sub(turn.attempt) } else { 0 },
            timeout: *timeout,
        });
        let batch = Batch { file: file.to_owned(), tests: turns.collect(), keep };
        let mut pending: VecDeque<Asked> = batch.tests.iter().copied().collect();
        let mut has_begun = false;
        let mut since = Instant::now();
        let (mut has_failed, mut is_kept) = (false, false);

        let asked = running.plugin.send(Method::Call, Some(running.session), Some(RUN), &batch).map_err(|_| Lost)?;
        tokio::pin!(asked);
        let mut answer = None;
        loop {
            let allowed = pending.front().map_or(0, |turn| turn.timeout);
            let is_over = has_failed || pending.is_empty();
            let patience = if is_over { PATIENCE } else { Duration::from_millis(allowed) + GRACE };
            let event = if answer.is_some() {
                // All that it said before its answer is here by now.
                let Ok(event) = running.events.try_recv() else { break };
                event
            } else {
                tokio::select! {
                biased;
                event = running.events.recv() => match event {
                    Some(event) => event,
                    None => return Err(Lost),
                },
                answered = &mut asked => {
                    answer = Some(answered.map_err(|_| Lost)?);
                    continue;
                }
                message = mail.recv() => match message {
                    Some(ToWorker::Stop {}) | None => return Err(Lost),
                    Some(message) => { self.hand_over(running, message); continue }
                },
                () = sleep_until((since + patience).into()), if is_over || allowed > 0 => {
                    if is_over {
                        let remaining = pending.into_iter().map(given).collect();
                        self.send(FromWorker::Done { remaining, failed: has_failed, kept: false });
                        return Err(Lost);
                    }
                    let message = format!("Test timeout of {allowed}ms exceeded, and {} did not stop it", self.runner.name);
                    if !has_begun && let Some(turn) = pending.front() {
                        self.send(FromWorker::Begin { index: turn.index });
                    }
                    self.give_up(&mut pending, since, message);
                    // It is still at it, and nothing more can be asked of it.
                    return Err(Lost);
                }
                }
            };
            let (name, data) = event;
            match name.as_str() {
                BEGAN => {
                    let index = from_json(data.as_deref()).map(|Began { index }| index);
                    // Anything else was not asked for, or is over.
                    if !has_failed
                        && !has_begun
                        && index.is_ok_and(|index| pending.front().is_some_and(|turn| turn.index == index))
                    {
                        has_begun = true;
                        since = Instant::now();
                        self.send(FromWorker::Begin { index: pending[0].index });
                    }
                }
                ENDED => {
                    let ended = match from_json::<Ended>(data.as_deref()) {
                        Ok(ended) => ended,
                        Err(error) => {
                            self.console.error_line(format_args!(
                                "  ! {} sent an `{ENDED}` that cannot be read: {error}",
                                self.runner.name
                            ));
                            continue;
                        }
                    };
                    if !has_begun || pending.front().is_none_or(|turn| turn.index != ended.index) {
                        continue;
                    }
                    has_begun = false;
                    since = Instant::now();
                    let result = self.result(ended);
                    let is_failure = result.status == Status::Failed;
                    match pending.front_mut() {
                        Some(turn) if is_failure && turn.retries > 0 => turn.retries -= 1,
                        _ => drop(pending.pop_front()),
                    }
                    has_failed = is_failure && !goes_on;
                    is_kept = result.kept && keep && has_failed;
                    self.send(FromWorker::End(Box::new(result)));
                }
                _ => self.other(&name, data.as_deref()),
            }
        }
        if !has_failed && let Some(turn) = pending.front() {
            let message = match answer {
                Some(Err(PluginError { message, .. })) => message,
                _ => format!("{} did not say how this test ended", self.runner.name),
            };
            if !has_begun {
                self.send(FromWorker::Begin { index: turn.index });
            }
            self.give_up(&mut pending, since, message);
            return Ok(());
        }
        let remaining = pending.into_iter().map(given).collect();
        self.send(FromWorker::Done { remaining, failed: has_failed, kept: is_kept });
        Ok(())
    }

    /// The first of the tests failed without the plugin saying so, and the others did not run.
    fn give_up(&self, pending: &mut VecDeque<Asked>, since: Instant, message: String) {
        let Some(turn) = pending.pop_front() else { return };
        let errors = vec![everytest_protocol::format::Problem { message, ..Default::default() }];
        let duration = since.elapsed().as_secs_f64() * 1000.0;
        let ended = Ended { index: turn.index, status: "failed".into(), duration, errors, ..Ended::default() };
        self.send(FromWorker::End(Box::new(self.result(ended))));
        let remaining = pending.drain(..).map(given).collect();
        self.send(FromWorker::Done { remaining, failed: true, kept: false });
    }

    async fn carry_on(&self, running: &mut Running, mail: &mut mpsc::UnboundedReceiver<ToWorker>) -> Result<(), Lost> {
        let nothing = serde_json::json!({});
        let asked = running.plugin.send(Method::Call, Some(running.session), Some(CARRY_ON), &nothing).map_err(|_| Lost)?;
        tokio::pin!(asked);
        let answer = loop {
            tokio::select! {
                biased;
                event = running.events.recv() => match event {
                    Some((name, data)) => self.other(&name, data.as_deref()),
                    None => return Err(Lost),
                },
                answer = &mut asked => break answer.map_err(|_| Lost)?,
                message = mail.recv() => match message {
                    Some(ToWorker::Stop {}) | None => return Err(Lost),
                    Some(message) => self.hand_over(running, message),
                },
            }
        };
        let answer = answer.and_then(|answer| from_json::<CarriedOn>(answer.as_deref()));
        let CarriedOn { problem, result, stuck } =
            answer.unwrap_or_else(|error| CarriedOn { problem: Some(error.message), ..CarriedOn::default() });
        let result = result.map(|ended| self.result(ended));
        let problem = problem.or_else(|| result.is_none().then(|| format!("{} did not say how it went", self.runner.name)));
        self.send(FromWorker::CarriedOn(Box::new(worker::CarriedOn { problem, result, stuck, repeated: None })));
        Ok(())
    }

    /// What other plugins answered, or have to say.
    fn hand_over(&self, running: &Running, message: ToWorker) {
        let (plugin, session) = (&running.plugin, Some(running.session));
        // Nobody waits for the answer: there is nothing to do about a plugin that does not want to know.
        let _ = match message {
            ToWorker::Reply { id, result, error, .. } => {
                plugin.send(Method::Call, session, Some(USED), &Used { id, result, error })
            }
            ToWorker::Event { plugin: from, session: its, event, data } => {
                plugin.send(Method::Call, session, Some(HAPPENED), &Happened { plugin: from, session: its, event, data })
            }
            _ => return,
        };
    }

    fn other(&self, name: &str, data: Option<&serde_json::value::RawValue>) {
        match name {
            PRINTED => {
                if let Ok(Printed { text }) = from_json(data) {
                    self.console.told(Output::Out(text));
                }
            }
            SECRET => {
                if let Ok(secret) = from_json::<String>(data) {
                    self.console.mask().add(&secret);
                }
            }
            USE => match from_json::<Call>(data) {
                Ok(call) => self.plugins.call(self.id, &self.outbox, call, &self.console),
                Err(error) => {
                    self.console.error_line(format_args!("  ! {} sent a `{USE}` that cannot be read: {error}", self.runner.name));
                }
            },
            _ => {}
        }
    }

    fn result(&self, ended: Ended) -> TestResult {
        let Ended { index, status, duration, errors, steps, page, attachments, kept } = ended;
        let failures = errors.into_iter().map(|problem| {
            let place = problem.file.filter(|_| problem.line > 0);
            let location = place.map(|file| Location { file, line: problem.line, column: problem.column.max(1) });
            Failure { snippet: location.as_ref().and_then(snippet), message: problem.message, location }
        });
        let mut errors: Vec<_> = failures.collect();
        let status = match status.as_str() {
            _ if !errors.is_empty() => Status::Failed,
            "passed" => Status::Passed,
            "skipped" => Status::Skipped,
            other => {
                let name = &self.runner.name;
                let message = match other {
                    "failed" => format!("{name} says that this test failed, and not why"),
                    _ => format!("{name} says that this test is \"{other}\", which is none of passed, failed and skipped"),
                };
                errors.push(Failure { message, location: None, snippet: None });
                Status::Failed
            }
        };
        let page = page.filter(|_| status == Status::Failed).map(|page| {
            Box::new(PageView {
                url: String::new(),
                title: String::new(),
                unloaded: None,
                missing: false,
                covered: None,
                similar: Vec::new(),
                outline: page.lines().map(ToOwned::to_owned).collect(),
                focus: None,
                areas: Vec::new(),
                similar_areas: Vec::new(),
                size: None,
            })
        });
        TestResult {
            index,
            status,
            duration,
            errors,
            steps: steps.into_iter().map(step).collect(),
            phases: Vec::new(),
            page_errors: Vec::new(),
            page,
            views: Vec::new(),
            annotations: Vec::new(),
            attachments,
            video_starts: Vec::new(),
            said: Vec::new(),
            timeout: None,
            expected: if status == Status::Skipped { "skipped" } else { "passed" }.to_owned(),
            is_final: false,
            tries_again: false,
            is_told: false,
            kept,
        }
    }
}

fn given(turn: Asked) -> Turn {
    Turn { index: turn.index, attempt: turn.attempt }
}

fn step(Step { title, start, duration, error, steps }: Step) -> worker::Step {
    worker::Step {
        title,
        kind: "test.step".to_owned(),
        start,
        duration,
        error,
        kept: false,
        unfinished: false,
        location: None,
        phases: Vec::new(),
        steps: steps.into_iter().map(step).collect(),
    }
}
