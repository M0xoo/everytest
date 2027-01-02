//! The files an app keeps in S3, or in a server that speaks like it: putting them there, reading them, and waiting until
//! the app has written one.

mod s3;
mod server;

use std::{path::PathBuf, time::Duration};

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, View, from_json, serve, settings,
    to_json,
};
use everytest_service_sdk::{Changes, Message, is_same};
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use tokio::time::{Instant, timeout_at};

use crate::server::{Servers, Space};

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "put", "Write a text to a key, or an object as JSON; `{ type }` can follow"),
    (ActionKind::Act, "putFile", "Write a file of the project to a key; `{ type }` can follow"),
    (ActionKind::Select, "object", "What is at a key"),
    (ActionKind::Select, "objects", "All that is there, or whose key begins with a text"),
    (ActionKind::Read, "value", "What is in it: a text, or what its JSON says"),
    (ActionKind::Read, "about", "Its { size, type }"),
    (ActionKind::Read, "keys", "The keys, sorted"),
    (ActionKind::Read, "address", "Where the bucket is, with the key and the secret to sign in with"),
    (ActionKind::Read, VIEW, "The keys that are there"),
    (ActionKind::Expect, "toExist", "There is something at the key"),
    (ActionKind::Expect, "toHaveValue", "This is in it, or it fits a regular expression"),
    (ActionKind::Expect, "toHaveCount", "There are so many"),
];

/// How many keys, and how much of a text, the report of a failure shows.
const KEYS: usize = 20;
const TEXT: usize = 1000;
const PLAIN: &str = "text/plain; charset=utf-8";

/// The option `s3Options`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// Where every test gets a bucket of its own: the address of a server, or an image to start one from.
    server: Option<String>,
    /// The address of the one bucket that all tests use.
    url: Option<String>,
    /// Whether all that is at the url from before is deleted first.
    fresh: bool,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct How {
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Default)]
struct S3 {
    servers: Servers,
}

struct Session {
    space: Space,
    directory: PathBuf,
}

impl Plugin for S3 {
    type Session = Session;

    fn name(&self) -> &str {
        "s3"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("server", "The address of a server, or an image to start one from"),
            ("url", "The address of the one bucket that all tests use"),
            ("fresh", "Whether all that is at the url from before is deleted first"),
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

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Session> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        let space = match (options.server, options.url) {
            (Some(server), None) => self.servers.space(&server).await?,
            (None, Some(url)) => {
                let space = Space::named(&url)?;
                if options.fresh {
                    space.client.empty(&space.bucket).await?;
                }
                space
            }
            _ => {
                return Err(PluginError::invalid("s3Options need a server, such as 'versity/versitygw:v1.12.0', or a url"));
            }
        };
        Ok(Session { space, directory: setup.directory })
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        usage.refuse_lost(action)?;
        let Space { client, bucket, address, .. } = &session.space;
        match action {
            "put" | "putFile" => {
                let (Some(key), Some(value)) = (usage.args.first().and_then(Value::as_str), usage.args.get(1)) else {
                    return Err(PluginError::invalid(format!("{action}() needs a key, and what to write")));
                };
                let how = usage.args.get(2).map(|how| serde_json::from_value(how.clone())).transpose();
                let how: How = how.map_err(|error| PluginError::invalid(error.to_string()))?.unwrap_or_default();
                let (usual, body) = match (action, value) {
                    ("putFile", value) => {
                        let path = value.as_str().ok_or_else(|| PluginError::invalid("putFile() needs the path of a file"))?;
                        let body = tokio::fs::read(session.directory.join(path)).await;
                        let body = body.map_err(|error| PluginError::invalid(format!("cannot read {path}: {error}")))?;
                        ("application/octet-stream", body)
                    }
                    (_, Value::String(text)) => (PLAIN, text.clone().into_bytes()),
                    (_, value) => ("application/json", value.to_string().into_bytes()),
                };
                client.put(bucket, key, how.kind.as_deref().unwrap_or(usual), body).await?;
                to_json(&())
            }
            "value" => to_json(&value(&session.space, key(&usage)?).await?),
            "about" => {
                let about = client.about(bucket, key(&usage)?).await?;
                to_json(&about.map(|about| json!({ "size": about.size, "type": about.kind })))
            }
            "keys" => to_json(&client.keys(bucket, prefix(&usage)?).await?),
            "address" => to_json(address.as_str()),
            VIEW => to_json(&View { title: "S3".into(), lines: listed(&client.keys(bucket, "").await?), ..View::default() }),
            matcher => {
                expect(&session.space, matcher, &usage).await?;
                to_json(&())
            }
        }
    }

