//! What is in Redis or Valkey: filling it, asking it, and waiting until an app has written to it.

mod server;

use std::time::Duration;

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, View, from_json, serve, settings,
    to_json,
};
use everytest_service_sdk::{ANSWERS_WITHIN, Changes, fits, is_same};
use redis::{Cmd, Value as Answer, aio::MultiplexedConnection, cmd, pipe};
use serde::Deserialize;
use serde_json::{Map, Value, value::RawValue};
use tokio::time::{Instant, timeout};

use crate::server::{Servers, Space, told};

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "run", "Run a command with its arguments; answers what the server says"),
    (ActionKind::Act, "set", "Put a value at a key: a text or number, a list, or an object, which becomes a hash"),
    (ActionKind::Select, "key", "What is at a key"),
    (ActionKind::Select, "keys", "The names of the keys that fit a pattern such as `cart:*`, sorted"),
    (
        ActionKind::Read,
        "value",
        "The value: a text, a list, or an object with the fields of a hash or the scores of a sorted set",
    ),
    (ActionKind::Read, "address", "Where the server is, for the app to connect to"),
    (ActionKind::Read, VIEW, "The keys, and what kind of value they have"),
    (ActionKind::Expect, "toExist", "There is something at the key"),
    (ActionKind::Expect, "toHaveValue", "The value is this, or fits a regular expression"),
    (ActionKind::Expect, "toContain", "The value has this item, or these fields"),
    (ActionKind::Expect, "toHaveCount", "The value has so many items or fields, or so many keys fit"),
];

/// How many keys the report of a failure shows.
const SHOWN: usize = 20;

/// The option `redisOptions`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// Where every test gets a numbered database of its own: the address of a server, an image to start one from, or
    /// `redis` or `valkey` for the one that is installed.
    server: Option<String>,
    /// The address of the one database that all tests use.
    url: Option<String>,
    /// Whether all that is at the url from before is deleted first.
    fresh: bool,
}

#[derive(Default)]
struct Redis {
    servers: Servers,
}

impl Plugin for Redis {
    type Session = Space;

    fn name(&self) -> &str {
        "redis"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            (
                "server",
                "The address of a server, an image to start one from, or `redis` or `valkey` for the one that is installed",
            ),
            ("url", "The address of the one database that all tests use"),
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

    async fn open(&self, config: Option<&RawValue>, _: Events) -> Result<Space> {
        let setup: Setup = config.map(|config| from_json(Some(config))).transpose()?.unwrap_or_default();
        let options: Options = setup.options.map(|options| from_json(Some(&options))).transpose()?.unwrap_or_default();
        match (options.server, options.url) {
            (Some(server), None) => self.servers.space(&server).await,
            (None, Some(url)) => {
                let space = Space::named(&url).await?;
                if options.fresh {
                    ask(&space, cmd("FLUSHDB"), ANSWERS_WITHIN).await?;
                }
                Ok(space)
            }
            _ => Err(PluginError::invalid("redisOptions need a server, such as 'redis:8', or a url")),
        }
    }

    async fn call(&self, space: &Space, action: &str, params: Option<&RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        usage.refuse_lost(action)?;
        let limit = Duration::from_millis(usage.timeout);
        let text = |at: usize| {
            let text = usage.args.get(at).and_then(Value::as_str);
            text.ok_or_else(|| PluginError::invalid(format!("{action}() needs a text")))
        };
        match action {
            "run" => {
                let mut command = cmd(text(0)?);
                for value in &usage.args[1..] {
                    command.arg(written(value));
                }
                to_json(&read(ask(space, command, limit).await?))
            }
            "set" => {
                let value = usage.args.get(1).ok_or_else(|| PluginError::invalid("set() needs a key and a value"))?;
                set(space, text(0)?, value, limit).await?;
                to_json(&())
            }
            "value" => to_json(&value_of(space, &usage, limit).await?),
            "address" => to_json(space.address.as_str()),
            VIEW => to_json(&view(space).await?),
            matcher => {
                expect(space, matcher, &usage).await?;
                to_json(&())
            }
        }
    }

    async fn close(&self, space: &Space) -> Result<()> {
        self.servers.release(space);
        Ok(())
    }

    async fn shutdown(&self) {
        self.servers.shutdown().await;
    }
}

async fn within<T>(limit: Duration, work: impl Future<Output = redis::RedisResult<T>>) -> Result<T> {
    let answer = timeout(limit.max(ANSWERS_WITHIN), work).await;
    answer.map_err(|_| PluginError::timeout("The server gave no answer."))?.map_err(|error| told(&error))
}

async fn ask(space: &Space, command: Cmd, limit: Duration) -> Result<Answer> {
    let mut connection: MultiplexedConnection = space.connection.clone();
    within(limit, command.query_async(&mut connection)).await
}

/// Redis has only texts. What is not one is kept as JSON.
fn written(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), ToOwned::to_owned)
}

