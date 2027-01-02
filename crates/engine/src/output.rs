//! What a run prints. It may end up in another process, so nothing here writes to our own stdout.

use std::{
    collections::HashMap,
    mem::take,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    time::{Duration, Instant, SystemTime},
};

use everytest_protocol::{event::RUNS, mask::Mask, report::Closing};
use serde::{Deserialize, Serialize};
use tokio::{sync::mpsc, time::timeout};

use crate::{
    Error, Event, Options, Result, event,
    record::Record,
    report::{Known, Run, Told},
    secrets::Secrets,
    worker::Follow,
};

/// How long a run that is over waits until all of it is kept.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    Out(String),
    Err(String),
    Event(Box<Event>),
    /// The folder that this run is kept in, if [`Options::tells_where`].
    Kept(PathBuf),
    /// How a test went, if this is one of several machines that share a run. Without a `run` it got no next try.
    Ran {
        name: String,
        run: Option<Box<Run>>,
        is_over: bool,
    },
    /// The first `lines` of the list of what such a machine runs are done. `workers` is how many tests it runs at once.
    Idle {
        workers: usize,
        lines: usize,
        now: SystemTime,
    },
}

impl Output {
    fn clean(&mut self, mask: &Mask) {
        match self {
            Self::Out(text) | Self::Err(text) => mask.clean(text),
            Self::Event(event) => event::clean(event, mask),
            Self::Kept(_) | Self::Ran { .. } | Self::Idle { .. } => {}
        }
    }

    /// Writes this to our own stdout or stderr. An event is a line of JSON.
    pub fn print(&self) {
        match self {
            Self::Out(text) => print!("{text}"),
            Self::Err(text) => eprint!("{text}"),
            Self::Event(event) => println!("{}", serde_json::to_string(event).unwrap_or_default()),
            Self::Kept(_) | Self::Ran { .. } | Self::Idle { .. } => {}
        }
    }
}

/// Where output goes right now. Workers outlive runs, so each run points it at its own reader.
#[derive(Clone, Default)]
pub struct Console {
    shared: Arc<Shared>,
    /// The worker that prints here.
    worker: Option<usize>,
    /// The test that does, if what it prints says so itself.
    test: Option<String>,
}

#[derive(Default)]
struct Shared {
    reader: Mutex<Option<mpsc::UnboundedSender<Output>>>,
    secrets: Mutex<Secrets>,
    /// Whether what tests print is left out.
    is_quiet: AtomicBool,
    /// Whether the reader wants events.
    is_watched: AtomicBool,
    /// Whether anyone wants events.
    is_followed: AtomicBool,
    /// Whether the reader wants to hear of steps that seem stuck.
    wants_hints: AtomicBool,
    /// Whether they are to have a picture of the screen after every step.
    is_pictured: AtomicBool,
    /// Keeps the run.
    record: Mutex<Option<Record>>,
    /// Where it does.
    folder: Mutex<Option<PathBuf>>,
    /// What there is to say about the run, once that is known.
    known: Mutex<Known>,
    /// The reports that plugins write.
    reports: Mutex<Vec<Told>>,
    /// When the run began, and the root of its project.
    run: Mutex<Option<(Instant, PathBuf)>>,
    /// What the tests of each worker printed since it was asked last.
    told: Mutex<HashMap<usize, Vec<Output>>>,
    /// The test that each worker has, or had last.
    running: Mutex<HashMap<usize, String>>,
    /// Requests that may have something in them of which nobody knows yet whether it is a secret.
    held: Mutex<Vec<Event>>,
    mask: Mutex<Mask>,
    /// Whether tests stop before each step.
    is_debugged: AtomicBool,
    /// What somebody at the terminal enters there, once it was asked for.
    answers: tokio::sync::Mutex<Option<mpsc::UnboundedReceiver<String>>>,
}

impl Console {
    pub fn connect(&self, reader: Option<mpsc::UnboundedSender<Output>>) {
        *self.shared.reader.lock().unwrap() = reader;
    }

    /// From now on these are not printed.
    pub fn keep(&self, secrets: Secrets) {
        *self.shared.secrets.lock().unwrap() = secrets;
    }

    /// Hides the secrets in what a run left, and says where that did not work.
    pub fn clean(&self, places: &[PathBuf]) {
        let left = self.shared.secrets.lock().unwrap().hide_in(places);
        for path in left {
            self.error_line(format_args!("  ! {} may have a secret in it, and could not be cleaned", path.display()));
        }
    }