    async fn close(&self, session: &Session) -> Result<()> {
        Servers::release(&session.space);
        Ok(())
    }

    async fn shutdown(&self) {
        self.servers.shutdown().await;
    }
}

fn key(usage: &Usage) -> Result<&str> {
    let selected = usage.target.last().filter(|selected| selected.name == "object");
    let key = selected.and_then(|selected| selected.args.first()?.as_str());
    key.ok_or_else(|| PluginError::invalid("choose something with object() and its key first"))
}

fn prefix(usage: &Usage) -> Result<&str> {
    match usage.target.last().filter(|selected| selected.name == "objects") {
        Some(selected) => Ok(selected.args.first().and_then(Value::as_str).unwrap_or_default()),
        None => Err(PluginError::invalid("choose something with objects() first")),
    }
}

fn listed(keys: &[String]) -> Vec<String> {
    let mut lines: Vec<_> = keys.iter().take(KEYS).cloned().collect();
    if keys.len() > KEYS {
        lines.push(format!("… and {} more", keys.len() - KEYS));
    }
    lines
}

async fn value(space: &Space, key: &str) -> Result<Value> {
    let body = space.client.get(&space.bucket, key).await?;
    Ok(body.map_or(Value::Null, |body| Message::new(String::new(), &body).body))
}

/// Whether it is as it should be, what that is, and what is there.
async fn look(space: &Space, matcher: &str, usage: &Usage) -> Result<(bool, String, String)> {
    let needs = |what: &str| PluginError::invalid(format!("{matcher}() needs {what}"));
    let wanted = usage.args.first();
    Ok(match matcher {
        "toExist" => {
            let is_there = space.client.about(&space.bucket, key(usage)?).await?.is_some();
            let keys = if is_there { Vec::new() } else { space.client.keys(&space.bucket, "").await? };
            let received = if is_there { "something".into() } else { format!("nothing; there is {}", all(&keys)) };
            (is_there, "something at this key".into(), received)
        }
        "toHaveValue" => {
            let wanted = wanted.ok_or_else(|| needs("a value"))?;
            let value = value(space, key(usage)?).await?;
            let shown: String = value.to_string().chars().take(TEXT).collect();
            (is_same(wanted, &value), wanted.to_string(), if value.is_null() { "nothing".into() } else { shown })
        }
        "toHaveCount" => {
            let count = wanted.and_then(Value::as_u64).ok_or_else(|| needs("a number"))?;
            let keys = space.client.keys(&space.bucket, prefix(usage)?).await?;
            (keys.len() as u64 == count, format!("{count} of them"), format!("{}: {}", keys.len(), all(&keys)))
        }
        _ => return Err(PluginError::unsupported(matcher)),
    })
}

fn all(keys: &[String]) -> String {
    if keys.is_empty() { "nothing".into() } else { listed(keys).iter().map(|key| format!("\n  {key}")).collect() }
}

async fn expect(space: &Space, matcher: &str, usage: &Usage) -> Result<()> {
    let end = Instant::now() + Duration::from_millis(usage.timeout);
    // S3 tells nobody of changes, so it has to be asked again.
    let mut changes = Changes::new(None, false);
    let mut last = None;
    loop {
        let limit = end.max(Instant::now() + everytest_service_sdk::ANSWERS_WITHIN);
        let looked = timeout_at(limit, look(space, matcher, usage)).await;
        let (pass, expected, received) = match (looked, last) {
            (Ok(looked), _) => looked?,
            (Err(_), Some(last)) => last,
            (Err(_), None) => return Err(PluginError::timeout("The server gave no answer.")),
        };
        if pass != usage.not {
            return Ok(());
        }
        if Instant::now() >= end {
            let not = if usage.not { "not " } else { "" };
            return Err(PluginError::timeout(format!("Expected: {not}{expected}\nReceived: {received}")));
        }
        last = Some((pass, expected, received));
        changes.wait(end).await;
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(S3::default()).await
}
