//! What an app sends through Kafka: sending messages, and waiting until the app has sent one.

mod broker;
mod client;

use std::time::Duration;

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, View, from_json, serve, settings,
    to_json,
};
use everytest_service_sdk::{Message, check, shown};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use tokio::time::Instant;

use crate::broker::{Brokers, Space};

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "createTopic", "Make a topic, with one partition unless you say how many"),
    (ActionKind::Act, "send", "Send a message to a topic, an object as JSON; `{ key, partition }` can follow"),
    (ActionKind::Select, "topic", "The messages of a topic, only those with one key if you name it"),
    (ActionKind::Read, "messages", "The messages, in the order in which they were sent to each partition"),
    (ActionKind::Read, "count", "How many messages there are"),
    (ActionKind::Read, "address", "Where the broker is, for the app to connect to"),
    (ActionKind::Read, VIEW, "The topics, and how many messages each has"),
    (ActionKind::Expect, "toHaveCount", "There are so many messages"),
    (ActionKind::Expect, "toBeEmpty", "There is no message"),
    (ActionKind::Expect, "toHaveMessages", "The messages are these, in this order; each can have more fields"),
    (ActionKind::Expect, "toContainMessage", "One of the messages is this, has these fields, or fits a regular expression"),
];

/// The option `kafkaOptions`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// An image to start brokers from, one for each test that runs at the same time.
    server: Option<String>,
    /// The address of a broker that runs already. One test at a time uses it.
    url: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct How {
    key: Option<String>,
    partition: i32,
}

#[derive(Default)]
struct Kafka {
    brokers: Brokers,
}

impl Plugin for Kafka {
    type Session = Space;

    fn name(&self) -> &str {
        "kafka"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("server", "An image to start brokers from"),
            ("url", "The address of a broker that runs already. One test at a time uses it"),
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
        match (options.server, options.url) {
            (Some(image), None) => self.brokers.space(&image).await,
            (None, Some(address)) => self.brokers.named(&address).await,
            _ => Err(PluginError::invalid("kafkaOptions need a server, such as 'apache/kafka-native:4.4.0', or a url")),
        }
    }

    async fn call(&self, space: &Space, action: &str, params: Option<&RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        usage.refuse_lost(action)?;
        let topic = || {
            let topic = usage.args.first().and_then(Value::as_str);
            topic.ok_or_else(|| PluginError::invalid(format!("{action}() needs the name of a topic")))
        };
        match action {
            "createTopic" => {
                let partitions = usage.args.get(1).map_or(Some(1), |count| i32::try_from(count.as_i64()?).ok());
                let partitions = partitions.ok_or_else(|| PluginError::invalid("the number of partitions is no number"))?;
                space.create(topic()?, partitions).await?;
                to_json(&())
            }
            "send" => {
                let value = usage.args.get(1).ok_or_else(|| PluginError::invalid("send() needs a topic and a message"))?;
                let how: How = usage
                    .args
                    .get(2)
                    .map(|how| serde_json::from_value(how.clone()))
                    .transpose()
                    .map_err(|error| PluginError::invalid(error.to_string()))?
                    .unwrap_or_default();
                space.send(topic()?, how.partition, how.key.as_deref(), value).await?;
                to_json(&())
            }
            "messages" => to_json(&selected(space, &usage).await?.into_iter().map(|message| message.body).collect::<Vec<_>>()),
            "count" => to_json(&selected(space, &usage).await?.len()),
            "address" => to_json(&space.address),
            VIEW => {
                let mut lines = Vec::new();
                for topic in space.topics().await? {
                    lines.push(format!("topic {topic:?}: {} messages", space.read(&topic).await?.len()));
                }
                to_json(&View { title: "Kafka".into(), lines, ..View::default() })
            }
            matcher => {
                expect(space, matcher, &usage).await?;
                to_json(&())
            }
        }
    }

    async fn close(&self, space: &Space) -> Result<()> {
        self.brokers.close(space).await
    }

    async fn shutdown(&self) {
        self.brokers.shutdown().await;
    }
}

/// The name of the topic that was selected, and the key if there is one.
fn target(usage: &Usage) -> Result<(&str, Option<&str>)> {
    let [selected] = &*usage.target else {
        return Err(PluginError::invalid("choose messages with topic() first"));
    };
    let text = |at: usize| selected.args.get(at).and_then(Value::as_str);
    Ok((text(0).ok_or_else(|| PluginError::invalid("topic() needs a name"))?, text(1)))
}

async fn selected(space: &Space, usage: &Usage) -> Result<Vec<Message>> {
    let (topic, key) = target(usage)?;
    let seen = space.read(topic).await?.into_iter().filter(|seen| key.is_none() || seen.key.as_deref() == key);
    Ok(seen.map(|seen| seen.message).collect())
}

async fn expect(space: &Space, matcher: &str, usage: &Usage) -> Result<()> {
    let end = Instant::now() + Duration::from_millis(usage.timeout);
    let (topic, _) = target(usage)?;
    loop {
        let messages = selected(space, usage).await?;
        let (pass, expected) = check(matcher, usage.args.first(), &messages)?;
        if pass != usage.not {
            return Ok(());
        }
        if Instant::now() >= end {
            let not = if usage.not { "not " } else { "" };
            return Err(PluginError::timeout(format!("Expected: {not}{expected}\nReceived: {}", shown(&messages))));
        }
        space.wait(topic, end).await;
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Kafka::default()).await
}
