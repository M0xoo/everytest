//! What an app sends through RabbitMQ: publishing messages, and waiting until the app has published one.

mod server;

use std::time::Duration;

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, View, from_json, serve, settings,
    to_json,
};
use everytest_service_sdk::{Message, check, shown};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use tokio::time::Instant;

use crate::server::{Servers, Space};

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "declare", "Make a queue, as the app would"),
    (ActionKind::Act, "publish", "Send a message to a queue, or to `{ exchange, key }`; an object is sent as JSON"),
    (
        ActionKind::Select,
        "published",
        "The messages that were sent to a queue, or to an exchange, there with one key only if you name it",
    ),
    (ActionKind::Select, "delivered", "The messages that somebody got from a queue"),
    (ActionKind::Read, "messages", "The messages, in the order in which they were sent"),
    (ActionKind::Read, "count", "How many messages there are"),
    (ActionKind::Read, "address", "Where the virtual host is, for the app to connect to"),
    (ActionKind::Read, "management", "Where the management plugin of the server is, with the user and the password"),
    (ActionKind::Read, VIEW, "The last messages that were sent"),
    (ActionKind::Expect, "toHaveCount", "There are so many messages"),
    (ActionKind::Expect, "toBeEmpty", "There is no message"),
    (ActionKind::Expect, "toHaveMessages", "The messages are these, in this order; each can have more fields"),
    (ActionKind::Expect, "toContainMessage", "One of the messages is this, has these fields, or fits a regular expression"),
];

/// How many messages the report of a failure shows.
const SHOWN: usize = 20;

/// The option `rabbitmqOptions`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// Where every test gets a virtual host of its own: the address of a server, or an image to start one from.
    server: Option<String>,
    /// Where the management plugin of that server is, if not at the usual port.
    management: Option<String>,
}

#[derive(Default)]
struct Rabbitmq {
    servers: Servers,
}

impl Plugin for Rabbitmq {
    type Session = Space;

    fn name(&self) -> &str {
        "rabbitmq"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("server", "The address of a server, or an image to start one from"),
            ("management", "Where the management plugin of that server is, if not at the usual port"),
        ])
    }

    fn actions(&self) -> Vec<Action> {
        let action = |(kind, name, about): &(ActionKind, &str, &str)| Action {
            name: (*name).into(),
            description: (*about).into(),
            kind: *kind,
        };
        ACTIONS.iter().map(action).collect()
    }

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Space> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        let server = options.server.ok_or_else(|| PluginError::invalid("rabbitmqOptions need a server, such as 'rabbitmq:4'"))?;
        self.servers.space(&server, options.management.as_deref()).await
    }

    async fn call(&self, space: &Space, action: &str, params: Option<&RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        usage.refuse_lost(action)?;
        match action {
            "declare" => {
                let queue = usage.args.first().and_then(Value::as_str);
                space.declare(queue.ok_or_else(|| PluginError::invalid("declare() needs the name of a queue"))?).await?;
                to_json(&())
            }
            "publish" => {
                let needs = || PluginError::invalid("publish() needs a queue or { exchange, key }, and a message");
                let [to, body, ..] = &*usage.args else { return Err(needs()) };
                let text = |name: &str| to.get(name).and_then(Value::as_str);
                match (to.as_str(), text("exchange")) {
                    (Some(queue), _) => space.publish("", queue, body).await?,
                    (None, Some(exchange)) => space.publish(exchange, text("key").unwrap_or_default(), body).await?,
                    _ => return Err(needs()),
                }
                to_json(&())
            }
            "messages" => to_json(&selected(space, &usage)?.into_iter().map(|message| message.body).collect::<Vec<_>>()),
            "count" => to_json(&selected(space, &usage)?.len()),
            "address" => to_json(space.address.as_str()),
            "management" => to_json(space.management()),
            VIEW => {
                let sent: Vec<_> = space.seen().into_iter().filter(|seen| seen.queue.is_none()).collect();
                let last = &sent[sent.len().saturating_sub(SHOWN)..];
                let lines = last.iter().map(|seen| format!("{}: {}", seen.message.to, seen.message.body)).collect();
                to_json(&View { title: "RabbitMQ".into(), lines, ..View::default() })
            }
            matcher => {
                expect(space, matcher, &usage).await?;
                to_json(&())
            }
        }
    }

    async fn close(&self, space: &Space) -> Result<()> {
        space.close();
        Ok(())
    }

    async fn shutdown(&self) {
        self.servers.shutdown().await;
    }
}

fn selected(space: &Space, usage: &Usage) -> Result<Vec<Message>> {
    let [selected] = &*usage.target else {
        return Err(PluginError::invalid("choose messages with published() or delivered() first"));
    };
    let text = |at: usize| selected.args.get(at).and_then(Value::as_str);
    let name = text(0).ok_or_else(|| PluginError::invalid(format!("{}() needs a name", selected.name)))?;
    let seen = space.seen().into_iter().filter(|seen| match (&seen.queue, &*selected.name) {
        (Some(queue), "delivered") => queue == name,
        (None, "published") if seen.exchange.is_empty() => seen.key == name && text(1).is_none(),
        (None, "published") => seen.exchange == name && text(1).is_none_or(|key| seen.key == key),
        _ => false,
    });
    Ok(seen.map(|seen| seen.message).collect())
}

async fn expect(space: &Space, matcher: &str, usage: &Usage) -> Result<()> {
    let end = Instant::now() + Duration::from_millis(usage.timeout);
    let mut changes = space.changes.clone();
    loop {
        let messages = selected(space, usage)?;
        let (pass, expected) = check(matcher, usage.args.first(), &messages)?;
        if pass != usage.not {
            return Ok(());
        }
        if Instant::now() >= end {
            let not = if usage.not { "not " } else { "" };
            return Err(PluginError::timeout(format!("Expected: {not}{expected}\nReceived: {}", shown(&messages))));
        }
        changes.wait(end).await;
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Rabbitmq::default()).await
}
