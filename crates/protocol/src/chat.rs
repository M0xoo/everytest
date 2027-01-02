//! How a server of EveryTest writes to a channel of a chat: the plugin puts a message in the words that the chat takes, and the
//! server sends it, like every webhook.
//!
//! A session is one such chat, and `open` gets [`Target`](crate::connection::Target) with what `server.yml` has for it. The
//! action is [`WRITE`].

use serde::{Deserialize, Serialize};
use serde_json::{Value, value::RawValue};

/// What such a plugin has among the `kinds` of its manifest.
pub const KIND: &str = "chat";

/// Gets [`Write`], answers [`Written`].
pub const WRITE: &str = "write";

#[derive(Debug, Serialize, Deserialize)]
pub struct Write {
    /// The same as a webhook gets. All in it that comes from tests is written by whoever wrote them: it has to stay text.
    pub message: Box<RawValue>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Written {
    /// What the address of the channel gets, as JSON.
    pub body: Value,
}

/// What [`Write::message`] has that people want to read.
#[derive(Debug, Deserialize)]
pub struct Message {
    #[serde(rename = "type")]
    pub happened: String,
    /// Where people see the run.
    pub page: String,
    pub run: Run,
    #[serde(default)]
    pub failures: Vec<Failure>,
}

#[derive(Debug, Deserialize)]
pub struct Run {
    pub account: String,
    pub project: String,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub tests: usize,
    pub failed: usize,
    /// Why it was stopped.
    pub why: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Failure {
    pub titles: Vec<String>,
    pub file: String,
    pub line: u32,
    pub error: String,
}

impl Message {
    /// What happened, in one line.
    pub fn headline(&self) -> String {
        let Run { account, project, branch, tests, failed, .. } = &self.run;
        let plural = if *tests == 1 { "" } else { "s" };
        let what = match self.happened.as_str() {
            "run.failed" if *failed > 0 => format!("failed: {failed} of {tests} test{plural}"),
            "run.failed" => "failed".to_owned(),
            "run.recovered" => format!("passes again: {tests} test{plural}"),
            "run.passed" => format!("passed: {tests} test{plural}"),
            "run.started" => "began".to_owned(),
            "test.flaky" => "has tests that only passed when they were tried again".to_owned(),
            _ => "was stopped".to_owned(),
        };
        let on = branch.as_ref().map(|branch| format!(" on {}", short(branch, 100))).unwrap_or_default();
        format!("{account}/{project}{on} {what}")
    }

    /// The commit as people write it.
    pub fn commit(&self) -> Option<&str> {
        self.run.commit.as_ref()?.get(..7)
    }
}

impl Failure {
    /// Which test it is, and where.
    pub fn name(&self) -> String {
        format!("{} ({}:{})", short(&self.titles.join(" › "), 150), short(&self.file, 150), self.line)
    }

    /// The beginning of the error. Never empty, as some chats refuse that.
    pub fn reason(&self) -> String {
        if self.error.trim().is_empty() { "no message".to_owned() } else { short(&self.error, 300) }
    }
}

/// The first letters of a text, without those that nobody sees or that change the order of others.
pub fn short(text: &str, limit: usize) -> String {
    let is_hidden = |letter: &char| {
        letter.is_control() && !matches!(letter, '\n' | '\t')
            || matches!(letter, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
            || matches!(letter, '\u{e0000}'..='\u{e0fff}')
    };
    let mut seen = text.chars().filter(|letter| !is_hidden(letter));
    let mut short: String = seen.by_ref().take(limit).collect();
    if seen.next().is_some() {
        short.push('…');
    }
    short
}

/// As code in a line of Markdown: no links, no HTML, and nobody is called.
pub fn code(text: &str) -> String {
    format!("`{}`", without_ticks(&text.split_whitespace().collect::<Vec<_>>().join(" ")))
}

/// Text that cannot end the code it is in: with a letter that looks like a `.
pub fn without_ticks(text: &str) -> String {
    text.replace('`', "ˋ").replace('\r', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_text_has_only_what_people_see() {
        assert_eq!(short("a\u{1b}[31mb\n\u{202e}c", 9), "a[31mb\nc");
        assert_eq!(short("abc\u{200b}", 3), "abc");
        assert_eq!(short("abcd", 3), "abc…");
    }
}
