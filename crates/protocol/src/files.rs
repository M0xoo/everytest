//! How a server of EveryTest keeps files, such as pictures.
//!
//! A session is one such place, and `open` gets [`Target`](crate::connection::Target) with what `server.yml` has for it. No file has
//! more than 9 MB.

use serde::{Deserialize, Serialize};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "files";

/// Gets [`Keep`], answers `null` once the file is safe. One with the same name is replaced.
pub const KEEP: &str = "keep";
/// Gets [`Fetch`], answers the bytes of the file in base64, or `null`.
pub const FETCH: &str = "fetch";
/// Gets [`Drop`], answers `null` once the files are gone for good.
pub const DROP: &str = "drop";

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
    /// Whether nothing of them may be left, also where old versions are kept for a while.
    #[serde(default)]
    pub for_good: bool,
}
