//! The scripts of a folder, without those that its `.gitignore` files leave out, by the rules of Playwright.

use std::{cmp::Ordering, ffi::OsStr, fs, path::Path, path::PathBuf};

use super::{builtins::by_name, value::Regex};
use crate::formats;

/// Every script below a directory, in the order they run.
pub fn scripts(directory: &Path, leaves_out_ignored: bool) -> Vec<PathBuf> {
    let mut search = Search { leaves_out_ignored, rules: Vec::new(), found: Vec::new() };
    search.visit(directory, Status::Taken);
    search.found.sort_by(|a, b| in_turn(a, b));
    search.found
}

/// Which test file runs first: Playwright goes folder by folder, by their names.
pub fn in_turn(a: &Path, b: &Path) -> Ordering {
    let mut names = a.iter().zip(b.iter()).map(|(a, b)| by_name(&a.to_string_lossy(), &b.to_string_lossy()));
    let first = names.find(|ordering| ordering.is_ne());
    first.unwrap_or_else(|| a.iter().count().cmp(&b.iter().count()))
}

/// Whether `scripts` would answer this path if there was a file.
pub fn would_take(directory: &Path, leaves_out_ignored: bool, path: &Path) -> bool {
    let Ok(below) = path.strip_prefix(directory) else { return false };
    let mut search = Search { leaves_out_ignored, rules: Vec::new(), found: Vec::new() };
    let mut status = Status::Taken;
    let mut at = directory.to_owned();
    let mut names = below.iter().peekable();
    while let Some(name) = names.next() {
        search.read_rules(&at);
        at.push(name);
        status = search.status(status, &at, names.peek().is_some());
        if status == Status::Ignored {
            return false;
        }
    }
    status == Status::Taken && is_script(path)
}

pub fn is_script(path: &Path) -> bool {
    let extension = path.extension().and_then(OsStr::to_str);
    matches!(
        extension,
        Some("js" | "ts" | "mjs" | "mts" | "cjs" | "cts" | "jsx" | "tsx" | "mjsx" | "mtsx" | "cjsx" | "ctsx" | "yaml" | "yml")
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Taken,
    Ignored,
    /// Ignored, but a rule with `!` is about something below.
    Searched,
}

struct Search {
    leaves_out_ignored: bool,
    /// Those of the folder being visited and the ones above it.
    rules: Vec<Rule>,
    found: Vec<PathBuf>,
}

impl Search {
    fn visit(&mut self, directory: &Path, status: Status) {
        let above = self.rules.len();
        self.read_rules(directory);
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            let name = entry.file_name();
            if name == "node_modules" || name == ".everytest" || name.to_string_lossy().starts_with(".git") {
                continue;
            }
            let path = entry.path();
            let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
            let status = self.status(status, &path, is_folder);
            if is_folder && status != Status::Ignored {
                self.visit(&path, status);
            } else if !is_folder && status == Status::Taken && (is_script(&path) || formats::translated(&path).is_some()) {
                self.found.push(path);
            }
        }
        self.rules.truncate(above);
    }

    fn read_rules(&mut self, directory: &Path) {
        if self.leaves_out_ignored {
            let text = fs::read_to_string(directory.join(".gitignore")).unwrap_or_default();
            self.rules.extend(text.lines().filter_map(|line| Rule::read(line.trim(), directory)));
        }
    }

    fn status(&self, above: Status, path: &Path, is_folder: bool) -> Status {
        self.rules.iter().fold(above, |status, rule| rule.apply(status, path, is_folder))
    }
}

/// A line of a `.gitignore`.
struct Rule {
    folder: PathBuf,
    parts: Vec<Part>,
    /// Whether it starts with `!`.
    keeps: bool,
}

enum Part {
    /// `**`: any number of folders.
    Folders,
    /// Before the first slash or after the last one.
    Nothing,
    Name(Regex),
}

impl Rule {
    fn read(line: &str, folder: &Path) -> Option<Self> {
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let pattern = line.trim_start_matches('!');
        let parts = pattern.split('/').map(|part| match part {
            "**" => Some(Part::Folders),
            "" => Some(Part::Nothing),
            name => Regex::new(source(name).into(), "".into()).ok().map(Part::Name),
        });
        Some(Self {
            folder: folder.to_owned(),
            parts: parts.collect::<Option<_>>()?,
            keeps: (line.len() - pattern.len()) % 2 == 1,
        })
    }

    fn apply(&self, status: Status, path: &Path, is_folder: bool) -> Status {
        if (status == Status::Taken) == self.keeps {
            return status;
        }
        let below = path.strip_prefix(&self.folder).unwrap_or(path);
        let names: Vec<_> = below.iter().map(OsStr::to_string_lossy).collect();
        let names: Vec<&str> = names.iter().map(AsRef::as_ref).collect();
        let fits = |end: &[&str], may_go_on: bool| {
            let is_about = |start: &[&str]| self.is_about(&[start, &names, end].concat(), may_go_on);
            is_about(&[""]) || is_about(&[])
        };
        if fits(&[], false) || is_folder && fits(&[""], false) {
            if self.keeps { Status::Taken } else { Status::Ignored }
        } else if is_folder && self.keeps && fits(&[], true) {
            Status::Searched
        } else {
            status
        }
    }

    fn is_about(&self, path: &[&str], may_go_on: bool) -> bool {
        // without a slash it is about a name in any folder
        let name = path.iter().rfind(|name| !name.is_empty());
        match name {
            Some(name) if self.parts.len() == 1 => fits(&self.parts, &[*name], may_go_on),
            _ => fits(&self.parts, path, may_go_on),
        }
    }
}

/// Whether the parts of a rule are those of a path, or go on from there.
fn fits(parts: &[Part], path: &[&str], may_go_on: bool) -> bool {
    match (parts, path) {
        ([], [] | [""]) => true,
        ([], _) => false,
        (_, []) => may_go_on,
        ([Part::Folders], _) => true,
        ([Part::Folders, rest @ ..], _) => may_go_on || (0..path.len()).any(|skipped| fits(rest, &path[skipped..], false)),
        ([Part::Nothing, rest @ ..], [name, below @ ..]) => name.is_empty() && fits(rest, below, may_go_on),
        ([Part::Name(regex), rest @ ..], [name, below @ ..]) => {
            !name.is_empty() && regex.matches(name) && fits(rest, below, may_go_on)
        }
    }
}

/// A name with `*`, `?` and `[…]` as the source of a regular expression.
fn source(name: &str) -> String {
    let mut out = String::from("^");
    let mut rest = name.chars();
    while let Some(character) = rest.next() {
        match character {
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            '[' if rest.as_str().contains(']') => {
                let (choices, after) = rest.as_str().split_once(']').unwrap_or_default();
                let (sign, choices) = choices.strip_prefix(['!', '^']).map_or(("", choices), |choices| ("^", choices));
                out.push_str(&format!("[{sign}{}]", choices.replace('\\', "\\\\")));
                rest = after.chars();
            }
            other => {
                let literal = if other == '\\' { rest.next().unwrap_or(other) } else { other };
                if !literal.is_alphanumeric() && literal.is_ascii() && literal != '_' {
                    out.push('\\');
                }
                out.push(literal);
            }
        }
    }
    out.push('$');
    out
}
