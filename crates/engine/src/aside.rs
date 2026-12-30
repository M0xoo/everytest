//! Tests that are set aside: they run and are reported, and do not fail the run.

use std::{collections::BTreeSet, fs, io, path::Path};

use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::{Deserialize, Deserializer, de::Error as _};
use serde_json::{Value, json};

use crate::{
    Error, Result,
    report::relative,
    worker::{Config, Test},
};

/// Where they are named, from the root of the project.
pub const FILE: &str = "everytest.aside.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aside {
    why: String,
    until: Date,
    /// Whether its last day is over.
    pub is_over: bool,
}

impl Aside {
    pub fn describe(&self) -> String {
        let Self { why, until, is_over } = self;
        let was = if *is_over { "Was set" } else { "Set" };
        format!("{was} aside until {until}: {why}")
    }

    /// As reports for other programs have it.
    pub fn annotation(&self) -> Value {
        json!({ "type": "set aside", "description": format!("until {}: {}", self.until, self.why) })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    test: String,
    /// All projects have it aside, if none is named.
    project: Option<String>,
    why: String,
    #[serde(deserialize_with = "date")]
    until: Date,
}

fn date<'de, D: Deserializer<'de>>(from: D) -> std::result::Result<Date, D::Error> {
    let text = String::deserialize(from)?;
    text.parse().map_err(|_| D::Error::custom(format!("\"{text}\" is not a day such as 2027-01-12")))
}

/// Notes on each test whether it is set aside.
pub fn mark(tests: &mut [Test], config: &Config) -> Result<()> {
    let text = match fs::read_to_string(config.root.join(FILE)) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(Error::io(format!("cannot read {FILE}"))(error)),
    };
    let lines = read(&text)?;
    // The day is the same on every machine.
    let today = TimeZone::UTC.to_datetime(Timestamp::now()).date();
    for test in tests {
        let name = name(test, &config.root);
        let project = &config.projects[test.project].name;
        let of = |wanted: Option<&String>| lines.iter().find(|line| line.test == name && line.project.as_ref() == wanted);
        // What is said about the project counts, and not what is said about all.
        let line = of(Some(project)).or_else(|| of(None));
        test.aside = line.map(|line| Aside { why: line.why.clone(), until: line.until, is_over: line.until < today });
    }
    Ok(())
}

fn read(text: &str) -> Result<Vec<Line>> {
    let lines: Vec<Line> = serde_json::from_str(text).map_err(|error| Error::Setup(format!("cannot read {FILE}: {error}")))?;
    let mut known = BTreeSet::new();
    for line in &lines {
        if line.why.trim().is_empty() {
            return Err(Error::Setup(format!("{FILE} does not say why \"{}\" is set aside", line.test)));
        }
        if !known.insert((&line.test, &line.project)) {
            return Err(Error::Setup(format!("{FILE} names \"{}\" twice", line.test)));
        }
    }
    Ok(lines)
}

/// Its file and titles, which stay the same when lines are added above it.
fn name(test: &Test, root: &Path) -> String {
    let file = relative(&test.file, root);
    let file = Path::new(&file).components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
    std::iter::once(file).chain(test.titles.iter().cloned()).collect::<Vec<_>>().join(" › ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(text: &str) -> String {
        read(text).err().map(|error| error.to_string()).unwrap_or_default()
    }

    #[test]
    fn needs_a_reason_and_an_end() {
        assert!(problem(r#"[{ "test": "a › b", "until": "2027-01-12" }]"#).contains("missing field `why`"));
        assert!(problem(r#"[{ "test": "a › b", "why": "late" }]"#).contains("missing field `until`"));
        assert!(problem(r#"[{ "test": "a › b", "why": " ", "until": "2027-01-12" }]"#).contains("does not say why \"a › b\""));
        assert!(problem(r#"[{ "test": "a › b", "why": "late", "until": "soon" }]"#).contains("\"soon\" is not a day"));
        assert_eq!(problem(r#"[{ "test": "a › b", "why": "late", "until": "2027-01-12" }]"#), "");
    }

    #[test]
    fn names_a_test_once_per_project() {
        let line =
            |project: &str| format!(r#"{{ "test": "a › b", "project": "{project}", "why": "late", "until": "2027-01-12" }}"#);
        assert!(problem(&format!("[{}, {}]", line("one"), line("one"))).contains("twice"));
        assert_eq!(problem(&format!("[{}, {}]", line("one"), line("two"))), "");
    }
}
