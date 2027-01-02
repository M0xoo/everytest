//! What happens in a run, for programs that show it while it goes on.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Where something is on a screen: left, top, width and height.
pub type Area = [f64; 4];

/// The version of this format.
pub const VERSION: u32 = 1;

/// Where a project keeps its last runs, each in a folder of its own.
pub const RUNS: &str = ".everytest/runs";
/// The events of a run in its folder, a line of JSON each.
pub const EVENTS: &str = "events.jsonl";
/// A file beside them that whoever writes them has locked. On Windows nobody could read them if they were locked themselves.
pub const LOCK: &str = "lock";
/// The pictures they name, beside them.
pub const PICTURES: &str = "pictures";
/// The files of the project that ran, as they were, beside them. Their names end in [`SOURCE`], for no tool to take them
/// for tests.
pub const SOURCES: &str = "sources";
pub const SOURCE: &str = ".txt";

/// Times are milliseconds since the test began. Files are relative to the project, with `/` between their parts, unless
/// they are outside of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The first event.
    Run(Run),
    /// The tests this run is about.
    Found { tests: Vec<Listed> },
    Began {
        test: String,
        /// How often it failed before.
        attempt: u32,
        /// Whether it goes on from where it stopped.
        carries_on: bool,
        /// Milliseconds since the run began.
        at: f64,
        /// Its place among the workers that run at the same time.
        worker: usize,
    },
    StepBegan {
        test: String,
        step: u64,
        /// The step it is a part of, or 0.
        parent: u64,
        /// What it types is [`HIDDEN`](crate::mask::HIDDEN) until it is known not to be a password.
        title: String,
        kind: String,
        start: f64,
        file: Option<PathBuf>,
        line: Option<u32>,
    },
    StepEnded {
        test: String,
        step: u64,
        duration: f64,
        /// Its title, now that nothing in it has to be hidden.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        error: Option<String>,
        /// Done by an earlier attempt, and not again.
        kept: bool,
    },
    /// A step waits for something that is not there or lies under something, and nothing moves. It may still pass. Only
    /// whoever asks for it hears of it.
    Stuck {
        test: String,
        step: u64,
        at: f64,
        /// How long the test may take. Zero is no limit.
        limit: f64,
        /// What lies over what it waits for.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        covered: Option<String>,
        view: Seen,
    },
    /// How the screen looks from here on.
    Screen { test: String, at: f64, shows: Shown },
    /// A page asked for something, and the answer has come or never will.
    Request {
        test: String,
        start: f64,
        duration: f64,
        method: String,
        url: String,
        /// `document`, `script`, `fetch` and so on.
        kind: String,
        status: Option<u16>,
        error: Option<String>,
    },
    /// What is on the screen as the test ends.
    Seen { test: String, view: Seen },
    Ended {
        test: String,
        /// 0 for the first try.
        #[serde(default)]
        attempt: u32,
        /// As Playwright says it: `passed`, `failed`, `timedOut`, `skipped` or `interrupted`.
        status: String,
        /// Whether that is a failure of the run. One that a test says should happen is none. Left out by older versions.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_failure: Option<bool>,
        /// Whether it failed, and the project says that this is fine for now.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        is_aside: bool,
        /// Whether the test is tried again after this, unless the run stops before that.
        #[serde(default)]
        tries_again: bool,
        duration: f64,
        /// Whether it waits where it stopped.
        kept: bool,
        errors: Vec<Problem>,
        /// Errors in the pages of the test.
        page_errors: Vec<String>,
        /// What the test says about itself, such as an issue.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        annotations: Vec<Annotation>,
        /// Only reports get them.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
    },
    Printed {
        text: String,
        is_error: bool,
        /// The test that did, or the last one its worker had.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        test: Option<String>,
    },
    /// The last event, unless a test waits where it stopped and is carried on with. A run without it was stopped.
    Finished {
        passed: bool,
        duration: f64,
        /// What kept the tests from running.
        problem: Option<String>,
    },
}

impl Event {
    /// What it is called where it is written.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Run(_) => "run",
            Self::Found { .. } => "found",
            Self::Began { .. } => "began",
            Self::StepBegan { .. } => "step_began",
            Self::StepEnded { .. } => "step_ended",
            Self::Stuck { .. } => "stuck",
            Self::Screen { .. } => "screen",
            Self::Request { .. } => "request",
            Self::Seen { .. } => "seen",
            Self::Ended { .. } => "ended",
            Self::Printed { .. } => "printed",
            Self::Finished { .. } => "finished",
        }
    }
}

/// What is not known is left out.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Run {
    pub version: u32,
    pub id: String,
    /// Milliseconds since 1970.
    pub started: u64,
    /// Where the project is on that machine.
    pub root: PathBuf,
    /// The same on every machine: its repository, and its folder in there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// The first line of what its commit says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The address of the pull request that it tests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// What `--on` named, if it ran there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    /// The plugin of its sandbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Who started it, or for whom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    /// The coding agent that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The service that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Listed {
    /// The same on every machine, for as long as its file, titles and project are.
    pub id: String,
    pub project: String,
    pub file: PathBuf,
    pub line: u32,
    /// From the outside in, the test last.
    pub titles: Vec<String>,
    /// The plugins it needs.
    pub plugins: Vec<String>,
    /// Counts up from 0 where a test is asked for several times.
    #[serde(default, skip_serializing_if = "is_first")]
    pub round: usize,
}

fn is_first(round: &usize) -> bool {
    *round == 0
}

/// The type of the [`Annotation`] that says why there is no picture of a failure.
pub const NO_PICTURE: &str = "no picture";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Annotation {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// A file that a test made, or what would be in one.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Attachment {
    pub name: String,
    pub content_type: String,
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// In base64, if there is no file.
    #[serde(default)]
    pub body: Option<String>,
    /// When a video begins.
    #[serde(default)]
    pub start: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// A PNG or JPEG in base64.
    Picture(String),
    /// The name of one among the [`PICTURES`].
    File(String),
    /// What a terminal shows.
    Text(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Problem {
    pub message: String,
    pub file: Option<PathBuf>,
    pub line: Option<u32>,
    /// The lines around that place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

/// The elements of a screen, and where they are.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Seen {
    /// The fixture it is about.
    pub name: String,
    pub title: String,
    pub url: Option<String>,
    /// What `areas` are measured by.
    pub size: Option<[f64; 2]>,
    /// The elements, indented by how they are nested.
    pub lines: Vec<String>,
    pub areas: Vec<Option<Area>>,
    /// Whether nothing was there that the test was looking for.
    #[serde(default)]
    pub missing: bool,
    /// Elements that come close to that, best first.
    pub similar: Vec<String>,
    pub similar_areas: Vec<Option<Area>>,
}
