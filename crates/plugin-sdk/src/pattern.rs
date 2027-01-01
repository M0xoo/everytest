//! Texts that a test looks for.

use serde_json::Value;

use crate::{PluginError, Result};

/// What a text has to be like.
#[derive(Debug)]
pub enum Pattern {
    Text { text: String, is_exact: bool },
    Regex(regress::Regex),
}

impl Pattern {
    pub fn parse(value: &Value, is_exact: bool) -> Result<Self> {
        if let Some(text) = value.as_str() {
            return Ok(Self::Text { text: text.to_owned(), is_exact });
        }
        let source = value["regex"].as_str().ok_or_else(|| PluginError::invalid("expected a text or a regular expression"))?;
        let flags = value["flags"].as_str().unwrap_or_default().replace(['g', 'y'], "");
        let regex = regress::Regex::with_flags(source, flags.as_str());
        regex.map(Self::Regex).map_err(|error| PluginError::invalid(error.to_string()))
    }

    /// The parts of `text` that fit, as ranges of bytes.
    pub fn find(&self, text: &str) -> Vec<(usize, usize)> {
        match self {
            Self::Regex(regex) => {
                regex.find_iter(text).map(|found| (found.start(), found.end())).filter(|(start, end)| start < end).collect()
            }
            Self::Text { text: wanted, .. } if wanted.is_empty() => Vec::new(),
            Self::Text { text: wanted, is_exact: true } => {
                text.match_indices(wanted.as_str()).map(|(start, found)| (start, start + found.len())).collect()
            }
            Self::Text { text: wanted, is_exact: false } => {
                let mut found = Vec::new();
                let mut start = 0;
                while let Some(rest) = text.get(start..).filter(|rest| !rest.is_empty()) {
                    start += match begins_with(rest, wanted) {
                        Some(length) => {
                            found.push((start, start + length));
                            length
                        }
                        None => rest.chars().next().map_or(1, char::len_utf8),
                    };
                }
                found
            }
        }
    }

    pub fn is_all_of(&self, text: &str) -> bool {
        match self {
            Self::Text { text: wanted, .. } => text == wanted,
            Self::Regex(regex) => regex.find(text).is_some(),
        }
    }

    pub fn is_in(&self, text: &str) -> bool {
        match self {
            Self::Text { text: wanted, .. } => text.contains(wanted.as_str()),
            Self::Regex(regex) => regex.find(text).is_some(),
        }
    }
}

/// How many bytes at the beginning of `text` are `wanted`, whatever their case.
fn begins_with(text: &str, wanted: &str) -> Option<usize> {
    let mut characters = text.char_indices();
    for wanted in wanted.chars() {
        let (_, character) = characters.next()?;
        if character != wanted && !character.to_lowercase().eq(wanted.to_lowercase()) {
            return None;
        }
    }
    Some(characters.next().map_or(text.len(), |(at, _)| at))
}
