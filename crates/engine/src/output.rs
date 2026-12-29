//! What a run prints. It may end up in another process, so nothing here writes to our own stdout.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::{Event, event, secrets::Secrets};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    Out(String),
    Err(String),
    Event(Box<Event>),
}

impl Output {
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
    secrets: Mutex<Secrets>,
    /// Whether what tests print is left out.
    is_quiet: AtomicBool,
    /// Whether the reader wants events.
    is_watched: AtomicBool,
    /// When the run that is watched began, and the root of its project.
    run: Mutex<Option<(Instant, PathBuf)>>,
    /// What the tests of each worker printed since it was asked last.
    told: Mutex<HashMap<usize, Vec<Output>>>,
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

    pub fn send(&self, output: Output) {
        let output = {
            let secrets = self.shared.secrets.lock().unwrap();
            match output {
                Output::Out(text) => Output::Out(secrets.hide(&text).into_owned()),
                Output::Err(text) => Output::Err(secrets.hide(&text).into_owned()),
                Output::Event(event) => Output::Event(secrets.hide_event(event)),
            }
        };
        let output = match output {
            Output::Out(text) if self.is_watched() => Output::Event(Box::new(Event::Printed { text, is_error: false })),
            Output::Err(text) if self.is_watched() => Output::Event(Box::new(Event::Printed { text, is_error: true })),
            output => output,
        };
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
        told.unwrap_or_default()
    }

    pub fn set_watched(&self, is_watched: bool) {
        self.shared.is_watched.store(is_watched, Ordering::Relaxed);
    }

    /// Tells what is known of a run. Has to come before anything else that happens in it.
    pub fn begin(&self, run: event::Run) {
        *self.shared.run.lock().unwrap() = Some((Instant::now(), run.root.clone()));
        self.happened(|| Event::Run(run));
    }

    pub fn began(&self, test: &str, attempt: u32, carries_on: bool, worker: usize) {
        let at =
            self.shared.run.lock().unwrap().as_ref().map_or(0.0, |(began, _)| (began.elapsed().as_secs_f64() * 1000.0).round());
        self.happened(|| Event::Began { test: test.to_owned(), attempt, carries_on, at, worker });
    }

    pub fn is_watched(&self) -> bool {
        self.shared.is_watched.load(Ordering::Relaxed)
    }

    /// Tells the reader, if it wants to know.
    pub fn happened(&self, event: impl FnOnce() -> Event) {
        if self.is_watched() {
            let mut event = event();
            if let Some((_, root)) = &*self.shared.run.lock().unwrap() {
                event::localize(&mut event, root);
            }
            self.send(Output::Event(Box::new(event)));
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
