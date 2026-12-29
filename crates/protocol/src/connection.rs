//! What a connection says and is told: it starts one program on another machine and passes bytes both ways.
//!
//! A session is one such program. `open` gets [`Target`]; the action [`START`] gets [`Start`], once, and [`WRITE`] gets
//! [`Data`] for the program's stdin. The events [`DATA`], [`SAID`] and [`ENDED`] tell what the program does.

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

/// What a connection has among the `kinds` of its manifest.
pub const KIND: &str = "connection";

pub const START: &str = "start";
/// Answered once it can take more.
pub const WRITE: &str = "write";

/// Carries [`Data`]: what the program wrote to its stdout, in order.
pub const DATA: &str = "data";
/// Carries [`Said`]: what the program, or whatever connects to the machine, has to say to people.
pub const SAID: &str = "said";
/// Carries [`Ended`], after all data.
pub const ENDED: &str = "ended";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Target {
    /// Where the file is that names the plugin, such as `machines.yml`.
    pub directory: std::path::PathBuf,
    /// What that file has for it besides `plugin`.
    pub options: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Start {
    /// A line for the shell of that machine.
    pub command: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Data {
    /// In base64.
    #[serde(serialize_with = "encode", deserialize_with = "decode")]
    pub data: Vec<u8>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Said {
    pub text: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ended {
    /// What the program ended with, if that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
    /// Why there is no connection, if it is that which ended.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lost: Option<String>,
}

fn encode<S: Serializer>(data: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&BASE64_STANDARD.encode(data))
}

fn decode<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    BASE64_STANDARD.decode(String::deserialize(deserializer)?).map_err(D::Error::custom)
}
