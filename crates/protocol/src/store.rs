//! How a server of EveryTest keeps what it knows: entries by name, changed together or not at all.
//!
//! A session is one such place, and `open` gets [`Target`](crate::connection::Target)
//! with what `server.yml` has for it. The actions are [`READ`], [`LIST`] and
//! [`WRITE`], and for files, such as pictures, [`KEEP`], [`FETCH`] and [`DROP`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "store";

/// Gets [`Read`], answers the [`Entry`] or `null`.
pub const READ: &str = "read";
/// Gets [`List`], answers a list of [`Entry`], sorted by the bytes of their keys.
pub const LIST: &str = "list";
/// Gets [`Write`], answers whether it was done. It does all of the changes or none, also when others write at the same time.
pub const WRITE: &str = "write";
/// Gets [`Keep`], answers `null` once the file is safe. One with the same name is replaced.
pub const KEEP: &str = "keep";
/// Gets [`Fetch`], answers the bytes of the file in base64, or `null`.
pub const FETCH: &str = "fetch";
/// Gets [`Drop`], answers `null` once the files are gone for good.
pub const DROP: &str = "drop";

#[derive(Debug, Serialize, Deserialize)]
pub struct Read {
    pub key: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct List {
    /// What the keys begin with.
    pub prefix: String,
    /// Only those that come later than this key.
    #[serde(default)]
    pub after: Option<String>,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub value: Value,
    /// Another one after each change, and never one that this key had before.
    pub version: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Write {
    pub changes: Vec<Change>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Change {
    pub key: String,
    /// The version it has to have now; `null` if it must not be there.
    pub version: Option<u64>,
    /// What it becomes; `null` removes it.
    pub value: Option<Value>,
    /// From when on it counts as gone, in seconds since 1970.
    #[serde(default)]
    pub expires: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Keep {
    pub name: String,
    /// In base64.
    pub bytes: String,
    /// From when on it counts as gone, in seconds since 1970.
    #[serde(default)]
    pub expires: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Fetch {
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Drop {
    /// What the names begin with.
    pub prefix: String,
}
