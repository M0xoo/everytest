//! How a server of EveryTest finds out who somebody is: it sends their browser to a page and hears from it again.
//!
//! A session is one way to sign in, and `open` gets [`Target`](crate::connection::Target) with what `server.yml` has for it. [`BEGIN`] comes before the browser
//! leaves, [`FINISH`] when it is back.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "sign-in";

/// Gets [`Begin`], answers [`Page`].
pub const BEGIN: &str = "begin";
/// Gets [`Finish`], answers [`Person`]. An error with the code `invalid` is shown to the person.
pub const FINISH: &str = "finish";

#[derive(Debug, Serialize, Deserialize)]
pub struct Begin {
    /// Where the browser has to come back to.
    pub back: String,
    /// What it has to bring back as `state`.
    pub state: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Page {
    pub url: String,
    /// What [`Finish`] gets again. The browser never sees it.
    #[serde(default)]
    pub kept: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Finish {
    pub back: String,
    pub kept: String,
    /// What the browser brought in the address.
    pub query: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Person {
    /// Stays the same when they change their name, and is never given to somebody else.
    pub id: String,
    /// For people to read.
    pub name: String,
    /// When they came to the service, in seconds since 1970, if it says so. A server may give less to somebody who is new there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
}