async fn set(space: &Space, key: &str, value: &Value, limit: Duration) -> Result<()> {
    let mut commands = pipe();
    commands.atomic();
    match value {
        Value::Array(items) => {
            commands.del(key).ignore();
            if !items.is_empty() {
                commands.rpush(key, items.iter().map(written).collect::<Vec<_>>()).ignore();
            }
        }
        Value::Object(fields) => {
            commands.del(key).ignore();
            if !fields.is_empty() {
                let fields: Vec<_> = fields.iter().map(|(name, value)| (name, written(value))).collect();
                commands.hset_multiple(key, &fields).ignore();
            }
        }
        value => {
            commands.set(key, written(value)).ignore();
        }
    }
    let mut connection = space.connection.clone();
    within(limit, commands.query_async(&mut connection)).await
}

/// An answer as JSON. Bytes that are no text become one as well as they can.
fn read(answer: Answer) -> Value {
    let object = |pairs: Vec<(Answer, Answer)>| {
        let name = |name| match read(name) {
            Value::String(name) => name,
            name => name.to_string(),
        };
        Value::Object(pairs.into_iter().map(|(key, value)| (name(key), read(value))).collect())
    };
    match answer {
        Answer::Nil => Value::Null,
        Answer::Int(whole) => whole.into(),
        Answer::BulkString(bytes) => String::from_utf8_lossy(&bytes).into(),
        Answer::SimpleString(text) | Answer::VerbatimString { text, .. } => text.into(),
        Answer::Okay => "OK".into(),
        Answer::Array(items) | Answer::Set(items) => items.into_iter().map(read).collect(),
        Answer::Map(pairs) => object(pairs),
        Answer::Double(number) => number.into(),
        Answer::Boolean(is) => is.into(),
        Answer::Attribute { data, .. } => read(*data),
        other => format!("{other:?}").into(),
    }
}

/// What was selected: the names of keys, or what is at one.
async fn value_of(space: &Space, usage: &Usage, limit: Duration) -> Result<Value> {
    let [selected] = &*usage.target else {
        return Err(PluginError::invalid("choose something with key() or keys() first"));
    };
    let name = selected.args.first().and_then(Value::as_str);
    let name = name.ok_or_else(|| PluginError::invalid(format!("{}() needs a text", selected.name)))?;
    if selected.name == "keys" {
        return Ok(names(space, name, limit).await?.into());
    }
    let mut command = cmd("TYPE");
    command.arg(name);
    let kind = read(ask(space, command, limit).await?);
    let (command, arguments): (&str, &[&str]) = match kind.as_str().unwrap_or_default() {
        "none" => return Ok(Value::Null),
        "string" => ("GET", &[]),
        "hash" => ("HGETALL", &[]),
        "list" => ("LRANGE", &["0", "-1"]),
        "set" => ("SMEMBERS", &[]),
        "zset" => ("ZRANGE", &["0", "-1", "WITHSCORES"]),
        "stream" => ("XRANGE", &["-", "+"]),
        kind => return Err(PluginError::invalid(format!("{name:?} is a {kind}; ask for it with run()"))),
    };
    let mut asked = cmd(command);
    asked.arg(name).arg(arguments);
    let answer = read(ask(space, asked, limit).await?);
    Ok(match (command, answer) {
        ("SMEMBERS", Value::Array(mut items)) => {
            items.sort_by(|one, other| one.as_str().cmp(&other.as_str()));
            items.into()
        }
        ("ZRANGE", Value::Array(pairs)) => {
            let pair = |pair: &Value| Some((pair[0].as_str()?.to_owned(), pair[1].clone()));
            Value::Object(pairs.iter().filter_map(pair).collect())
        }
        ("XRANGE", Value::Array(entries)) => entries.iter().map(entry).collect(),
        (_, answer) => answer,
    })
}

/// An entry of a stream, `[id, [name, value, …]]`, as an object.
fn entry(entry: &Value) -> Value {
    let mut fields = Map::from_iter([("id".to_owned(), entry[0].clone())]);
    for pair in entry[1].as_array().into_iter().flat_map(|parts| parts.chunks(2)) {
        if let [Value::String(name), value] = pair {
            fields.insert(name.clone(), value.clone());
        }
    }
    fields.into()
}

