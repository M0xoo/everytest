//! What the actions of a browser are given.

use std::{collections::BTreeMap, time::Duration};

use everytest_plugin_sdk::{Json, phases};
use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};
use tokio::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoadState {
    Commit,
    DomContentLoaded,
    #[default]
    Load,
    NetworkIdle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

impl Button {
    /// Its place in the DOM's `MouseEvent.buttons`.
    pub fn bit(self) -> u8 {
        match self {
            Self::Left => 1,
            Self::Right => 2,
            Self::Middle => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClickOptions {
    pub button: Button,
    pub click_count: u32,
    /// Milliseconds between pressing and releasing.
    pub delay: u64,
    pub modifiers: Vec<String>,
}

impl Default for ClickOptions {
    fn default() -> Self {
        Self { button: Button::Left, click_count: 1, delay: 0, modifiers: Vec::new() }
    }
}

/// Where to point at an element, and what to check before.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Aim {
    /// Relative to the element's corner; its centre when missing.
    pub position: Option<Point>,
    /// Skips every check but that the element is visible.
    pub force: bool,
    /// Does all the checks and moves the pointer there, without clicking.
    pub trial: bool,
}

#[derive(Debug, Deserialize)]
pub struct Drag<'a> {
    #[serde(borrow)]
    pub target: &'a RawValue,
    #[serde(borrow)]
    pub to: &'a RawValue,
    #[serde(default)]
    pub from_position: Option<Point>,
    #[serde(default)]
    pub to_position: Option<Point>,
    #[serde(default)]
    pub force: bool,
    #[serde(default)]
    pub trial: bool,
    #[serde(default = "one")]
    pub steps: u32,
}

pub fn one() -> u32 {
    1
}

#[derive(Serialize)]
pub struct Aimed<'a> {
    pub target: &'a RawValue,
    pub position: Option<Point>,
    pub force: bool,
    pub enabled: bool,
    pub press: bool,
    /// Whether the test ran a script of its own since the last time.
    pub after_script: bool,
}

/// Elements to run something on.
#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
pub struct Elements<'a> {
    #[serde(borrow)]
    pub target: Option<&'a RawValue>,
    /// Everything that matches, instead of the one that must.
    #[serde(default)]
    pub all: bool,
    /// The field, when `target` is its label.
    #[serde(default)]
    pub control: bool,
    /// An element of `frame` that an event told about, instead of `target`.
    #[serde(skip_serializing)]
    pub node: Option<i64>,
    #[serde(borrow, skip_serializing)]
    pub frame: Option<&'a str>,
}

/// A function of the caller, and what to give it after its elements.
#[derive(Deserialize)]
pub struct Call<'a> {
    pub function: String,
    #[serde(borrow, default = "null")]
    pub argument: &'a RawValue,
    /// Objects of the page that earlier calls kept.
    #[serde(default)]
    pub handles: Vec<String>,
    /// Leaves what it answers in the page, and answers where it is.
    #[serde(default)]
    pub keep: bool,
}

fn null() -> &'static RawValue {
    RawValue::NULL
}

/// What the injected script answers.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Ok(Json),
    /// It came about just now, so the page may not listen to what it shows yet.
    Fresh(Json),
    Timeout(String),
    Invalid(String),
    /// It took a while: the kinds of phases, what was in the way, and how many milliseconds ago each began.
    Waited(Vec<(String, Option<String>, f64)>, Box<Outcome>),
}

impl Outcome {
    /// Takes note of what was waited for.
    pub fn noted(self) -> Self {
        let Self::Waited(waits, outcome) = self else { return self };
        note_waits(waits, matches!(*outcome, Self::Timeout(_)));
        *outcome
    }
}

/// Each lasted until the next began, and the last until now.
fn note_waits(waits: Vec<(String, Option<String>, f64)>, ran_out: bool) {
    let now = Instant::now();
    let since = |ago: f64| Duration::try_from_secs_f64(ago / 1000.0).unwrap_or_default();
    let ends: Vec<_> = waits.iter().skip(1).map(|(_, _, ago)| *ago).chain([0.0]).collect();
    let last = waits.len() - 1;
    for (at, ((kind, detail, ago), end)) in waits.into_iter().zip(ends).enumerate() {
        let began = now.checked_sub(since(ago)).unwrap_or(now);
        let lasted = since(ago - end);
        if ran_out && at == last {
            let detail = detail.map_or(kind.clone(), |detail| format!("{kind} {detail}"));
            phases::note(phases::LIMIT, Some(detail), began, lasted);
        } else {
            phases::note(&kind, detail, began, lasted);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Default, PartialEq, Deserialize)]
pub struct Media {
    /// `screen` or `print`; as it is when missing.
    pub r#type: Option<String>,
    /// Media features such as `prefers-color-scheme`. An empty value takes the override away.
    #[serde(default)]
    pub features: BTreeMap<String, String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub latitude: f64,
    pub longitude: f64,
    #[serde(default)]
    pub accuracy: f64,
}

#[derive(Clone, PartialEq, Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    /// The only origin that gets them.
    pub origin: Option<String>,
}

/// Everything is as the browser has it, except what is given.
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Settings {
    pub viewport: Option<Viewport>,
    pub screen: Option<Viewport>,
    pub device_scale_factor: Option<f64>,
    pub is_mobile: bool,
    pub has_touch: bool,
    pub user_agent: Option<String>,
    pub locale: Option<String>,
    pub timezone_id: Option<String>,
    pub media: Option<Media>,
    pub geolocation: Option<Place>,
    /// Replaces what was granted before; for `origin` alone when given.
    pub permissions: Option<Vec<String>>,
    pub origin: Option<String>,
    pub http_credentials: Option<Credentials>,
    #[serde(rename = "bypassCSP")]
    pub bypass_csp: bool,
    #[serde(rename = "ignoreHTTPSErrors")]
    pub ignore_https_errors: bool,
    pub java_script_disabled: bool,
    pub offline: Option<bool>,
    /// `allow` or `block`.
    pub service_workers: Option<String>,
    /// The test asks when the network is quiet, which takes all requests of a document to tell.
    pub follows_requests: bool,
}

/// Kinds of events a test can ask for. Each costs messages, so none is on from the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Topic {
    Network,
    Sockets,
    Console,
    Dialog,
    FileChooser,
    Lifecycle,
}

/// How a held request goes on.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Continue {
        #[serde(flatten)]
        changes: serde_json::Map<String, Value>,
    },
    Fulfill {
        #[serde(flatten)]
        answer: serde_json::Map<String, Value>,
    },
    Abort {
        reason: String,
    },
}
