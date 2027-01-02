//! What an app sent, and whether that is what a test wants.

use everytest_plugin_sdk::{PluginError, Result};
use serde_json::Value;

use crate::{fits, is_same};

/// How many messages the report of a failure shows.
const SHOWN: usize = 10;

#[derive(Clone)]
pub struct Message {
    /// Where it went, for the report of a failure.
    pub to: String,
    pub body: Value,
}

impl Message {
    /// A body that is an object or a list in JSON is read as one.
    pub fn new(to: String, body: &[u8]) -> Self {
        let text = String::from_utf8_lossy(body);
        let parsed = serde_json::from_str(&text).ok().filter(|value: &Value| value.is_object() || value.is_array());
        Self { to, body: parsed.unwrap_or_else(|| text.into()) }
    }
}

/// Whether the messages are as they should be, and what that is.
pub fn check(matcher: &str, wanted: Option<&Value>, messages: &[Message]) -> Result<(bool, String)> {
    let needs = |what: &str| PluginError::invalid(format!("{matcher}() needs {what}"));
    Ok(match matcher {
        "toHaveCount" => {
            let count = wanted.and_then(Value::as_u64).ok_or_else(|| needs("a number"))?;
            (messages.len() as u64 == count, format!("{count} messages"))
        }
        "toBeEmpty" => (messages.is_empty(), "no messages".into()),
        "toHaveMessages" => {
            let wanted = wanted.and_then(Value::as_array).ok_or_else(|| needs("a list of messages"))?;
            let pass = wanted.len() == messages.len()
                && wanted.iter().zip(messages).all(|(wanted, message)| is_like(wanted, &message.body));
            (pass, wanted.iter().map(|message| format!("\n  {message}")).collect())
        }
        "toContainMessage" => {
            let wanted = wanted.ok_or_else(|| needs("a message"))?;
            (messages.iter().any(|message| is_like(wanted, &message.body)), format!("a message like {wanted}"))
        }
        _ => return Err(PluginError::unsupported(matcher)),
    })
}

/// A message can have more fields than the test names.
fn is_like(wanted: &Value, body: &Value) -> bool {
    match (wanted, body) {
        _ if let Some(fits) = fits(wanted, body, is_same) => fits,
        (Value::Object(all), Value::Object(fields)) => {
            all.iter().all(|(name, wanted)| fields.get(name).is_some_and(|value| is_same(wanted, value)))
        }
        _ => is_same(wanted, body),
    }
}

pub fn shown(messages: &[Message]) -> String {
    if messages.is_empty() {
        return "no messages".into();
    }
    let mut lines: Vec<_> = messages.iter().take(SHOWN).map(|message| format!("\n  {}: {}", message.to, message.body)).collect();
    if messages.len() > SHOWN {
        lines.push(format!("\n  … and {} more", messages.len() - SHOWN));
    }
    lines.concat()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_message_can_have_more_than_the_test_names() {
        let sent = [Message::new("mails".into(), br#"{"to":"ada","tries":0}"#), Message::new("mails".into(), b"plain")];
        let pass = |matcher, wanted: Value| check(matcher, Some(&wanted), &sent).unwrap().0;
        assert!(pass("toContainMessage", json!({ "to": "ada" })));
        assert!(pass("toContainMessage", json!({ "regex": "^pl", "flags": "" })));
        assert!(pass("toHaveMessages", json!([{ "tries": 0 }, "plain"])));
        assert!(!pass("toHaveMessages", json!(["plain", { "tries": 0 }])));
        assert!(!pass("toContainMessage", json!({ "to": "ada", "cc": "bob" })));
    }
}
