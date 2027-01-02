//! How EveryTest shows a proven repair to the people of a project: as a pull request, or whatever they have for that.
//!
//! `open` gets [`Target`](crate::connection::Target) with the options it was named with, and fails if nothing could be proposed
//! later, as an agent works for its money in between. All texts are plain and can hold anything a page or an agent said:
//! what they would mean in a pull request is for the plugin to take away.

use serde::{Deserialize, Serialize};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "publisher";

/// Gets a [`Proposal`], answers [`Proposed`]. It never merges, and leaves alone what a person has touched.
pub const PROPOSE: &str = "propose";

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Proposal {
    /// The commit that was repaired.
    pub base: String,
    /// The branch it is on, if that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onto: Option<String>,
    /// The branch for the repair. It is the same whenever this test is repaired for the same cause.
    pub branch: String,
    /// What the branches of all repairs for this cause begin with. One of them is enough for people to look at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    pub files: Vec<Change>,
    /// Where the test is, and its title.
    pub test: String,
    /// Why it failed.
    pub cause: String,
    /// What was seen to be right about the repair, one thing each.
    pub seen: Vec<String>,
    /// The last words of the agent, which nobody checked.
    #[serde(default)]
    pub said: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Change {
    /// From the top of the repository, with `/`.
    pub path: String,
    /// What is in it now, as base64; nothing if it is gone.
    pub content: Option<String>,
    #[serde(default)]
    pub executable: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Proposed {
    pub state: State,
    /// Where people see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Why it was left.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Opened,
    /// It was there, and has this repair now.
    Renewed,
    /// Nothing was changed.
    Left,
}
