//! How a server of EveryTest gets a machine for a run, and gives it back.
//!
//! A session is one place that has machines, and `open` gets [`Target`](crate::connection::Target) with what `server.yml` has for
//! it. The server chooses the name of a machine. So it can end one of which it never heard that it started.
//!
//! For runs to get onto the machines, the plugin also is a [`connection`](crate::connection): it has that among its `kinds` too,
//! and `open` with the options of [`Machine`] is a way to one machine.

use serde::{Deserialize, Serialize};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "machines";

/// Answers [`Offer`].
pub const OFFER: &str = "offer";
/// Gets [`Start`], and answers once the machine is on.
pub const START: &str = "start";
/// Gets [`Stop`], answers [`Stopped`]. A machine that is not there has stopped already.
pub const STOP: &str = "stop";
/// Answers the names of all machines that are on.
pub const LIST: &str = "list";

/// What each machine has, and the most that it can cost, in dollars.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    pub processors: u32,
    /// In GB.
    pub memory: u32,
    /// To start one.
    pub start: f64,
    /// For each minute, at the highest load.
    pub minute: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Start {
    pub name: String,
    /// After these it has to end by itself, even if nobody asks for it.
    pub minutes: u32,
}

/// What a [`Target`](crate::connection::Target) has as its options if it is one of these machines.
#[derive(Debug, Serialize, Deserialize)]
pub struct Machine {
    /// The name that [`Start`] gave it.
    pub machine: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Stop {
    pub name: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stopped {
    /// What it cost in dollars, if that is known. Otherwise the server counts the most that it can have been.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}
