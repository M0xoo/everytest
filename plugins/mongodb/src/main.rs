//! What is in MongoDB: filling it, asking it, and waiting until an app has written to it.

mod server;

use std::time::Duration;

use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting, Setup, Usage, VIEW, View, from_json, serve, settings,
    to_json,
};
use everytest_service_sdk::{fits, is_same};
use mongodb::bson::{Bson, Document, doc};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use tokio::time::{Instant, timeout};
use tokio_stream::StreamExt;

use crate::server::{Servers, Space, limited, told};

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "insert", "Add a document, or a list of them, to a collection"),
    (ActionKind::Act, "run", "Run a database command, given as an object; answers what the server says"),
    (ActionKind::Select, "find", "The documents of a collection, or those that fit a filter"),
    (ActionKind::Read, "documents", "The documents, as objects"),
    (ActionKind::Read, "document", "The only document, as an object"),
    (ActionKind::Read, "count", "How many documents there are"),
    (ActionKind::Read, "address", "Where the database is, for the app to connect to"),
    (ActionKind::Read, VIEW, "The collections, and how many documents each has"),
    (ActionKind::Expect, "toHaveCount", "There are so many documents"),
    (ActionKind::Expect, "toBeEmpty", "There is no document"),
    (ActionKind::Expect, "toHaveDocuments", "The documents are these, in this order; each can have more fields"),
    (ActionKind::Expect, "toContainDocument", "One of the documents has these fields"),
];

/// How many documents the report of a failure shows.
const SHOWN: usize = 10;

/// The option `mongodbOptions`.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct Options {
    /// Where every test gets a database of its own: the address of a server, an image to start one from, or `mongodb`
    /// for the one that is installed.
    server: Option<String>,
    /// The address of the one database that all tests use.
    url: Option<String>,
    /// Whether all documents at the url from before are deleted first.
    fresh: bool,
}

#[derive(Default)]
struct Mongodb {
    servers: Servers,
}

impl Plugin for Mongodb {
    type Session = Space;

