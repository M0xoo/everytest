//! How EveryTest has an agent do some work: it gets a folder, a task in words and tools, and says what it did.
//!
//! A session is one agent, and `open` gets [`Target`](crate::connection::Target) with the options it was named with. What it
//! says is data: whether its work is right, only EveryTest finds out.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "agent";

/// Gets [`Work`], answers [`Worked`] when the agent has ended. More work in one session goes on from there, if the agent can.
/// `close` ends the agent wherever it is.
pub const WORK: &str = "work";
/// The event that carries [`Step`].
pub const STEP: &str = "step";

#[derive(Debug, Serialize, Deserialize)]
pub struct Work {
    /// Where it works, and all it may change.
    pub folder: PathBuf,
    pub task: String,
    #[serde(default)]
    pub tools: Vec<Tools>,
}

/// A server of the Model Context Protocol that speaks over stdin and stdout.
#[derive(Debug, Serialize, Deserialize)]
pub struct Tools {
    pub name: String,
    /// The program and its arguments.
    pub command: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Worked {
    /// Its last words.
    pub said: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    /// In dollars.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}

/// What it does right now, for people to follow.
#[derive(Debug, Serialize, Deserialize)]
pub struct Step {
    pub text: String,
}
