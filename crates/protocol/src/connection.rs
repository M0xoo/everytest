//! What a connection says and is told: it starts one program on another machine and passes bytes both ways.
//!
//! A session is one such program. `open` gets [`Target`]; the action [`START`] gets [`Start`], once, and [`WRITE`] gets
//! [`Data`] for the program's stdin. The events [`DATA`], [`SAID`] and [`ENDED`] tell what the program does.

use std::collections::HashMap;

use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

/// What a connection has among the `kinds` of its manifest.
pub const KIND: &str = "connection";
/// What it has there, too, if the machine is started for one run and ends with it.
pub const SANDBOX: &str = "sandbox";
/// And this, if what is in a sandbox is there the next time, and a test may wait in it after `close`.
pub const STAYS: &str = "stays";
/// The variable by which a sandbox tells EveryTest in it which of several places on one computer it is.
pub const PLACE: &str = "EVERYTEST_PLACE";

pub const START: &str = "start";
/// Answered once it can take more.
pub const WRITE: &str = "write";

/// What a sandbox may have: gets [`Ports`] of services on this computer, and answers with [`Reached`].
pub const REACH: &str = "reach";

/// Carries [`Data`]: what the program wrote to its stdout, in order.
pub const DATA: &str = "data";
/// Carries [`Said`]: what the program, or whatever connects to the machine, has to say to people.
pub const SAID: &str = "said";
/// Carries [`Ended`], after all data.
pub const ENDED: &str = "ended";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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
    /// For a sandbox on the computer where EveryTest runs: the same as a program of this computer and its arguments, for
    /// those that can start it as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub here: Vec<String>,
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

#[derive(Debug, Serialize, Deserialize)]
pub struct Ports {
    /// Open on 127.0.0.1 of this computer.
    pub ports: Vec<u16>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Reached {
    /// Where the sandbox itself reaches what has such a port, like `172.17.0.3:5432`. EveryTest passes on the others.
    pub places: HashMap<u16, String>,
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
