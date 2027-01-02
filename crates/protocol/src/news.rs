//! How a server of EveryTest tells a pull request how its runs go, at the service that has the repository.
//!
//! A session is one such service, and `open` gets [`Target`](crate::connection::Target) with what `server.yml` has for it. The
//! action is [`TELL`].

use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "news";

/// Gets [`Tell`], answers [`Told`]. One at a time for the same project and pull request, and what is newer comes later or alone.
/// The same may come twice, as the server cannot know whether the service heard what it got no answer to. So look for what is there
/// already before you write another one. After an error with the code `invalid` it is not tried again, after others it is.
pub const TELL: &str = "tell";

#[derive(Debug, Serialize, Deserialize)]
pub struct Tell {
    /// The repository that the job of the run proved to be of, such as `acme/shop`.
    pub repository: String,
    /// What its CI service calls it, which stays the same when it is renamed.
    pub id: String,
    /// The address of the pull request. The run says so, and nobody proved it: only that it is below the repository.
    pub pull: String,
    /// The project of the server that it is about, such as `acme/shop`. Others can tell the same pull request.
    pub project: String,
    /// The same as a webhook gets. All in it that comes from tests is written by whoever wrote them.
    pub message: Box<RawValue>,
    /// What was answered the last time for this project and pull request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<Value>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Told {
    /// To be had again the next time, such as the number of a comment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<Value>,
}
