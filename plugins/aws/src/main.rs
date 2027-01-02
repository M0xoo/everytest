//! Keeps what a server of EveryTest knows in a table of DynamoDB, and its files in a bucket of S3. Gives its runs MicroVMs of
//! Lambda.
//!
//! Who asks is read from the environment, where AWS puts it for whatever runs there. No key is written down anywhere.

mod aws;
mod bucket;
mod microvm;
mod table;

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result, Setting,
    connection::Target,
    files::{self, DROP, Drop, FETCH, Fetch, KEEP, Keep},
    from_json,
    machines::{self, OFFER, REACH, START, STOP, Stopped},
    serve,
    storage::{self, LIST, READ, Read, WRITE, Write},
    to_json,
};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};

use crate::{aws::Aws, bucket::Bucket, microvm::Microvms, table::Table};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    table: Option<String>,
    bucket: Option<String>,
    region: Option<String>,
    /// Another server that talks like AWS.
    endpoint: Option<String>,
}

const OPTIONS: &[(&str, &str)] = &[
    ("table", "The DynamoDB table that keeps the entries"),
    ("bucket", "The S3 bucket that keeps the files"),
    ("region", "Where all of it is; without it, AWS_REGION says it"),
    ("endpoint", "The address of another server that talks like AWS"),
    ("image", "For machines: the ARN of what is on their disk"),
    ("image-version", "The version of the image; without it, the newest"),
    ("processor", "What the image was made for: arm64 or x64"),
    ("memory", "What the image was made for, in GB"),
    ("start", "What a start costs at most, in dollars"),
    ("minute", "What a minute costs at most, in dollars"),
];

struct Plug;

enum Session {
    Store(Store),
    Machines(Microvms),
}

struct Store {
    table: Option<Table>,
    bucket: Option<Bucket>,
}

impl Store {
    fn table(&self) -> Result<&Table> {
        self.table.as_ref().ok_or_else(|| PluginError::invalid("aws needs a `table` to keep this"))
    }

    fn bucket(&self) -> Result<&Bucket> {
        self.bucket.as_ref().ok_or_else(|| PluginError::invalid("aws needs a `bucket` to keep files"))
    }

    async fn call(&self, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            READ => to_json(&self.table()?.read(&from_json::<Read>(params)?.key).await?),
            LIST => to_json(&self.table()?.list(from_json(params)?).await?),
            WRITE => to_json(&self.table()?.write(from_json::<Write>(params)?.changes).await?),
            KEEP => {
                let Keep { name, bytes, expires } = from_json(params)?;
                let bytes = BASE64_STANDARD.decode(bytes).map_err(|error| PluginError::invalid(format!("{name}: {error}")))?;
                to_json(&self.bucket()?.keep(&name, bytes, expires).await?)
            }
            FETCH => {
                let bytes = self.bucket()?.fetch(&from_json::<Fetch>(params)?.name).await?;
                to_json(&bytes.map(|bytes| BASE64_STANDARD.encode(bytes)))
            }
            DROP => {
                let Drop { prefix, for_good } = from_json(params)?;
                to_json(&self.bucket()?.drop(&prefix, for_good).await?)
            }
            _ => Err(PluginError::unsupported(action)),
        }
    }
}

impl Plugin for Plug {
    type Session = Session;

    fn name(&self) -> &str {
        "aws"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        Vec::new()
    }

    fn options(&self) -> Option<Vec<Setting>> {
        let settings =
            OPTIONS.iter().map(|(name, description)| Setting { name: (*name).into(), description: (*description).into() });
        Some(settings.collect())
    }

    fn kinds(&self) -> Vec<String> {
        vec![storage::KIND.into(), files::KIND.into(), machines::KIND.into()]
    }

    async fn open(&self, config: Option<&RawValue>, _events: Events) -> Result<Session> {
        let Target { options, .. } = from_json(config)?;
        let wrong = |error: serde_json::Error| PluginError::invalid(error.to_string());
        if options.contains_key("image") {
            let options = serde_json::from_value(Value::Object(options)).map_err(wrong)?;
            return Ok(Session::Machines(Microvms::new(options)?));
        }
        let options: Options = serde_json::from_value(Value::Object(options)).map_err(wrong)?;
        if options.table.is_none() && options.bucket.is_none() {
            return Err(PluginError::invalid("aws needs a `table`, a `bucket` or both, or an `image` for machines"));
        }
        let aws = Aws::new(options.region, options.endpoint)?;
        let table = options.table.map(|name| Table::new(aws.clone(), name));
        Ok(Session::Store(Store { table, bucket: options.bucket.map(|name| Bucket::new(aws, name)) }))
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match session {
            Session::Store(store) => store.call(action, params).await,
            Session::Machines(machines) => match action {
                OFFER => to_json(machines.offer()),
                START => to_json(&machines.start(from_json(params)?).await?),
                STOP => {
                    machines.stop(from_json(params)?).await?;
                    to_json(&Stopped::default())
                }
                machines::LIST => to_json(&machines.list(from_json(params)?).await?),
                REACH => to_json(&machines.reach(&from_json(params)?).await?),
                _ => Err(PluginError::unsupported(action)),
            },
        }
    }

    async fn close(&self, _session: &Session) -> Result<()> {
        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Plug).await
}
