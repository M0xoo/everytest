//! What a run prints. It may end up in another process, so nothing here writes to our own stdout.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use everytest_protocol::mask::Mask;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::{Error, Event, event, secrets::Secrets};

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
    secrets: Mutex<Secrets>,
    /// Whether what tests print is left out.
    is_quiet: AtomicBool,
    /// Whether the reader wants events.
    is_watched: AtomicBool,
    /// When the run that is watched began, and the root of its project.
    run: Mutex<Option<(Instant, PathBuf)>>,
    /// What the tests of each worker printed since it was asked last.
    told: Mutex<HashMap<usize, Vec<Output>>>,
    /// Requests that may have something in them of which nobody knows yet whether it is a secret.
    held: Mutex<Vec<Event>>,
    mask: Mutex<Mask>,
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
        let (Error::Setup(said) | Error::Io { context: said, .. }) = &mut error;
        *said = self.shared.secrets.lock().unwrap().hide(said).into_owned();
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
        let mut told = told.unwrap_or_default();
        told.iter_mut().for_each(|output| output.clean(&self.mask()));
        told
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
            for event in self.settled(event) {
                self.send(Output::Event(Box::new(event)));
            }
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
    use super::*;

    #[test]
    fn a_request_waits_until_it_is_known_what_was_typed() {
        let console = Console::default();
        let (reader, mut told) = mpsc::unbounded_channel();
        console.connect(Some(reader));
        console.shared.is_watched.store(true, Ordering::Relaxed);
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

        console.mask().hide("fill('correct-horse')", "fill('•••')");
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
        console.mask().hide("fill('something')", "fill('•••')");
        console.happened(|| event(request));
        console.happened(|| {
            event(r#"{"event":"ended","test":"a","status":"failed","duration":1,"kept":false,"errors":[],"page_errors":[]}"#)
        });
        assert!(heard().contains("\"request\""));
    }
}
