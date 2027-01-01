//! How a server of EveryTest keeps what it knows: entries by name, changed together or not at all.
//!
//! A session is one such place, and `open` gets [`Target`](crate::connection::Target)
//! with what `server.yml` has for it. The actions are [`READ`], [`LIST`] and
//! [`WRITE`]. Files, such as pictures, are for the kind in [`files`](crate::files).
//!
//! A key is a group, a `/` and a name that has no `/`, such as `run/acme/17` for `17` in the group `run/acme`. Only a whole group
//! is ever listed. A value has at most 300 KB, and one write at most 100 changes.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "storage";

/// Gets [`Read`], answers the [`Entry`] or `null`.
pub const READ: &str = "read";
/// Gets [`List`], answers a list of [`Entry`], sorted by the bytes of their names.
pub const LIST: &str = "list";
/// Gets [`Write`], answers whether it was done. It does all of the changes or none, also when others write at the same time.
pub const WRITE: &str = "write";

/// Gets [`Copy`], answers `null` once all that the session has is in that file, as it was at one moment. Others may go on writing.
/// Can be left out, and so can [`RESTORE`]: then backups are up to whoever runs the service behind the plugin. A plugin that has
/// them says so in its manifest's actions. One for [`files`](crate::files) has both too; one of both kinds copies all at once.
pub const COPY: &str = "copy";
/// Gets [`Restore`], answers `null`. Everything comes back or nothing does.
pub const RESTORE: &str = "restore";
/// Gets nothing, answers for how many more bytes there is room, or `null` if nobody has to care. Can be left out, which says the
/// same. With little room the server takes no new runs, so that there is enough left to delete some.
pub const ROOM: &str = "room";

#[derive(Debug, Serialize, Deserialize)]
pub struct Copy {
    /// It is not there yet.
    pub file: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Restore {
    pub file: PathBuf,
    /// Whether it takes the place of what is there. If not, and there is something, the plugin refuses.
    pub replace: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Read {
    pub key: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct List {
    pub group: String,
    /// Only those that come later than this name.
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
