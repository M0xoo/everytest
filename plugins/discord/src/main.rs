//! Writes the messages of a server as a channel of Discord takes them from a webhook. It asks nobody for anything: the server sends
//! what it answers.

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    chat::{KIND, Message, WRITE, Write, Written, short},
    from_json, serve, to_json,
};
use serde_json::{Value, json, value::RawValue};

/// How many failures a message shows.
const SHOWN: usize = 3;
/// Discord refuses more than 2000 letters, and the last line needs some.
const LONGEST: usize = 1600;

struct Discord;

impl Plugin for Discord {
    type Session = ();

    fn name(&self) -> &str {
        "discord"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        vec![Action { name: WRITE.into(), description: "Writes a message for a channel".into(), kind: ActionKind::Read }]
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        Some(Vec::new())
    }

    async fn open(&self, _: Option<&RawValue>, _: Events) -> Result<()> {
        Ok(())
    }

    async fn call(&self, (): &(), action: &str, params: Option<&RawValue>) -> Result<Json> {
        if action != WRITE {
            return Err(PluginError::unsupported(action));
        }
        let Write { message } = from_json(params)?;
        to_json(&Written { body: written(&from_json(Some(&message))?) })
    }

    async fn close(&self, (): &()) -> Result<()> {
        Ok(())
    }
}

fn written(message: &Message) -> Value {
    let mut text = format!("{}\n", code(&message.headline()));
    text.extend(message.run.why.iter().map(|why| format!("{}\n", code(&short(why, 300)))));
    let mut shown = 0;
    for failure in message.failures.iter().take(SHOWN) {
        let next = format!("{}\n```text\n{}\n```\n", code(&failure.name()), without_ticks(&failure.reason()));
        if text.chars().count() + next.chars().count() > LONGEST {
            break;
        }
        text += &next;
        shown += 1;
    }
    let more = message.failures.len() - shown;
    let more = if more > 0 { format!(" · {more} more reasons") } else { String::new() };
    let commit = message.commit().map(|commit| format!(" · {}", code(commit))).unwrap_or_default();
    text += &format!("[See the run](<{}>){commit}{more}", message.page);
    json!({ "content": text, "allowed_mentions": { "parse": [] } })
}

/// As code in a line: no links, and no formats.
fn code(text: &str) -> String {
    format!("`{}`", without_ticks(&text.replace('\n', " ")))
}

/// Discord ends code at the first `, and has no way to write one in it, so it gets a letter that looks like it.
fn without_ticks(text: &str) -> String {
    text.replace('`', "ˋ")
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Discord).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_never_too_long() {
        let failure = json!({ "titles": ["t".repeat(999)], "file": "f".repeat(999), "line": 1, "error": "`".repeat(999) });
        let run = json!({ "account": "a", "project": "b", "branch": "c".repeat(999), "commit": "d".repeat(40), "tests": 9, "failed": 4 });
        let page = format!("https://tests.example.com/runs/{}", "r".repeat(40));
        let message = json!({ "type": "run.failed", "page": page, "run": run, "failures": vec![failure; 4] });
        let said = written(&serde_json::from_value(message).unwrap());
        let said = said["content"].as_str().unwrap();
        assert!(said.chars().count() <= 2000);
        assert!(said.ends_with("· 2 more reasons"), "{said}");
    }
}
