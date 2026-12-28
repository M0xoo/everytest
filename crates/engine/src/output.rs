//! What a run prints. It may end up in another process, so nothing here writes to our own stdout.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
    },
    time::Instant,
};

use everytest_protocol::mask::Mask;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::{Event, Options, Result, event, record::Record};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    Out(String),
    Err(String),
    Event(Box<Event>),
}

impl Output {
    fn clean(&mut self, mask: &Mask) {
        match self {
            Self::Out(text) | Self::Err(text) => mask.clean(text),
            Self::Event(event) => event::clean(event, mask),
        }
    }

    /// Writes this to our own stdout or stderr. An event is a line of JSON.
    pub fn print(&self) {
        match self {
            Self::Out(text) => print!("{text}"),
            Self::Err(text) => eprint!("{text}"),
            Self::Event(event) => println!("{}", serde_json::to_string(event).unwrap_or_default()),
        }
    }
}

/// Where output goes right now. Workers outlive runs, so each run points it at its own reader.
#[derive(Clone, Default)]
pub struct Console {
    shared: Arc<Shared>,
    /// The worker that prints here.
    worker: Option<usize>,
}

#[derive(Default)]
struct Shared {
    reader: Mutex<Option<mpsc::UnboundedSender<Output>>>,
    /// Whether what tests print is left out.
    is_quiet: AtomicBool,
    /// Whether the reader wants events.
    is_watched: AtomicBool,
    /// Whether anyone wants events.
    is_followed: AtomicBool,
    /// Whether they are to have a picture of the screen after every step.
    is_pictured: AtomicBool,
    /// Keeps the run.
    record: Mutex<Option<Record>>,
    /// When the run began, and the root of its project.
    run: Mutex<Option<(Instant, PathBuf)>>,
    /// What the tests of each worker printed since it was asked last.
    told: Mutex<HashMap<usize, Vec<Output>>>,
    mask: Mutex<Mask>,
}

impl Console {
    pub fn connect(&self, reader: Option<mpsc::UnboundedSender<Output>>) {
        *self.shared.reader.lock().unwrap() = reader;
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
        if self.is_followed()
            && let Output::Out(text) | Output::Err(text) = &output
        {
            self.share(Event::Printed { text: text.clone(), is_error: matches!(output, Output::Err(_)) });
        }
        if !self.is_watched() {
            self.tell(output);
        }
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

    /// What the tests of this worker printed since this was asked last.
    pub fn take(&self) -> Vec<Output> {
        let told = self.worker.and_then(|worker| self.shared.told.lock().unwrap().remove(&worker));
        let mut told = told.unwrap_or_default();
        told.iter_mut().for_each(|output| output.clean(&self.mask()));
        told
    }

    /// Begins a run of the project in `root`: whether the reader wants events, and whether they are kept. One that goes
    /// on with a kept test belongs to the run before.
    pub async fn begin(&self, root: &Path, options: &Options, goes_on: bool) {
        let is_kept = options.record && !options.list && options.live.is_none();
        self.shared.is_watched.store(options.watch, Ordering::Relaxed);
        self.shared.is_followed.store(options.watch || is_kept, Ordering::Relaxed);
        self.shared.is_pictured.store(options.watch || is_kept && options.pictures, Ordering::Relaxed);
        *self.shared.run.lock().unwrap() = Some((Instant::now(), root.to_owned()));
        self.mask().begin(goes_on);
        self.mask().read_env(&options.env);
        if !goes_on {
            *self.shared.record.lock().unwrap() = None;
        }
        let run = (options.watch || is_kept && !goes_on).then(|| event::run(root.to_owned(), options.env.clone()));
        let Some(run) = run else { return };
        let (told, asked) = channel();
        if is_kept && !goes_on {
            *self.shared.record.lock().unwrap() = Some(Record::begin(root.to_owned(), asked));
        }
        if options.watch {
            let run = run.await;
            let _ = told.send(run.clone());
            self.tell(Output::Event(Box::new(Event::Run(run))));
        } else {
            // Nobody waits for it, and asking git takes as long as a short test.
            tokio::spawn(async move { told.send(run.await) });
        }
    }

    /// Ends a run, and waits until all of it is kept. If a test waits to be carried on with, the record waits too.
    pub async fn finish(&self, outcome: &Result<bool>, has_kept: bool) {
        let began = self.shared.run.lock().unwrap().as_ref().map(|(began, _)| *began);
        self.happened(|| Event::Finished {
            passed: matches!(outcome, Ok(true)),
            duration: began.map_or(0.0, |began| (began.elapsed().as_secs_f64() * 1000.0).round()),
            problem: outcome.as_ref().err().map(ToString::to_string),
        });
        let settled = self.shared.record.lock().unwrap().as_ref().map(Record::settle);
        if let Some(settled) = settled {
            let _ = settled.await;
        }
        if !has_kept {
            *self.shared.record.lock().unwrap() = None;
        }
    }

    pub fn began(&self, test: &str, attempt: u32, carries_on: bool, worker: usize) {
        let at =
            self.shared.run.lock().unwrap().as_ref().map_or(0.0, |(began, _)| (began.elapsed().as_secs_f64() * 1000.0).round());
        self.happened(|| Event::Began { test: test.to_owned(), attempt, carries_on, at, worker });
    }

    fn is_watched(&self) -> bool {
        self.shared.is_watched.load(Ordering::Relaxed)
    }

    /// Whether anyone wants to know what happens.
    pub fn is_followed(&self) -> bool {
        self.shared.is_followed.load(Ordering::Relaxed)
    }

    pub fn is_pictured(&self) -> bool {
        self.shared.is_pictured.load(Ordering::Relaxed)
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
        event::clean(&mut event, &self.mask());
        self.share(event);
    }

    fn share(&self, event: Event) {
        if self.is_watched() {
            self.tell(Output::Event(Box::new(event.clone())));
        }
        if let Some(record) = &*self.shared.record.lock().unwrap() {
            record.add(event);
        }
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
        }
    }

    pub fn line(&self, text: impl std::fmt::Display) {
        self.send(Output::Out(format!("{text}\n")));
    }

    pub fn error_line(&self, text: impl std::fmt::Display) {
        self.send(Output::Err(format!("{text}\n")));
    }
}
