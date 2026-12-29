//! What a run prints. It may end up in another process, so nothing here writes to our own stdout.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::secrets::Secrets;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    Out(String),
    Err(String),
}

impl Output {
    /// Writes this to our own stdout or stderr.
    pub fn print(&self) {
        match self {
            Self::Out(text) => print!("{text}"),
            Self::Err(text) => eprint!("{text}"),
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
        let hide = |text: String| self.shared.secrets.lock().unwrap().hide(&text).into_owned();
        let output = match output {
            Output::Out(text) => Output::Out(hide(text)),
            Output::Err(text) => Output::Err(hide(text)),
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
