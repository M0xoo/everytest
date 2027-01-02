//! Writes the messages of a server as a channel of Slack takes them from an incoming webhook. It asks nobody for anything: the
//! server sends what it answers.

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    chat::{KIND, Message, WRITE, Write, Written, short},
    from_json, serve, to_json,
};
use serde_json::{Value, json, value::RawValue};

/// How many failures a message shows.
const SHOWN: usize = 3;

struct Slack;

impl Plugin for Slack {
    type Session = ();

    fn name(&self) -> &str {
        "slack"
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
    let head = message.headline();
    // Only `rich_text` and `plain_text` show what they get as it is: no links, and nobody is called.
    let text = |text: String| json!({ "type": "text", "text": text });
    let mut blocks = vec![json!({ "type": "section", "text": { "type": "plain_text", "text": head, "emoji": false } })];
    if let Some(why) = &message.run.why {
        let why = text(short(why, 300));
        blocks.push(json!({ "type": "rich_text", "elements": [{ "type": "rich_text_section", "elements": [why] }] }));
    }
    for failure in message.failures.iter().take(SHOWN) {
        let mut name = text(failure.name());
        name["style"] = json!({ "bold": true });
        blocks.push(json!({ "type": "rich_text", "elements": [
            { "type": "rich_text_section", "elements": [name] },
            { "type": "rich_text_preformatted", "elements": [text(failure.reason())] },
        ] }));
    }
    let more = message.failures.len().saturating_sub(SHOWN);
    let more = if more > 0 { format!(" · {more} more reasons") } else { String::new() };
    let commit = message.commit().map(|commit| format!(" · {}", escaped(commit))).unwrap_or_default();
    let foot = format!("<{}|See the run>{commit}{more}", message.page);
    blocks.push(json!({ "type": "context", "elements": [{ "type": "mrkdwn", "text": foot }] }));
    json!({ "text": escaped(&head), "blocks": blocks, "unfurl_links": false, "unfurl_media": false })
}

/// Text for where Slack reads <…> as links and names.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Slack).await
}