    /// `error` without what nobody should read.
    pub fn cleaned(&self, error: Error) -> Error {
        let mut error = error.cleaned(&self.mask());
        if let Error::Setup(said) | Error::Io { context: said, .. } = &mut error {
            *said = self.shared.secrets.lock().unwrap().hide(said).into_owned();
        }
        error
    }

    /// What nobody should read. Everything that is written goes through it.
    pub fn mask(&self) -> MutexGuard<'_, Mask> {
        self.shared.mask.lock().unwrap()
    }

    pub fn send(&self, mut output: Output) {
        output.clean(&self.mask());
        self.send_document(output);
    }

    /// The same for what is made of clean parts, and a program is to read.
    pub fn send_document(&self, output: Output) {
        let output = {
            let secrets = self.shared.secrets.lock().unwrap();
            match output {
                Output::Out(text) => Output::Out(secrets.hide(&text).into_owned()),
                Output::Err(text) => Output::Err(secrets.hide(&text).into_owned()),
                output => output,
            }
        };
        if self.is_followed()
            && let Output::Out(text) | Output::Err(text) = &output
        {
            self.printed(text, matches!(output, Output::Err(_)));
        }
        if !self.is_watched() || self.wants_hints() {
            self.tell(output);
        }
    }

    /// Tells the machine that makes the report how a test went, or that it got no next try.
    pub fn ran(&self, name: String, run: Option<Run>, is_over: bool) {
        let run = run.map(|run| Box::new(self.shared.secrets.lock().unwrap().hide_all(run)));
        self.tell(Output::Ran { name, run, is_over });
    }

    /// Tells it that everything it gave is done.
    pub fn idle(&self, workers: usize, lines: usize) {
        self.tell(Output::Idle { workers, lines, now: SystemTime::now() });
    }

    fn printed(&self, text: &str, is_error: bool) {
        let running = || self.worker.and_then(|worker| self.shared.running.lock().unwrap().get(&worker).cloned());
        let test = self.test.clone().or_else(running);
        self.share(Event::Printed { text: text.to_owned(), is_error, test });
    }

    fn tell(&self, output: Output) {
        if let Some(reader) = &*self.shared.reader.lock().unwrap() {
            let _ = reader.send(output);
        }
    }

    /// The same for one worker.
    pub fn of(&self, worker: usize) -> Self {
        Self { worker: Some(worker), ..self.clone() }
    }

    /// From here on the output like `kind` is of `test`. What came before belongs to no test.
    pub fn turn_to(&mut self, test: &str, kind: &impl Fn(String) -> Output) {
        self.test = Some(test.to_owned());
        let kind = std::mem::discriminant(&kind(String::new()));
        let mut told = self.shared.told.lock().unwrap();
        if let Some(told) = self.worker.and_then(|worker| told.get_mut(&worker)) {
            told.retain(|output| std::mem::discriminant(output) != kind);
        }
    }

    /// What the tests of this worker printed since this was asked last.
    pub fn take(&self) -> Vec<Output> {
        let told = self.worker.and_then(|worker| self.shared.told.lock().unwrap().remove(&worker));
        let mut told = told.unwrap_or_default();
        told.iter_mut().for_each(|output| output.clean(&self.mask()));
        told
    }

    /// Tells nothing more of the run before. What its kept test still does belongs to no other.
    pub fn leave(&self, options: &Options) {
        self.shared.is_watched.store(options.watch || options.hints, Ordering::Relaxed);
        self.shared.is_followed.store(false, Ordering::Relaxed);
        *self.shared.record.lock().unwrap() = None;
    }

    /// Begins a run of the project in `root`: whether the reader wants events, and whether they are kept. One that goes
    /// on with a kept test belongs to the run before.
    pub async fn begin(&self, root: &Path, options: &Options, goes_on: bool) {
        let is_kept = options.record && !options.list && options.live.is_none();
        self.shared.is_watched.store(options.watch || options.hints, Ordering::Relaxed);
        self.shared.is_followed.store(options.watch || options.hints || is_kept, Ordering::Relaxed);
        self.shared.wants_hints.store(options.hints, Ordering::Relaxed);
        self.shared.is_pictured.store(options.watch || is_kept && options.pictures, Ordering::Relaxed);
        self.shared.is_debugged.store(options.debug, Ordering::Relaxed);
        *self.shared.run.lock().unwrap() = Some((Instant::now(), root.to_owned()));
        if !goes_on {
            *self.shared.record.lock().unwrap() = None;
            *self.shared.folder.lock().unwrap() = None;
            *self.shared.known.lock().unwrap() = Arc::default();
        }
        let known = self.shared.known.lock().unwrap().clone();
        if options.tells_where && goes_on {
            self.tell_where();
        }
        if let Some(run) = known.get() {
            if options.watch {
                self.tell(Output::Event(Box::new(Event::Run(run.clone()))));
            }
            return;
        }
        let run = (options.watch || is_kept && !goes_on).then(|| event::run(root.to_owned(), options.env.clone()));
        let Some(run) = run else { return };
        let (told, asked) = channel();
        if is_kept && !goes_on {
            let console = self.clone();
            let tells_where = options.tells_where;
            let begun = move |folder: &Path| {
                *console.shared.folder.lock().unwrap() = Some(folder.to_owned());
                if tells_where {
                    console.tell_where();
                }
            };
            *self.shared.record.lock().unwrap() = Some(Record::begin(root.to_owned(), asked, begun));
        }
        if options.watch {
            let run = run.await;
            let _ = known.set(run.clone());
            let _ = told.send(run.clone());
            self.tell(Output::Event(Box::new(Event::Run(run))));
        } else {
            // Nobody waits for it, and asking git takes as long as a short test.
            tokio::spawn(async move { told.send(known.get_or_init(|| run).await.clone()) });
        }
    }

    fn tell_where(&self) {
        let folder = self.shared.folder.lock().unwrap().clone();
        if let Some(folder) = folder {
            self.tell(Output::Kept(folder));
        }
    }

    /// Tells these reports everything from now on.
    pub fn report_to(&self, reports: Vec<Told>) {
        if !reports.is_empty() {
            self.shared.is_followed.store(true, Ordering::Relaxed);
        }
        *self.shared.reports.lock().unwrap() = reports;
    }

    /// What there is to say about the run, for whoever needs it first.
    pub fn known(&self) -> Known {
        self.shared.known.lock().unwrap().clone()
    }

    /// Ends a run, and waits until all of it is kept. If a test waits to be carried on with, the record waits too. Answers whether
    /// all reports of plugins were written, and what these say.
    pub async fn finish(&self, outcome: &Result<bool>, has_kept: bool) -> (bool, Vec<Closing>) {
        let began = self.shared.run.lock().unwrap().as_ref().map(|(began, _)| *began);
        let mut finished = Event::Finished {
            passed: matches!(outcome, Ok(true)),
            duration: began.map_or(0.0, |began| (began.elapsed().as_secs_f64() * 1000.0).round()),
            problem: outcome.as_ref().err().map(ToString::to_string),
        };
        event::clean(&mut finished, &self.mask());
        let (mut is_told, mut said) = (true, Vec::new());
        let reports = take(&mut *self.shared.reports.lock().unwrap());
        let last = Arc::new(finished.clone());
        for report in &reports {
            report.hear(&last);
        }
        for report in reports {
            match report.finish().await {
                // Our own output may be one for a program.
                Ok(closing) => {
                    closing.lines.iter().for_each(|line| self.error_line(format_args!("  {line}")));
                    said.push(closing);
                }
                Err(problem) => {
                    is_told = false;
                    self.error_line(format_args!("  ✗ the report {problem}"));
                }
            }
        }
        // Nothing comes after it.
        self.happened(|| finished);
        self.settle().await;
        if !has_kept {
            *self.shared.record.lock().unwrap() = None;
        }
        (is_told, said)
    }

    /// Waits until all that happened so far is in the record.
    pub async fn settle(&self) {
        let settled = self.shared.record.lock().unwrap().as_ref().map(Record::settle);
        if let Some(settled) = settled
            && timeout(PATIENCE, settled).await.is_err()
        {
            self.error_line(format_args!("  ! this run is not kept: {RUNS} takes too long to write"));
        }
    }

    pub fn began(&self, test: &str, attempt: u32, carries_on: bool, worker: usize) {
        let at =
            self.shared.run.lock().unwrap().as_ref().map_or(0.0, |(began, _)| (began.elapsed().as_secs_f64() * 1000.0).round());
        if let Some(own) = self.worker.filter(|_| self.is_followed()) {
            self.shared.running.lock().unwrap().insert(own, test.to_owned());
        }
        self.happened(|| Event::Began { test: test.to_owned(), attempt, carries_on, at, worker });
    }

    /// Tells about a test that began on another machine before now.
    pub fn began_afar(&self, test: &str, attempt: u32, worker: usize, began: SystemTime) {
        let run = self.shared.run.lock().unwrap().as_ref().map(|(began, _)| began.elapsed()).unwrap_or_default();
        let at = (run.saturating_sub(began.elapsed().unwrap_or_default()).as_secs_f64() * 1000.0).round();
        self.happened(|| Event::Began { test: test.to_owned(), attempt, carries_on: false, at, worker });
    }

    fn is_watched(&self) -> bool {
        self.shared.is_watched.load(Ordering::Relaxed)
    }

    /// What a worker in Node has to tell at once.
    pub fn follow(&self) -> Follow {
        Follow { steps: self.is_followed(), pictures: self.is_pictured() }
    }

    /// Whether anyone wants to know what happens.
    pub fn is_followed(&self) -> bool {
        self.shared.is_followed.load(Ordering::Relaxed)
    }

    pub fn wants_hints(&self) -> bool {
        self.shared.wants_hints.load(Ordering::Relaxed)
    }

    pub fn is_pictured(&self) -> bool {
        self.shared.is_pictured.load(Ordering::Relaxed)
    }

    pub fn is_debugged(&self) -> bool {
        self.shared.is_debugged.load(Ordering::Relaxed)
    }

    /// Shows the line that is next and waits for somebody at the terminal. Answers whether the test goes on without stopping.
    pub async fn pause(&self, file: &Path, line: u32) -> bool {
        let mut answers = self.shared.answers.lock().await;
        let answers = answers.get_or_insert_with(|| {
            let (told, answers) = mpsc::unbounded_channel();
            // Nothing can end this thread while it reads, so no runtime may wait for it.
            std::thread::spawn(move || {
                std::io::stdin().lines().map_while(std::io::Result::ok).try_for_each(|line| told.send(line))
            });
            answers
        });
        let code = std::fs::read_to_string(file).unwrap_or_default();
        let code = code.lines().nth(line.saturating_sub(1) as usize).unwrap_or_default().trim();
        let root = self.shared.run.lock().unwrap().as_ref().map(|(_, root)| root.clone()).unwrap_or_default();
        let file = file.strip_prefix(&root).unwrap_or(file).display();
        self.error_line(format_args!("\n  {file}:{line}\n  > {code}\n  Enter does this step, c goes on to the end of the test"));
        answers.recv().await.is_none_or(|answer| answer.trim() == "c")
    }

    /// Tells whoever wants to know.
    pub fn happened(&self, event: impl FnOnce() -> Event) {
        if !self.is_followed() {
            return;
        }
        let mut event = event();
        if let Some((_, root)) = &*self.shared.run.lock().unwrap() {
            event::localize(&mut event, root);
        }
        for mut event in self.settled(event) {
            event::clean(&mut event, &self.mask());
            self.share(event);
        }
    }

    fn share(&self, event: Event) {
        let event = *self.shared.secrets.lock().unwrap().hide_all(Box::new(event));
        // It is a guess for whoever is there now, and nothing to keep.
        if matches!(event, Event::Stuck { .. }) {
            self.tell(Output::Event(Box::new(event)));
            return;
        }
        let reports = self.shared.reports.lock().unwrap();
        // Pictures are large, and nobody can blank what they show.
        if !reports.is_empty() && !matches!(event, Event::Screen { .. }) {
            let event = Arc::new(event.clone());
            reports.iter().for_each(|report| report.hear(&event));
        }
        drop(reports);
        // They would keep every file of every test.
        let mut event = event;
        if let Event::Ended { attachments, .. } = &mut event {
            attachments.clear();
        }
        if self.is_watched() {
            self.tell(Output::Event(Box::new(event.clone())));
        }
        if let Some(record) = &*self.shared.record.lock().unwrap() {
            record.add(event);
        }
    }

    /// What can be told by now, in the order it happened. A page may send what is typed before the typing is over, and
    /// only then it is known whether that was a secret.
    fn settled(&self, event: Event) -> Vec<Event> {
        let is_waiting = self.mask().is_waiting();
        let mut held = self.shared.held.lock().unwrap();
        if is_waiting && matches!(event, Event::Request { .. }) {
            held.push(event);
            return Vec::new();
        }
        let is_due = |earlier: &mut Event| match (&event, earlier) {
            _ if !is_waiting => true,
            (Event::Ended { test, .. }, Event::Request { test: own, .. }) => test == own,
            _ => false,
        };
        let mut due: Vec<_> = held.extract_if(.., is_due).collect();
        due.push(event);
        due
    }

    pub fn set_quiet(&self, is_quiet: bool) {
        self.shared.is_quiet.store(is_quiet, Ordering::Relaxed);
    }

    /// Something that a test printed.
    pub fn told(&self, output: Output) {
        if let Some(worker) = self.worker {
            self.shared.told.lock().unwrap().entry(worker).or_default().push(output.clone());
        }
        if !self.shared.is_quiet.load(Ordering::Relaxed) {
            self.send(output);
        } else if self.is_followed() {
            let mut output = output;
            output.clean(&self.mask());
            if let Output::Out(text) | Output::Err(text) = &output {
                self.printed(text, matches!(output, Output::Err(_)));
            }
        }
    }

    pub fn line(&self, text: impl std::fmt::Display) {
        self.send(Output::Out(format!("{text}\n")));
    }

    pub fn error_line(&self, text: impl std::fmt::Display) {
        self.send(Output::Err(format!("{text}\n")));
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::watch;

    use super::*;

    #[test]
    fn a_request_waits_until_it_is_known_what_was_typed() {
        let console = Console::default();
        let (reader, mut told) = mpsc::unbounded_channel();
        console.connect(Some(reader));
        console.shared.is_watched.store(true, Ordering::Relaxed);
        console.shared.is_followed.store(true, Ordering::Relaxed);
        let mut heard = || {
            let mut heard = String::new();
            while let Ok(output) = told.try_recv() {
                let Output::Event(event) = output else { continue };
                heard += &serde_json::to_string(&event).unwrap();
            }
            heard
        };
        let event = |json: &str| serde_json::from_str::<Event>(json).unwrap();
        let request = r#"{"event":"request","test":"a","start":1,"duration":1,"method":"GET","url":"/?q=correct-horse","kind":"fetch","status":200,"error":null}"#;
        let ended = r#"{"event":"step_ended","test":"a","step":1,"duration":1,"error":null,"kept":false}"#;

        console.mask().hide("fill('correct-horse')", "fill('•••')", None);
        console.happened(|| event(request));
        assert_eq!(heard(), "");
        console.mask().add("correct-horse");
        console.mask().know("fill('correct-horse')", true);
        console.happened(|| event(ended));
        let said = heard();
        assert!(said.find("/?q=•••") < said.find("step_ended") && !said.contains("horse"), "{said}");
        console.happened(|| event(request));
        assert!(heard().contains("/?q=•••"));

        // Nobody says what became of this one.
        console.mask().hide("fill('something')", "fill('•••')", None);
        console.happened(|| event(request));
        console.happened(|| {
            event(r#"{"event":"ended","test":"a","status":"failed","duration":1,"kept":false,"errors":[],"page_errors":[]}"#)
        });
        assert!(heard().contains("\"request\""));
    }

    #[tokio::test]
    async fn what_a_test_prints_is_its_own_however_late_its_beginning_is_heard_of() {
        let console = Console::default().of(1);
        let (reader, mut told) = mpsc::unbounded_channel();
        console.connect(Some(reader));
        console.shared.is_watched.store(true, Ordering::Relaxed);
        console.shared.is_followed.store(true, Ordering::Relaxed);
        console.began("a", 0, false, 1);

        let (marks, ends) = watch::channel(0);
        let printed: &[u8] = b"loading\n\0b\0\nfrom b\nno end\0\0\n";
        crate::worker::forward(printed, Output::Out, console.clone(), Some(marks)).await;

        let mut heard = Vec::new();
        while let Ok(output) = told.try_recv() {
            let Output::Event(event) = output else { continue };
            if let Event::Printed { text, test, .. } = *event {
                heard.push((text, test.unwrap_or_default()));
            }
        }
        let own = |text: &str, test: &str| (text.to_owned(), test.to_owned());
        assert_eq!(heard, [own("loading\n", "a"), own("from b\n", "b"), own("no end", "b")]);
        let kept = console.take();
        assert!(matches!(&kept[..], [Output::Out(first), Output::Out(last)] if first == "from b\n" && last == "no end"));
        assert_eq!(*ends.borrow(), 1);
    }
}
