//! Keeps what a server of EveryTest knows in a table of DynamoDB, and its files in a bucket of S3.
//!
//! Who asks is read from the environment, where AWS puts it for whatever runs there. No key is written down anywhere.

mod aws;
mod bucket;
mod table;

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result, Setting,
    connection::Target,
    files::{self, DROP, Drop, FETCH, Fetch, KEEP, Keep},
    from_json, serve,
    storage::{self, LIST, READ, Read, WRITE, Write},
    to_json,
};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};

use crate::{aws::Aws, bucket::Bucket, table::Table};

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
    ("region", "Where both are; without it, AWS_REGION says it"),
    ("endpoint", "The address of another server that talks like AWS"),
];

struct Plug;

struct Session {
    table: Option<Table>,
    bucket: Option<Bucket>,
}

impl Session {
    fn table(&self) -> Result<&Table> {
        self.table.as_ref().ok_or_else(|| PluginError::invalid("aws needs a `table` to keep this"))
    }

    fn bucket(&self) -> Result<&Bucket> {
        self.bucket.as_ref().ok_or_else(|| PluginError::invalid("aws needs a `bucket` to keep files"))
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
        vec![storage::KIND.into(), files::KIND.into()]
    }

    async fn open(&self, config: Option<&RawValue>, _events: Events) -> Result<Session> {
        let Target { options, .. } = from_json(config)?;
        let options: Options =
            serde_json::from_value(Value::Object(options)).map_err(|error| PluginError::invalid(error.to_string()))?;
        if options.table.is_none() && options.bucket.is_none() {
            return Err(PluginError::invalid("aws needs a `table`, a `bucket` or both"));
        }
        let aws = Aws::new(options.region, options.endpoint)?;
        let table = options.table.map(|name| Table::new(aws.clone(), name));
        Ok(Session { table, bucket: options.bucket.map(|name| Bucket::new(aws, name)) })
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            READ => to_json(&session.table()?.read(&from_json::<Read>(params)?.key).await?),
            LIST => to_json(&session.table()?.list(from_json(params)?).await?),
            WRITE => to_json(&session.table()?.write(from_json::<Write>(params)?.changes).await?),
            KEEP => {
                let Keep { name, bytes, expires } = from_json(params)?;
                let bytes = BASE64_STANDARD.decode(bytes).map_err(|error| PluginError::invalid(format!("{name}: {error}")))?;
                to_json(&session.bucket()?.keep(&name, bytes, expires).await?)
            }
            FETCH => {
                let bytes = session.bucket()?.fetch(&from_json::<Fetch>(params)?.name).await?;
                to_json(&bytes.map(|bytes| BASE64_STANDARD.encode(bytes)))
            }
            DROP => to_json(&session.bucket()?.drop(&from_json::<Drop>(params)?.prefix).await?),
            _ => Err(PluginError::unsupported(action)),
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
