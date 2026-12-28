//! Finds text on the screen.

use everytest_plugin_sdk::{PluginError, Result, Selected};
use serde_json::Value;

use crate::screen::{Row, Screen, Style};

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

/// Text on the screen, with the row and column of every character.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    pub text: String,
    /// Where each cell begins in `text`, and its place.
    cells: Vec<(usize, (usize, usize))>,
}

impl Found {
    fn add(&mut self, row: usize, cells: &Row) {
        for (column, cell) in cells.cells.iter().enumerate().filter(|(_, cell)| !cell.is_covered) {
            self.cells.push((self.text.len(), (row, column)));
            cell.push_to(&mut self.text);
        }
    }

    /// Leaves out the end of a line where nothing was printed.
    fn trim(&mut self, screen: &Screen) {
        let is_printed = |(_, (row, column)): &(usize, (usize, usize))| !screen.rows()[*row].cells[*column].is_empty;
        self.cells.truncate(self.cells.iter().rposition(is_printed).map_or(0, |last| last + 1));
        if let Some((at, (row, column))) = self.cells.last() {
            let mut last = String::new();
            screen.rows()[*row].cells[*column].push_to(&mut last);
            self.text.truncate(at + last.len());
        } else {
            self.text.clear();
        }
    }

    fn part(&self, start: usize, end: usize) -> Self {
        let cells = self.cells.iter().filter(|(at, _)| (start..end).contains(at)).map(|(at, place)| (at - start, *place));
        Self { text: self.text[start..end].to_owned(), cells: cells.collect() }
    }

    pub fn middle(&self) -> Option<(usize, usize)> {
        self.cells.get(self.cells.len().saturating_sub(1) / 2).map(|(_, place)| *place)
    }

    pub fn start(&self) -> Option<(usize, usize)> {
        self.cells.first().map(|(_, place)| *place)
    }

    pub fn styles<'a>(&'a self, screen: &'a Screen) -> impl Iterator<Item = Style> + 'a {
        self.cells.iter().map(|(_, (row, column))| screen.rows()[*row].cells[*column].style)
    }
}

/// The lines on the screen, with those whole that were broken to fit.
fn lines(screen: &Screen) -> Vec<Found> {
    let mut lines = vec![Found::default()];
    for (at, row) in screen.rows().iter().enumerate() {
        if let Some(line) = lines.last_mut() {
            line.add(at, row);
        }
        if !row.is_wrapped {
            lines.push(Found::default());
        }
    }
    lines.iter_mut().for_each(|line| line.trim(screen));
    lines
}

/// Everything on the screen that `target` selects.
pub fn find(screen: &Screen, target: &[Selected]) -> Result<Vec<Found>> {
    let mut found: Option<Vec<Found>> = None;
    for step in target {
        let first = step.args.first().unwrap_or(&Value::Null);
        found = Some(match step.name.as_str() {
            "getByText" => {
                let is_exact = step.args.get(1).is_some_and(|options| options["exact"] == true);
                let pattern = Pattern::parse(first, is_exact)?;
                let within = found.unwrap_or_else(|| lines(screen));
                let parts = |line: &Found| {
                    pattern.find(&line.text).into_iter().map(|(start, end)| line.part(start, end)).collect::<Vec<_>>()
                };
                within.iter().flat_map(parts).collect()
            }
            "row" => {
                let row = pick(screen.rows().len(), first)?;
                let mut line = Found::default();
                if let Some(row) = row {
                    line.add(row, &screen.rows()[row]);
                    line.trim(screen);
                }
                vec![line]
            }
            narrowing => {
                let mut all =
                    found.ok_or_else(|| PluginError::invalid(format!("{narrowing}() needs something to choose from")))?;
                let index = match narrowing {
                    "first" => 0.into(),
                    "last" => (-1).into(),
                    _ => first.clone(),
                };
                pick(all.len(), &index)?.map(|index| all.swap_remove(index)).into_iter().collect()
            }
        });
    }
    found.ok_or_else(|| PluginError::invalid("nothing was selected, such as with getByText()"))
}

/// The place an index means, counting from the end when it is negative.
fn pick(count: usize, index: &Value) -> Result<Option<usize>> {
    #[expect(clippy::cast_possible_truncation, reason = "indexes are small")]
    let index = index.as_f64().ok_or_else(|| PluginError::invalid("expected an index"))? as isize;
    let index = if index < 0 { count.checked_add_signed(index) } else { usize::try_from(index).ok() };
    Ok(index.filter(|index| *index < count))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn found(screen: &Screen, steps: &[(&str, Value)]) -> Vec<(String, Option<(usize, usize)>)> {
        let steps: Vec<_> = steps
            .iter()
            .map(|(name, args)| Selected { name: (*name).into(), args: args.as_array().cloned().unwrap_or_default() })
            .collect();
        find(screen, &steps).unwrap().into_iter().map(|found| (found.text.clone(), found.start())).collect()
    }

    #[test]
    fn finds_text() {
        let mut screen = Screen::new(8, 4);
        screen.feed("日 Save\r\nsave me now".as_bytes());
        let save = [("Save".to_owned(), Some((0, 3))), ("save".to_owned(), Some((1, 0)))];
        assert_eq!(found(&screen, &[("getByText", json!(["save"]))]), save);
        assert_eq!(found(&screen, &[("getByText", json!(["save", { "exact": true }]))]), save[1..]);
        assert_eq!(found(&screen, &[("getByText", json!(["save"])), ("last", json!([]))]), save[1..]);
        // It was broken after "save me ".
        assert_eq!(
            found(&screen, &[("getByText", json!([{ "regex": "m\\w n\\w+", "flags": "" }]))]),
            [("me now".into(), Some((1, 5)))]
        );
        assert_eq!(found(&screen, &[("row", json!([-2])), ("getByText", json!(["o"]))]), [("o".into(), Some((2, 1)))]);
        assert_eq!(found(&screen, &[("getByText", json!(["gone"]))]), []);
        let mut prompt = Screen::new(8, 2);
        prompt.feed(b"$ ");
        assert_eq!(found(&prompt, &[("getByText", json!(["$ "]))]).len(), 1);
        assert_eq!(found(&prompt, &[("getByText", json!(["$  "]))]).len(), 0);
    }
}