async fn names(space: &Space, pattern: &str, limit: Duration) -> Result<Vec<String>> {
    let (mut names, mut cursor) = (Vec::new(), 0_u64);
    loop {
        let mut command = cmd("SCAN");
        command.arg(cursor).arg("MATCH").arg(pattern).arg("COUNT").arg(1000);
        let answer = ask(space, command, limit).await?;
        let (next, some): (u64, Vec<String>) = redis::from_redis_value(answer).map_err(PluginError::internal)?;
        names.extend(some);
        cursor = next;
        if cursor == 0 {
            break;
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

async fn expect(space: &Space, matcher: &str, usage: &Usage) -> Result<()> {
    let end = Instant::now() + Duration::from_millis(usage.timeout);
    let mut changes: Changes = space.changes.clone();
    loop {
        let value = value_of(space, usage, end.saturating_duration_since(Instant::now())).await?;
        let (pass, expected) = check(matcher, usage.args.first(), &value)?;
        if pass != usage.not {
            return Ok(());
        }
        if Instant::now() >= end {
            let not = if usage.not { "not " } else { "" };
            let received = if value.is_null() { "nothing at this key".to_owned() } else { value.to_string() };
            return Err(PluginError::timeout(format!("Expected: {not}{expected}\nReceived: {received}")));
        }
        changes.wait(end).await;
    }
}

/// Whether this is what a test wants: Redis keeps numbers, truth values and JSON as texts.
fn has(wanted: &Value, value: &Value) -> bool {
    let is_number = wanted["fits"] == "closeTo"
        || wanted["fits"] == "any" && ["Boolean", "Number"].iter().any(|kind| wanted["wanted"] == *kind);
    let parsed = value.as_str().filter(|_| is_number).and_then(|text| serde_json::from_str(text).ok());
    match (wanted, value) {
        _ if let Some(fits) = fits(wanted, parsed.as_ref().unwrap_or(value), has) => fits,
        (Value::Number(_) | Value::Bool(_), Value::String(text)) => {
            serde_json::from_str(text).is_ok_and(|value| is_same(wanted, &value))
        }
        (Value::Array(wanted), Value::Array(items)) => {
            wanted.len() == items.len() && wanted.iter().zip(items).all(|(wanted, item)| has(wanted, item))
        }
        (Value::Object(all), Value::Object(fields)) => all.len() == fields.len() && has_fields(wanted, value),
        _ => is_same(wanted, value),
    }
}

/// Whether an object, or a text that is one in JSON, has the fields of `wanted`. It can have more.
fn has_fields(wanted: &Value, value: &Value) -> bool {
    let Some(wanted) = wanted.as_object().filter(|fields| !fields.contains_key("regex") && !fields.contains_key("fits")) else {
        return false;
    };
    let parsed = value.as_str().and_then(|text| serde_json::from_str::<Value>(text).ok());
    let fields = parsed.as_ref().unwrap_or(value).as_object();
    fields.is_some_and(|fields| wanted.iter().all(|(name, wanted)| fields.get(name).is_some_and(|value| has(wanted, value))))
}

/// Whether `value` is as it should be, and what that is.
fn check(matcher: &str, wanted: Option<&Value>, value: &Value) -> Result<(bool, String)> {
    let needs = |what: &str| PluginError::invalid(format!("{matcher}() needs {what}"));
    Ok(match matcher {
        "toExist" => (!value.is_null(), "something at this key".to_owned()),
        "toHaveValue" => {
            let wanted = wanted.ok_or_else(|| needs("a value"))?;
            (has(wanted, value), wanted.to_string())
        }
        "toContain" => {
            let wanted = wanted.ok_or_else(|| needs("an item or fields"))?;
            let pass = match value {
                Value::Array(items) => items.iter().any(|item| has(wanted, item) || has_fields(wanted, item)),
                Value::Object(fields) => {
                    has_fields(wanted, value) || wanted.as_str().is_some_and(|name| fields.contains_key(name))
                }
                _ => false,
            };
            (pass, format!("something with {wanted}"))
        }
        "toHaveCount" => {
            let count = wanted.and_then(Value::as_u64).ok_or_else(|| needs("a number"))?;
            let received = match value {
                Value::Null => 0,
                Value::Array(items) => items.len(),
                Value::Object(fields) => fields.len(),
                _ => 1,
            };
            (received as u64 == count, format!("{count} of them"))
        }
        _ => return Err(PluginError::unsupported(matcher)),
    })
}

async fn view(space: &Space) -> Result<View> {
    let names = names(space, "*", ANSWERS_WITHIN).await?;
    let mut lines = Vec::new();
    for name in names.iter().take(SHOWN) {
        let mut command = cmd("TYPE");
        command.arg(name);
        lines.push(format!("{} {name:?}", read(ask(space, command, ANSWERS_WITHIN).await?).as_str().unwrap_or_default()));
    }
    if names.len() > SHOWN {
        lines.push(format!("… and {} more", names.len() - SHOWN));
    }
    Ok(View { title: "Redis".into(), lines, ..View::default() })
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Redis::default()).await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn values_are_texts_in_redis_and_not_in_a_test() {
        let cart = json!({ "items": "2", "about": "{\"gift\":true}" });
        let pass = |matcher, wanted: Value, value: &Value| check(matcher, Some(&wanted), value).unwrap().0;
        assert!(pass("toHaveValue", json!({ "items": 2, "about": { "gift": true } }), &cart));
        assert!(!pass("toHaveValue", json!({ "items": 2 }), &cart));
        assert!(pass("toContain", json!({ "items": 2 }), &cart));
        assert!(pass("toContain", json!({ "id": 7 }), &json!(["{\"id\":6}", "{\"id\":7,\"to\":\"ann\"}"])));
        assert!(!pass("toHaveValue", json!([1, 2]), &json!(["1", "2", "3"])));
        assert!(!pass("toContain", json!("a"), &json!(["ab"])));
        let any = |kind| json!({ "fits": "any", "wanted": kind, "not": false });
        assert!(pass("toContain", json!({ "items": any("Number"), "about": any("Object") }), &cart));
        assert!(!pass("toContain", json!({ "about": any("Number") }), &cart));
    }
}
