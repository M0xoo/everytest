//! How a server of EveryTest finds out which repository a CI job belongs to, without a secret that somebody has to keep: the service
//! that runs the job gives it a token that says so, and that only this server can use.
//!
//! A session is one such service, and `open` gets [`Target`](crate::connection::Target) with what `server.yml` has for it. The
//! actions are [`CHECK`] and, if the plugin has it, [`READY`].

use serde::{Deserialize, Serialize};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "ci";

/// Gets [`Check`], answers [`Job`]. An error with the code `invalid` is shown to whoever sent the token.
pub const CHECK: &str = "check";

/// Gets nothing, answers `null` if the service can be asked for what proves its tokens. An error says why not, and
/// `everytest server check` shows it. Can be left out.
pub const READY: &str = "ready";

#[derive(Debug, Serialize, Deserialize)]
pub struct Check {
    pub token: String,
    /// The address of the server. A token that was made for somebody else is refused.
    pub audience: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Job {
    /// Its name with all it is in, such as `acme/shop`.
    pub repository: String,
    /// Stays the same when the repository is renamed, and is never given to another one.
    pub id: String,
}
