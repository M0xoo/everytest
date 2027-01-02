//! How a server of EveryTest keeps something open at a service for as long as a branch fails, such as an issue or an incident.
//!
//! A session is one place for such things, and `open` gets [`Target`](crate::connection::Target) with what `server.yml` has for
//! it. The action is [`TELL`].

use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};

pub use crate::news::{TELL, Told};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "alert";

/// What [`TELL`] gets, which answers [`Told`]. It comes when a branch begins to fail and when it passes again, one at a time. The
/// same may come twice, as the server cannot know whether the service heard what it got no answer to. After an error with the
/// code `invalid` it is not tried again, after others it is.
#[derive(Debug, Serialize, Deserialize)]
pub struct Alert {
    /// A UUID of version 4, the same from the first failure until it passes. There is never more than one thing with it.
    pub key: String,
    /// Whether it has to be open. Otherwise it is over, and there may be nothing with the key.
    pub is_open: bool,
    /// Whether it may have been closed by the server, so that it has to be opened again. What a person closed stays closed.
    #[serde(default)]
    pub again: bool,
    /// The same as a webhook gets. All in it that comes from tests is written by whoever wrote them.
    pub message: Box<RawValue>,
    /// What was answered the last time for this key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<Value>,
}
