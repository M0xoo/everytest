//! What happens in a run, for programs that show it while it goes on.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Where something is on a screen: left, top, width and height.
pub type Area = [f64; 4];

/// Times are milliseconds since the test began.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The tests this run is about.
    Found {
        root: PathBuf,
        tests: Vec<Listed>,
    },
    Began {
        test: String,
        /// How often it failed before.
        attempt: u32,
        /// Whether it goes on from where it stopped.
        carries_on: bool,
    },
    StepBegan {
        test: String,
        step: u64,
        /// The step it is a part of, or 0.
        parent: u64,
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
        error: Option<String>,
        /// Done by an earlier attempt, and not again.
        kept: bool,
    },
    /// How the screen looks from here on.
    Screen {
        test: String,
        at: f64,
        shows: Shown,
    },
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
    Seen {
        test: String,
        view: Seen,
    },
    Ended {
        test: String,
        /// As Playwright says it: `passed`, `failed`, `timedOut` or `skipped`.
        status: String,
        duration: f64,
        /// Whether it waits where it stopped.
        kept: bool,
        errors: Vec<Problem>,
        /// Errors in the pages of the test.
        page_errors: Vec<String>,
    },
    Printed {
        text: String,
        is_error: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Listed {
    pub id: String,
    pub project: String,
    pub file: PathBuf,
    pub line: u32,
    /// From the outside in, the test last.
    pub titles: Vec<String>,
    /// The plugins it needs.
    pub plugins: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// A PNG or JPEG in base64.
    Picture(String),
    /// What a terminal shows.
    Text(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Problem {
    pub message: String,
    pub file: Option<PathBuf>,
    pub line: Option<u32>,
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
    /// Elements that come close to what the test was looking for, best first.
    pub similar: Vec<String>,
    pub similar_areas: Vec<Option<Area>>,
}
