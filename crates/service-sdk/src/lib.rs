//! What plugins for the services of an app have in common: starting a server, and waiting until something is written.

mod certificates;
mod messages;
mod server;

use std::time::Duration;

use everytest_plugin_sdk::Pattern;
use serde_json::{Value, json};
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
        _ if let Some(fits) = fits(wanted, value, is_same) => fits,
        (Value::Array(_) | Value::Object(_), Value::String(text)) => {
            serde_json::from_str::<Value>(text).is_ok_and(|value| !value.is_string() && is_same(wanted, &value))
        }
        (Value::Array(wanted), Value::Array(items)) => {
            wanted.len() == items.len() && wanted.iter().zip(items).all(|(wanted, item)| is_same_inside(wanted, item))
        }
        (Value::Object(all), Value::Object(fields)) => {
            let is_in = |(name, wanted): (&String, &Value)| fields.get(name).is_some_and(|value| is_same_inside(wanted, value));
            all.len() == fields.len() && all.iter().all(is_in)
        }
        _ => wanted == value,
    }
}

/// JSON has truth values of its own.
fn is_same_inside(wanted: &Value, value: &Value) -> bool {
    if wanted.is_boolean() { wanted == value } else { is_same(wanted, value) }
}

/// Whether a value is what `expect.any()` and the like stand for, if `wanted` is one of them. `has` compares what they hold.
pub fn fits(wanted: &Value, value: &Value, has: fn(&Value, &Value) -> bool) -> Option<bool> {
    let (name, held) = (wanted.get("fits")?.as_str()?, wanted.get("wanted")?);
    let parsed = value.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok());
    let json = parsed.as_ref().filter(|json| json.is_array() || json.is_object()).unwrap_or(value);
    let fits = match name {
        "anything" => !value.is_null(),
        "any" => match held.as_str()? {
            "Array" => json.is_array(),
            "Boolean" => value.is_boolean() || matches!(value.as_i64(), Some(0 | 1)),
            "Number" => value.is_number(),
            "Object" => json.is_array() || json.is_object(),
            "String" => value.is_string(),
            _ => return None,
        },
        "arrayContaining" => {
            let is_in = |wanted: &Value| json.as_array().is_some_and(|items| items.iter().any(|item| has(wanted, item)));
            held.as_array()?.iter().all(is_in)
        }
        "arrayOf" => json.as_array().is_some_and(|items| items.iter().all(|item| has(held, item))),
        "objectContaining" => {
            let fields = json.as_object();
            let is_in =
                |(name, wanted): (&String, &Value)| fields.and_then(|all| all.get(name)).is_some_and(|value| has(wanted, value));
            fields.is_some() && held.as_object()?.iter().all(is_in)
        }
        "stringContaining" => value.as_str().is_some_and(|text| held.as_str().is_some_and(|part| text.contains(part))),
        "stringMatching" => {
            let pattern = held.as_str().map(|source| json!({ "regex": source }));
            let pattern = Pattern::parse(pattern.as_ref().unwrap_or(held), false).ok()?;
            value.as_str().is_some_and(|text| pattern.is_all_of(text))
        }
        "closeTo" => {
            let digits = wanted.get("digits").and_then(Value::as_f64).unwrap_or(2.0);
            let apart = value.as_f64()? - held.as_f64()?;
            apart.abs() < 10_f64.powf(-digits) / 2.0
        }
        _ => return None,
    };
    Some(fits != wanted["not"].as_bool().unwrap_or_default())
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
