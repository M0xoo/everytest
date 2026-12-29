//! What a plugin for another format of test files does: it says which files are its own, and writes each as TypeScript.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

/// What it has among the `kinds` of its manifest.
pub const KIND: &str = "format";

/// The action that picks files, asked once before the tests are looked for.
pub const CLAIMS: &str = "claims";

/// The action that writes one of them as a test file.
pub const TRANSLATE: &str = "translate";

/// The action that answers with what the written files can import as `format:<name>`. It may be missing.
pub const MODULES: &str = "modules";

/// Every file of the project that git does not ignore.
#[derive(Debug, Serialize, Deserialize)]
pub struct Offered {
    pub files: Vec<PathBuf>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Claimed {
    /// As they were offered.
    pub files: Vec<PathBuf>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Original {
    pub file: PathBuf,
    pub source: String,
    /// Whether another file wants it. It needs no test of its own then.
    pub imported: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Written {
    /// A test file in TypeScript.
    pub code: String,
    /// The line of the original that each line of `code` stands for.
    pub lines: Vec<u32>,
    /// How many tests it declares.
    pub tests: usize,
    /// Files in this format that `code` imports. Each is translated as well.
    pub imports: Vec<PathBuf>,
    /// Other files that went into it.
    pub read: Vec<PathBuf>,
    /// What is wrong with the original. Nothing runs if there is anything.
    pub errors: Vec<Mistake>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Mistake {
    pub message: String,
    #[serde(default)]
    pub line: u32,
    #[serde(default)]
    pub column: u32,
}

pub type Modules = BTreeMap<String, String>;

/// The action that answers which tests are in a file, for a plugin that runs them itself. It takes the place of [`TRANSLATE`].
pub const COLLECT: &str = "collect";

/// The action that runs some of them. It is answered when they are over.
pub const RUN: &str = "run";

/// The action that runs a test again from where it stopped. It may be missing.
pub const CARRY_ON: &str = "carry_on";

/// The action before the first of its tests in a run, and the one after the last. Both may be missing.
pub const SETUP: &str = "setup";
pub const TEARDOWN: &str = "teardown";

/// What [`SETUP`] gets.
#[derive(Debug, Serialize, Deserialize)]
pub struct Preparing {
    pub env: BTreeMap<String, String>,
    /// The files of this format that have tests in this run.
    pub files: BTreeSet<PathBuf>,
}

/// What it changes in the environment of the tests.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Surroundings {
    pub env: BTreeMap<String, String>,
}

/// The action that hands over what another plugin answered to a [`USE`].
pub const USED: &str = "used";

/// The action that hands over what happened in a session of another plugin.
pub const HAPPENED: &str = "happened";

/// The event before a test begins, with a [`Began`].
pub const BEGAN: &str = "began";

/// The event after it is over, with an [`Ended`].
pub const ENDED: &str = "ended";

/// The event for something a test wrote, with a [`Printed`].
pub const PRINTED: &str = "printed";

/// The event that asks another plugin for something, such as the browser.
pub const USE: &str = "use";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Collected {
    /// In the order they run.
    pub tests: Vec<Declared>,
    /// Whether the tests after one that failed run in the same worker, and the plugin itself tries a test again.
    pub goes_on: bool,
    /// Other files that this depends on.
    pub read: Vec<PathBuf>,
    /// What is wrong with the file. Nothing runs if there is anything.
    pub errors: Vec<Mistake>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Declared {
    pub title: String,
    /// The titles around it, from the outside in.
    pub suites: Vec<String>,
    pub tags: Vec<String>,
    pub line: u32,
    /// What the config says counts if it is missing. So for `timeout`, in milliseconds.
    pub retries: Option<u32>,
    pub timeout: Option<u64>,
    /// Whether only tests like this one are to run.
    pub is_only: bool,
}

/// What a session that runs tests is opened with. The one that looks for them knows no `worker`.
#[derive(Debug, Serialize, Deserialize)]
pub struct Station {
    pub directory: PathBuf,
    pub options: serde_json::Map<String, serde_json::Value>,
    /// The environment of the tests.
    pub env: BTreeMap<String, String>,
    pub worker: Worker,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Worker {
    /// Never repeated within a run.
    pub index: usize,
    /// Below the number of workers.
    pub parallel_index: usize,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Batch {
    pub file: PathBuf,
    /// In the order to run them. The first that fails is the last to run, unless the file goes on.
    pub tests: Vec<Turn>,
    /// Whether to leave a test that fails where it stopped, for [`CARRY_ON`].
    pub keep: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Turn {
    /// Its place among the tests of the file.
    pub index: usize,
    /// How often it failed before.
    pub attempt: u32,
    /// How often to try it again at once if it fails. 0 unless the file goes on.
    pub retries: u32,
    /// Milliseconds each attempt may take, or 0.
    pub timeout: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Began {
    pub index: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ended {
    pub index: usize,
    /// `passed`, `failed` or `skipped`. One with `errors` failed, whatever this says.
    pub status: String,
    pub duration: f64,
    pub errors: Vec<Problem>,
    pub steps: Vec<Step>,
    /// How the screen looked when it failed, line by line.
    pub page: Option<String>,
    /// Each with `name`, `contentType` and `path`, or `body` in base64.
    pub attachments: Vec<serde_json::Value>,
    /// Whether it waits where it stopped.
    pub kept: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Problem {
    pub message: String,
    pub file: Option<PathBuf>,
    pub line: u32,
    pub column: u32,
}

/// Times are milliseconds since the test began.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub title: String,
    pub start: f64,
    pub duration: f64,
    pub error: Option<String>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Printed {
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CarriedOn {
    /// Why it says nothing about the test, which then runs from the start.
    pub problem: Option<String>,
    pub result: Option<Ended>,
    /// Milliseconds of steps that were not run again.
    pub saved: f64,
    /// Whether it stopped at the same step again, and can be asked again, also after the app was started again.
    pub stuck: bool,
}

/// What another plugin answered. One of `result` and `error` is missing.
#[derive(Debug, Serialize)]
pub struct Used {
    /// As the [`USE`] had it.
    pub id: u64,
    pub result: Option<crate::Json>,
    pub error: Option<crate::PluginError>,
}

#[derive(Debug, Serialize)]
pub struct Happened {
    pub plugin: String,
    pub session: crate::SessionId,
    pub event: String,
    pub data: Option<crate::Json>,
}
