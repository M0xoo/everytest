//! How a server of EveryTest gets a machine for a run, and gives it back.
//!
//! A session is one place that has machines, and `open` gets [`Target`](crate::connection::Target) with what `server.yml` has for
//! it. The server chooses the name of a machine. So it can end one of which it never heard that it started.
//!
//! For runs to get onto the machines, the plugin also is a [`connection`](crate::connection): it has that among its `kinds` too,
//! and `open` with the options of [`Machine`] beside those of `server.yml` is a way to one machine.

use serde::{Deserialize, Serialize};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "machines";

/// Answers [`Offer`].
pub const OFFER: &str = "offer";
/// Gets [`Start`], answers [`Started`]. It comes again until the machine is on, also from another server with the same store, so
/// one with this name that is there already is not started twice. The codes `invalid` and `unsupported` mean that it never can,
/// and the run is told why; after any other the server tries again.
pub const START: &str = "start";
/// Gets [`Stop`], answers [`Stopped`]. A machine that is not there has stopped already.
pub const STOP: &str = "stop";
/// Gets [`List`], answers the names of all machines that are on or start.
pub const LIST: &str = "list";

/// What each machine has if nobody wishes something else, and the most that any of them can cost, in dollars.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    pub processors: u32,
    /// In GB.
    pub memory: u32,
    /// To start one.
    pub start: f64,
    /// For each minute, at the highest load.
    pub minute: f64,
    /// How many seconds are paid for at least, however soon one ends.
    #[serde(default)]
    pub least: u32,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Start {
    /// The server that wants it. Several can have machines in one place, and none ends those of another.
    pub owner: String,
    pub name: String,
    /// After so many it has to end by itself, even if nobody asks for it.
    pub seconds: u32,
    #[serde(default)]
    pub wants: Wants,
}

/// What a run needs of its machines. A plugin has to refuse a wish that it does not know or cannot meet, so that nobody gets
/// something else without a word.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wants {
    /// Such as `linux`, `macos` or `windows`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    /// Such as `arm64` or `x64`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processor: Option<String>,
    /// In GB, at least.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory: Option<u32>,
    /// As the place that has the machines calls it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// All of which the machine has to have.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Started {
    /// Whether it can be used. If not, the server asks again a moment later.
    pub is_on: bool,
}

/// What a [`Target`](crate::connection::Target) has as its options if it is one of these machines.
#[derive(Debug, Serialize, Deserialize)]
pub struct Machine {
    /// The name that [`Start`] gave it.
    pub machine: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Stop {
    pub owner: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct List {
    /// Only its machines are meant.
    pub owner: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stopped {
    /// What it cost in dollars, if that is known. Otherwise the server counts the most that it can have been.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}