    fn name(&self) -> &str {
        "mongodb"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("server", "The address of a server, an image to start one from, or `mongodb` for the one that is installed"),
            ("url", "The address of the one database that all tests use"),
            ("fresh", "Whether all documents at the url from before are deleted first"),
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
                    space.clear().await?;
                }
                Ok(space)
            }
            _ => Err(PluginError::invalid("mongodbOptions need a server, such as 'mongo:8', or a url")),
        }
    }

    async fn call(&self, space: &Space, action: &str, params: Option<&RawValue>) -> Result<Json> {
        let usage: Usage = params.map(|params| from_json(Some(params))).transpose()?.unwrap_or_default();
        usage.refuse_lost(action)?;
        let limit = Duration::from_millis(usage.timeout);
        match action {
            "insert" => {
                let name = usage.args.first().and_then(Value::as_str);
                let documents: Vec<_> = match usage.args.get(1) {
                    Some(Value::Array(all)) => all.iter().map(written).collect::<Result<_>>()?,
                    Some(one) => vec![written(one)?],
                    None => Vec::new(),
                };
                let (Some(name), false) = (name, documents.is_empty()) else {
                    return Err(PluginError::invalid("insert() needs a collection and a document"));
                };
                let collection = space.database.collection::<Document>(name);
                within(limit, collection.insert_many(documents).into_future()).await?;
                to_json(&())
            }
            "run" => {
                let command = usage.args.first().ok_or_else(|| PluginError::invalid("run() needs a command"))?;
                let mut answer = within(limit, space.database.run_command(written(command)?).into_future()).await?;
                if let Some(error) = answer.get_array("writeErrors").ok().and_then(|errors| errors.first()?.as_document()) {
                    return Err(PluginError::invalid(error.get_str("errmsg").unwrap_or("the write failed")));
                }
                for name in ["$clusterTime", "operationTime"] {
                    answer.remove(name);
                }
                to_json(&read(answer))
            }
            "documents" => to_json(&find(space, &usage, limit).await?),
            "document" => match &mut *find(space, &usage, limit).await? {
                [document] => to_json(document),
                documents => Err(PluginError::invalid(format!("{} documents, not one", documents.len()))),
            },
            "count" => to_json(&find(space, &usage, limit).await?.len()),
            "address" => to_json(&space.address),
            VIEW => {
                let mut lines = Vec::new();
                for name in space.collections().await? {
                    let collection = space.database.collection::<Document>(&name);
                    let count = within(limit, collection.estimated_document_count().into_future()).await?;
                    lines.push(format!("collection {name:?}: {count} documents"));
                }
                to_json(&View { title: "MongoDB".into(), lines, ..View::default() })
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

async fn within<T>(limit: Duration, work: impl Future<Output = mongodb::error::Result<T>>) -> Result<T> {
    let answer = timeout(limited(limit), work).await;
    answer.map_err(|_| PluginError::timeout("The server gave no answer."))?.map_err(|error| told(&error))
}

/// A document from its JSON, in which `{ "$oid": "…" }` and the like stand for what JSON does not have.
fn written(value: &Value) -> Result<Document> {
    match Bson::try_from(value.clone()) {
        Ok(Bson::Document(document)) => Ok(document),
        Ok(_) => Err(PluginError::invalid("a document has to be an object")),
        Err(error) => Err(PluginError::invalid(error.to_string())),
    }
}

fn read(document: Document) -> Value {
    Bson::Document(document).into_relaxed_extjson()
}

/// The documents that were selected, in the order in which they were added.
async fn find(space: &Space, usage: &Usage, limit: Duration) -> Result<Vec<Value>> {
    let [selected] = &*usage.target else {
        return Err(PluginError::invalid("choose documents with find() first"));
    };
    let name = selected.args.first().and_then(Value::as_str);
    let name = name.ok_or_else(|| PluginError::invalid("find() needs the name of a collection"))?;
    let filter = selected.args.get(1).map(written).transpose()?.unwrap_or_default();
    let collection = space.database.collection::<Document>(name);
    let work = async {
        let mut found = collection.find(filter).sort(doc! { "$natural": 1 }).await?;
        let mut documents = Vec::new();
        while let Some(document) = found.next().await {
            documents.push(read(document?));
        }
        Ok(documents)
    };
    within(limit, work).await
}

async fn expect(space: &Space, matcher: &str, usage: &Usage) -> Result<()> {
    let end = Instant::now() + Duration::from_millis(usage.timeout);
    let mut changes = space.changes.clone();
    loop {
        let documents = find(space, usage, end.saturating_duration_since(Instant::now())).await?;
        let (pass, expected) = check(matcher, usage.args.first(), &documents)?;
        if pass != usage.not {
            return Ok(());
        }
        if Instant::now() >= end {
            let not = if usage.not { "not " } else { "" };
            return Err(PluginError::timeout(format!("Expected: {not}{expected}\nReceived: {}", shown(&documents))));
        }
        changes.wait(end).await;
    }
}

/// Whether the documents are as they should be, and what that is.
fn check(matcher: &str, wanted: Option<&Value>, documents: &[Value]) -> Result<(bool, String)> {
    let needs = |what: &str| PluginError::invalid(format!("{matcher}() needs {what}"));
    Ok(match matcher {
        "toHaveCount" => {
            let count = wanted.and_then(Value::as_u64).ok_or_else(|| needs("a number"))?;
            (documents.len() as u64 == count, format!("{count} documents"))
        }
        "toBeEmpty" => (documents.is_empty(), "no documents".into()),
        "toHaveDocuments" => {
            let wanted = wanted.and_then(Value::as_array).ok_or_else(|| needs("a list of documents"))?;
            let pass = wanted.len() == documents.len()
                && wanted.iter().zip(documents).all(|(wanted, document)| is_like(wanted, document));
            (pass, wanted.iter().map(|document| format!("\n  {document}")).collect())
        }
        "toContainDocument" => {
            let wanted = wanted.filter(|wanted| wanted.is_object()).ok_or_else(|| needs("an object"))?;
            (documents.iter().any(|document| is_like(wanted, document)), format!("a document like {wanted}"))
        }
        _ => return Err(PluginError::unsupported(matcher)),
    })
}

fn is_like(wanted: &Value, document: &Value) -> bool {
    if let Some(fits) = fits(wanted, document, has) {
        return fits;
    }
    let fields = wanted.as_object();
    fields.is_some_and(|fields| fields.iter().all(|(name, wanted)| document.get(name).is_some_and(|value| has(wanted, value))))
}

/// Whether this is what a test wants. The text of an id or a date is enough.
fn has(wanted: &Value, value: &Value) -> bool {
    match (wanted, value) {
        _ if let Some(fits) = fits(wanted, value, has) => fits,
        (Value::Array(wanted), Value::Array(items)) => {
            wanted.len() == items.len() && wanted.iter().zip(items).all(|(wanted, item)| has(wanted, item))
        }
        (Value::String(_), Value::Object(fields)) if fields.len() == 1 => {
            ["$oid", "$date"].iter().filter_map(|name| fields.get(*name)).any(|text| wanted == text)
        }
        (Value::Object(all), Value::Object(fields)) => all.len() == fields.len() && is_like(wanted, value),
        _ => is_same(wanted, value),
    }
}

fn shown(documents: &[Value]) -> String {
    if documents.is_empty() {
        return "no documents".into();
    }
    let mut lines: Vec<_> = documents.iter().take(SHOWN).map(|document| format!("\n  {document}")).collect();
    if documents.len() > SHOWN {
        lines.push(format!("\n  … and {} more", documents.len() - SHOWN));
    }
    lines.concat()
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Mongodb::default()).await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_test_says_only_what_it_cares_about() {
        let order = json!({ "_id": { "$oid": "65f000000000000000000001" }, "total": 3.0, "at": { "$date": "2030-01-02T03:04:05Z" }, "to": { "name": "Ada", "tags": [1, 2] } });
        let is_like = |wanted: Value| is_like(&wanted, &order);
        assert!(is_like(json!({ "_id": "65f000000000000000000001", "total": 3 })));
        assert!(is_like(
            json!({ "at": "2030-01-02T03:04:05Z", "to": { "name": { "regex": "^A", "flags": "" }, "tags": [1, 2] } })
        ));
        assert!(!is_like(json!({ "to": { "name": "Ada" } })));
        assert!(!is_like(json!({ "gone": null })));
    }
}
