//! What plugins for the services of an app have in common: starting a server, and waiting until something is written.

mod certificates;
mod messages;
mod server;

use std::time::Duration;

use everytest_plugin_sdk::Pattern;
use serde_json::Value;
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout},
};

pub use crate::{
    certificates::trusted,
    messages::{Message, check, shown},
    server::{Server, folders, path, random},
};

/// How long to wait before looking again at a service that cannot tell when it changes.
pub const PAUSE: Duration = Duration::from_millis(15);
/// The same for one that can. What a statement answers can also depend on the time of day.
const SELDOM: Duration = Duration::from_millis(500);
/// How long to wait before trying a server again that is starting.
pub const STARTS: Duration = Duration::from_millis(20);
pub const CONNECTS_WITHIN: Duration = Duration::from_secs(10);
/// A statement gets at least this long, also when the time of a check is up.
pub const ANSWERS_WITHIN: Duration = Duration::from_secs(1);

/// Whether a service has `wanted`. Not every one has numbers, truth values and JSON of its own, and some tell whole
/// numbers from others.
pub fn is_same(wanted: &Value, value: &Value) -> bool {
    match (wanted, value) {
        (Value::Bool(wanted), Value::Number(_)) => value.as_i64() == Some(i64::from(*wanted)),
        (Value::Number(wanted), Value::Number(value)) => wanted == value || wanted.as_f64() == value.as_f64(),
        (Value::Object(pattern), Value::String(text)) if pattern.contains_key("regex") => {
            Pattern::parse(wanted, false).is_ok_and(|pattern| !pattern.find(text).is_empty())
        }
        (Value::Array(_) | Value::Object(_), Value::String(text)) => {
            serde_json::from_str::<Value>(text).is_ok_and(|value| *wanted == value)
        }
        _ => wanted == value,
    }
}

/// Tells when a service may have changed.
#[derive(Clone)]
pub struct Changes {
    told: Option<watch::Receiver<()>>,
    /// Whether it has to look again soon: a server can tell of a write just before others see it.
    is_early: bool,
    looks_again: bool,
}

impl Changes {
    /// Without `told`, it looks again and again.
    pub fn new(told: Option<watch::Receiver<()>>, is_early: bool) -> Self {
        Self { told, is_early, looks_again: false }
    }

    /// Waits until something was written, or until it is time to look anyway.
    pub async fn wait(&mut self, end: Instant) {
        let left = end.saturating_duration_since(Instant::now());
        let pause = if self.told.is_none() || self.looks_again { PAUSE } else { SELDOM };
        self.looks_again = false;
        let Some(told) = &mut self.told else { return sleep(pause.min(left)).await };
        match timeout(pause.min(left), told.changed()).await {
            Ok(Ok(())) => self.looks_again = self.is_early,
            // Nobody will tell any more.
            Ok(Err(_)) => self.told = None,
            Err(_) => {}
        }
    }
}
