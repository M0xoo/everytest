//! Writes the messages of a server as a channel of Microsoft Teams takes them from a webhook of its Workflows. It asks nobody for
//! anything: the server sends what it answers.

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    chat::{KIND, Message, WRITE, Write, Written, short},
    from_json, serve, to_json,
};
use serde_json::{Value, json, value::RawValue};

/// How many failures a message shows.
const SHOWN: usize = 3;

struct Teams;

impl Plugin for Teams {
    type Session = ();

    fn name(&self) -> &str {
        "teams"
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
    // Teams reads Markdown in a `TextBlock`, and nothing in a `TextRun`. Nobody is called, as the card names nobody as `msteams`.
    let text = |text: String, more: Value| {
        let mut run = json!({ "type": "TextRun", "text": text });
        run.as_object_mut().into_iter().zip(more.as_object()).for_each(|(run, more)| run.extend(more.clone()));
        json!({ "type": "RichTextBlock", "inlines": [run] })
    };
    let mut body = vec![text(message.headline(), json!({ "size": "Medium", "weight": "Bolder" }))];
    body.extend(message.run.why.iter().map(|why| text(short(why, 300), json!({}))));
    for failure in message.failures.iter().take(SHOWN) {
        body.push(text(failure.name(), json!({ "weight": "Bolder" })));
        body.push(text(failure.reason(), json!({ "fontType": "Monospace" })));
    }
    let more = message.failures.len().saturating_sub(SHOWN);
    let more = (more > 0).then(|| format!("{more} more reasons"));
    let foot: Vec<_> = message.commit().map(ToOwned::to_owned).into_iter().chain(more).collect();
    if !foot.is_empty() {
        body.push(text(foot.join(" · "), json!({ "isSubtle": true })));
    }
    json!({ "type": "message", "attachments": [{
        "contentType": "application/vnd.microsoft.card.adaptive",
        "contentUrl": null,
        "content": {
            "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
            "type": "AdaptiveCard",
            "version": "1.2",
            "body": body,
            "actions": [{ "type": "Action.OpenUrl", "title": "See the run", "url": message.page }],
        },
    }] })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Teams).await
}
