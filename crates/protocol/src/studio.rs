//! How a plugin adds pages to EveryTest Studio, and lines to a run or a failure.
//!
//! The plugin says what there is, Studio draws it: so all pages look alike, in light and in dark, and none has code of its own
//! in Studio. A session is one project that is open in Studio, and `open` gets [`Place`]. All texts are shown as they are,
//! without HTML. Studio leaves out a block that it does not know, and a field too, and shows the rest.
//!
//! An answer may take 10 seconds. After that the page says which plugin is slow.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Json, PluginError};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "studio";

/// Answers [`Pages`]. It comes once, after `open`.
pub const PAGES: &str = "pages";
/// Gets [`Ask`], answers [`Page`]. A page that the plugin does not have is an error with the code `invalid`.
pub const PAGE: &str = "page";
/// Gets [`Subject`], answers [`About`]. The code `unsupported` means that there is never anything to say about one.
pub const ABOUT: &str = "about";
/// Gets [`Act`], answers [`Done`]. An error with the code `invalid` is shown to the person, also for a button that it does not have.
pub const ACT: &str = "act";

/// Of a [`Block::Picture`], in bytes.
pub const LARGEST_PICTURE: usize = 5 << 20;

#[derive(Debug, Serialize, Deserialize)]
pub struct Place {
    /// What the project has for the plugin in its config, with the secrets in it.
    #[serde(default)]
    pub options: Map<String, Value>,
    /// The folder of the project, if Studio has it on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<PathBuf>,
    /// Such as `github.com/acme/shop`, if it has a repository.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Pages {
    #[serde(default)]
    pub pages: Vec<Entry>,
}

/// A page in the side bar.
#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    /// The page of Studio whose place it takes. The person is asked first, and Studio draws its own count of what failed above it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<Own>,
}

/// Pages of Studio that a plugin can replace. The list of runs is none of them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Own {
    Fixes,
    Tests,
    Machines,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub page: String,
    /// From the [`Target::Page`] that led here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Page {
    pub blocks: Vec<Block>,
    /// While the page is open Studio asks again after so many seconds, at least 3. Without it, only when the person does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub again: Option<u32>,
}

/// What `about` is asked for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Subject {
    /// The run of a server; one on this computer has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// What the server calls the project of the run, which may be another one than that of the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Without it, the whole run is meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<Test>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Test {
    pub file: String,
    pub line: u32,
    pub titles: Vec<String>,
    /// `passed` or `failed`.
    pub status: String,
    /// Why it failed, without secrets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Studio shows it apart from the result, with the name of the plugin. Whether a test passed is not the plugin's to say.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct About {
    #[serde(default)]
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "block", rename_all = "lowercase")]
pub enum Block {
    Sentence {
        text: String,
        #[serde(default)]
        tone: Tone,
    },
    List {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        rows: Vec<Row>,
    },
    /// Results in the order of time, oldest first, such as of one test in the last runs.
    Strip {
        name: String,
        cells: Vec<Cell>,
    },
    /// What took place at the same time, each lane under the other.
    Lanes {
        /// In milliseconds since 1970, as all times here.
        start: f64,
        end: f64,
        lanes: Vec<Lane>,
    },
    Picture {
        /// A PNG or JPEG in base64, at most [`LARGEST_PICTURE`] bytes before that.
        data: String,
        /// What it shows, for those who do not see it.
        name: String,
    },
    /// Names with what belongs to each.
    Fields {
        fields: Vec<Field>,
    },
    Action(Action),
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    #[default]
    Plain,
    Good,
    Bad,
    /// Such as a test that passed at its second try.
    Doubt,
    /// Of less weight than the rest.
    Quiet,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Row {
    pub text: String,
    /// Below it, smaller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
    /// At the right end, such as a time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    #[serde(default)]
    pub tone: Tone,
    /// The same test, run or machine over time, such as the last ten results.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cells: Vec<Cell>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<Target>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cell {
    pub tone: Tone,
    /// Shown when the pointer is on it, and read to those who do not see the colour.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<Target>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Lane {
    pub name: String,
    pub bars: Vec<Bar>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bar {
    pub name: String,
    pub start: f64,
    /// Missing while it goes on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<Target>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub text: String,
}

/// A button.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub id: String,
    pub name: String,
    /// Asked before it is done, for what cannot be undone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sure: Option<String>,
}

/// Where a press leads. Of links Studio only opens `http://` and `https://`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "to", rename_all = "lowercase")]
pub enum Target {
    Url {
        url: String,
    },
    /// A run of the server.
    Run {
        run: String,
    },
    /// Another page of this plugin, or the same one at another place.
    Page {
        page: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Act {
    pub action: String,
    /// New for each press. If it comes again, the answer got lost: the plugin does it once and answers the same.
    /// It has to remember this for as long as the session is open.
    pub press: String,
    /// Where the button was: a page, or a run or a test.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<Ask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<Subject>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Done {
    /// What came of it, such as `Ticket SHOP-12`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<Target>,
}

/// What Studio writes to `everytest pages`, which holds the plugins: a call for one of them, or [`START`], [`AGREE`] or [`REFUSE`].
#[derive(Debug, Serialize, Deserialize)]
pub struct Wish {
    pub id: u64,
    /// Its place among those that the config names.
    pub plugin: usize,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Json>,
}

/// Starts a plugin, also one that ended. Answers [`Begun`].
pub const START: &str = "start";
/// The person agreed to what [`Begun::Asks`] said, and it is started.
pub const AGREE: &str = "agree";
/// The person does not agree any more: it ends, and [`Begun::Asks`] comes again.
pub const REFUSE: &str = "refuse";

/// The first line that Studio gets.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct There {
    /// As the config calls them.
    #[serde(default)]
    pub plugins: Vec<String>,
    /// Why the config cannot be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Begun {
    Pages(Pages),
    /// It would run with the rights of this person, who has not agreed to it yet.
    Asks(String),
}

/// Each line after the first.
#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Json>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<PluginError>,
}

/// What Studio writes to `everytest recorder`: steps of a test, which are done in the page or terminal that the last ones left.
#[derive(Debug, Serialize, Deserialize)]
pub struct Steps {
    pub code: String,
    /// In a new page or terminal.
    #[serde(default)]
    pub starts_over: bool,
    /// They are about `terminal` instead of `page`.
    #[serde(default)]
    pub in_terminal: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn what_is_new_does_not_hide_the_rest() {
        let page: Page = serde_json::from_value(json!({ "blocks": [
            { "block": "map", "places": [] },
            { "block": "sentence", "text": "2 tests fail", "tone": "purple", "size": 3 },
            { "block": "list", "rows": [{ "text": "pays", "open": { "to": "phone", "number": 1 } }] },
            { "block": "action", "id": "ticket", "name": "Make a ticket" },
        ] }))
        .unwrap();
        assert!(matches!(&page.blocks[0], Block::Unknown));
        assert!(matches!(&page.blocks[1], Block::Sentence { text, tone: Tone::Unknown } if text == "2 tests fail"));
        assert!(matches!(&page.blocks[2], Block::List { rows, .. } if matches!(rows[0].open, Some(Target::Unknown))));
        assert!(matches!(&page.blocks[3], Block::Action(action) if action.id == "ticket"));
    }
}
