//! What a plugin for secrets does: it knows the value of a name.

use serde::{Deserialize, Serialize};

/// What it has among the `kinds` of its manifest.
pub const KIND: &str = "secrets";

/// The action that answers with the value, as text. A name it does not know is `invalid`.
pub const GET: &str = "get";

#[derive(Debug, Serialize, Deserialize)]
pub struct Wanted {
    pub name: String,
}
