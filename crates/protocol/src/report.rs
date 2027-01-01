//! What a report is told: the [events](crate::event) of a run, as they happen.
//!
//! A session is one run. `open` gets [`Target`](crate::connection::Target) with what the config has for the report. Each action
//! is the name of an event, and gets what the event has. A report has only those that it wants, and is not told the others. Nobody
//! waits for its answers until the run is over. `finished` comes last and can answer with [`Closing`].

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// What a report has among the `kinds` of its manifest.
pub const KIND: &str = "report";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Closing {
    /// What to show under the results, such as where the report is.
    pub lines: Vec<String>,
    /// What it wrote. After a run on another machine, these files and folders are brought back.
    pub files: Vec<PathBuf>,
    /// A page to open for who started the run, if somebody sits there.
    pub open: Option<PathBuf>,
}
