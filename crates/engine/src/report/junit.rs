//! What a run did, as the `junit` reporter of Playwright says it.

use std::{fmt::Write as _, path::Path};

use serde_json::Value;

use super::{Entry, Report, Run, Totals, Verdict, day, relative};
use crate::{aside::Aside, output::Output};

struct Settings<'a> {
    has_project: bool,
    has_retries: bool,
    has_file: bool,
    has_no_tags: bool,
    file: Option<&'a Path>,
}

struct Element {
    name: String,
    attributes: Vec<(&'static str, String)>,
    children: Vec<Element>,
    text: String,
}

impl Element {
    fn new(name: &str, attributes: Vec<(&'static str, String)>) -> Self {
        Self { name: name.to_owned(), attributes, children: Vec::new(), text: String::new() }
    }

    fn containing(name: &str, text: String) -> Self {
        Self { text, ..Self::new(name, Vec::new()) }
    }

    fn write(&self, into: &mut String) {
        let attributes = self.attributes.iter().map(|(name, value)| format!(" {name}=\"{}\"", escaped(value)));
        let _ = writeln!(into, "<{}{}>", self.name, attributes.collect::<String>());
        self.children.iter().for_each(|child| child.write(into));
        if !self.text.is_empty() {
            let _ = writeln!(into, "<![CDATA[{}]]>", allowed(&self.text.replace("]]>", "]]&gt;")));
        }
        let _ = writeln!(into, "</{}>", self.name);
    }
}

pub fn write(report: &Report, totals: &Totals, seconds: f64, options: &Value, file: Option<&Path>) -> String {
    let is_on = |variable: &str, option: &str| match report.env.get(&format!("PLAYWRIGHT_JUNIT_{variable}")) {
        Some(value) if !value.is_empty() => !["0", "false"].contains(&value.as_str()),
        _ => options[option] == true,
    };
    let settings = Settings {
        has_project: is_on("INCLUDE_PROJECT_IN_TEST_NAME", "includeProjectInTestName"),
        has_retries: is_on("INCLUDE_RETRIES", "includeRetries"),
        has_file: is_on("ADD_FILE_ATTRIBUTE", "addFileAttribute"),
        has_no_tags: is_on("OMIT_TAGS", "omitTags"),
        file,
    };
    let given = |name: &str| report.env.get(&format!("PLAYWRIGHT_JUNIT_SUITE_{name}")).cloned().unwrap_or_default();
    let mut suites = Vec::new();
    let (mut failures, mut errors) = (0, 0);
    for entries in report.entries.chunk_by(|a, b| a.test.project == b.test.project && a.test.file == b.test.file) {
        let (suite, failed, broken) = suite(report, entries, &settings);
        failures += failed;
        errors += broken;
        suites.push(suite);
    }
    let mut root = Element::new(
        "testsuites",
        vec![
            ("id", given("ID")),
            ("name", given("NAME")),
            ("tests", report.entries.len().to_string()),
            ("failures", failures.to_string()),
            ("skipped", (totals.skipped + totals.set_aside + totals.did_not_run + totals.interrupted).to_string()),
            ("errors", errors.to_string()),
            ("time", seconds.to_string()),
        ],
    );
    root.children = suites;
    let mut text = String::new();
    root.write(&mut text);
    text.truncate(text.trim_end().len());
    text
}

/// A file of one project, and how many of its tests failed at a check or in another way.
fn suite(report: &Report, entries: &[Entry], settings: &Settings) -> (Element, usize, usize) {
    let test = entries[0].test;
    let name = report.local(&test.file);
    let project = &report.config.projects[test.project].name;
    let cases: Vec<_> = entries.iter().map(|entry| case(report, entry, &name, project, settings)).collect();
    let count = |kind: &str| cases.iter().filter(|case| case.children.iter().any(|child| child.name == kind)).count();
    let skipped = count("skipped");
    let time = entries.iter().map(Entry::duration).sum::<f64>() / 1000.0;
    let (failures, errors) = (count("failure"), count("error"));
    let attributes = vec![
        ("name", name),
        ("timestamp", day(report.began)),
        ("hostname", project.clone()),
        ("tests", entries.len().to_string()),
        ("failures", failures.to_string()),
        ("skipped", skipped.to_string()),
        ("time", time.to_string()),
        ("errors", errors.to_string()),
    ];
    (Element { children: cases, ..Element::new("testsuite", attributes) }, failures, errors)
}

fn case(report: &Report, entry: &Entry, suite: &str, project: &str, settings: &Settings) -> Element {
    let title = report.cleaned(entry.test.titles.join(" › "));
    let title = if settings.has_project && !project.is_empty() { format!("[{project}] {title}") } else { title };
    let mut case = Element::new("testcase", vec![("name", title), ("classname", suite.to_owned())]);
    if settings.has_file {
        case.attributes.push(("file", relative(&entry.test.file, &report.config.root)));
    }
    let annotations = entry.annotations();
    if !annotations.is_empty() {
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let property =
            |note: &Value| Element::new("property", vec![("name", text(&note["type"])), ("value", text(&note["description"]))]);
        case.children
            .push(Element { children: annotations.iter().map(property).collect(), ..Element::new("properties", Vec::new()) });
    }
    if matches!(entry.verdict(), Verdict::Skipped | Verdict::DidNotRun | Verdict::Interrupted) {
        case.children.push(Element::new("skipped", Vec::new()));
        return case;
    }
    let runs = &entry.runs;
    let has_passed = entry.is_ok() && entry.verdict() != Verdict::SetAside;
    let (counted, others) = match () {
        () if !settings.has_retries => (&runs[..], &[][..]),
        () if has_passed => (&runs[runs.len() - 1..], &runs[..runs.len() - 1]),
        () => (&runs[..1], &runs[1..]),
    };
    case.attributes.push(("time", (counted.iter().map(|run| run.result.duration).sum::<f64>() / 1000.0).to_string()));
    case.children.extend(said(report, counted, settings));
    let prefix = if has_passed { "flaky" } else { "rerun" };
    case.children.extend(others.iter().filter(|run| run.status() != "passed").map(|run| again(report, run, prefix, settings)));
    let failure = || {
        let text = entry.result().map(|result| report.cleaned(report.failure(entry.test, result, !settings.has_no_tags, false)));
        text.unwrap_or_default()
    };
    if entry.verdict() == Verdict::SetAside {
        let why = entry.test.aside.as_ref().map(Aside::describe).unwrap_or_default();
        case.children.push(Element { text: failure(), ..Element::new("skipped", vec![("message", report.cleaned(why))]) });
    }
    if !entry.is_ok() {
        let problem = counted.iter().find_map(problem).unwrap_or_else(|| Problem {
            kind: "failure",
            name: "FAILURE".into(),
            message: format!(
                "{}:{}:{} {}",
                suite,
                entry.test.line,
                entry.test.column,
                report.cleaned(entry.test.titles.last().cloned().unwrap_or_default())
            ),
        });
        let attributes = vec![("message", problem.message), ("type", problem.name)];
        case.children.push(Element { text: failure(), ..Element::new(problem.kind, attributes) });
    }
    case
}

/// A run that was not the one that counts.
fn again(report: &Report, run: &Run, prefix: &str, settings: &Settings) -> Element {
    let problem = problem(run).unwrap_or(Problem { kind: "failure", name: "FAILURE".into(), message: String::new() });
    let name = format!("{prefix}{}", if problem.kind == "error" { "Error" } else { "Failure" });
    let time = (run.result.duration / 1000.0).to_string();
    let mut element = Element::new(&name, vec![("message", problem.message), ("type", problem.name), ("time", time)]);
    let trace = run.result.errors.first().map(|error| error.message.clone()).unwrap_or_default();
    element.children.push(Element::containing("stackTrace", trace));
    element.children.extend(said(report, std::slice::from_ref(run), settings));
    element
}

/// What tests printed, and the files they left.
fn said(report: &Report, runs: &[Run], settings: &Settings) -> Vec<Element> {
    let (mut out, mut err) = (String::new(), String::new());
    for run in runs {
        for output in &run.result.said {
            match output {
                Output::Out(text) => out += text,
                Output::Err(text) => err += text,
                Output::Event(_) | Output::Kept(_) | Output::Ran { .. } | Output::Idle { .. } => {}
            }
        }
        for path in run.result.attachments.iter().filter_map(|attachment| attachment["path"].as_str()) {
            let from = settings.file.and_then(Path::parent).unwrap_or(&report.config.root);
            let _ = write!(out, "\n[[ATTACHMENT|{}]]\n", relative(Path::new(path), from));
        }
    }
    let element = |name, text: String| (!text.is_empty()).then(|| Element::containing(name, text));
    [element("system-out", out), element("system-err", err)].into_iter().flatten().collect()
}

struct Problem {
    /// `failure` for a check, and `error` for anything else.
    kind: &'static str,
    name: String,
    message: String,
}

fn problem(run: &Run) -> Option<Problem> {
    let message = &run.errors().first()?.message;
    let first = message.lines().next().unwrap_or_default().trim();
    if let Some(matcher) = message.starts_with("expect(").then(|| matcher(first)).flatten() {
        return Some(Problem { kind: "failure", name: format!("expect.{matcher}"), message: first.to_owned() });
    }
    let named = first.split_once(": ").filter(|(name, _)| name.chars().all(|character| character.is_ascii_alphanumeric()));
    let (name, message) = named.unwrap_or(("Error", first));
    Some(Problem { kind: "error", name: name.to_owned(), message: message.to_owned() })
}

/// `not.toBe` of `expect(received).not.toBe(expected)`.
fn matcher(text: &str) -> Option<&str> {
    let mut depth = 0;
    let (end, _) = text.char_indices().skip_while(|(_, character)| *character != '(').find(|(_, character)| {
        depth += match character {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        depth == 0
    })?;
    let rest = text[end..].strip_prefix(").")?;
    let name = rest.strip_prefix("not.").unwrap_or(rest);
    let length = name.find(|character: char| !character.is_ascii_alphanumeric()).unwrap_or(name.len());
    Some(&rest[..rest.len() - name.len() + length])
}

fn escaped(text: &str) -> String {
    let text =
        text.replace('&', "&amp;").replace('"', "&quot;").replace('\'', "&apos;").replace('<', "&lt;").replace('>', "&gt;");
    allowed(&text)
}

/// Without the characters that XML does not have.
fn allowed(text: &str) -> String {
    let is_allowed = |character: &char| !character.is_control() || matches!(character, '\t' | '\n' | '\r' | '\u{85}');
    text.chars().filter(is_allowed).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_what_xml_allows() {
        let mut text = String::new();
        let element = Element { text: "a ]]> \u{1b}b".into(), ..Element::new("one", vec![("two", "<\"'&>".into())]) };
        element.write(&mut text);
        assert_eq!(text, "<one two=\"&lt;&quot;&apos;&amp;&gt;\">\n<![CDATA[a ]]&gt; b]]>\n</one>\n");
    }

    #[test]
    fn names_matchers() {
        assert_eq!(matcher("expect(received).toBe(expected)"), Some("toBe"));
        assert_eq!(matcher("expect(page.getByRole('a')).not.toBeVisible() failed"), Some("not.toBeVisible"));
        assert_eq!(matcher("expect(a)"), None);
    }
}
