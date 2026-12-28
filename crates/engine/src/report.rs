//! What a run says: lines for people as tests finish, and a file agents can read.

use std::{fmt::Write as _, fs, path::Path, time::Duration};

use serde::Serialize;

use crate::{
    Error, Result,
    output::Console,
    worker::{Failure, LoadError, PageView, Project, Status, Step, SubjectView, Test, TestResult},
};

/// Steps shown before a failure; the file has all of them.
const SHOWN_STEPS: usize = 8;
/// Lines of the page shown with a failure; the file has all of them.
const SHOWN_LINES: usize = 20;

/// Where the file for agents is, from the root of the project.
pub const LAST_RUN: &str = ".everytest/last-run.json";

/// What a test is called wherever it is in its file.
pub fn identity(test: &Test, projects: &[Project], root: &Path) -> String {
    let file = test.file.strip_prefix(root).unwrap_or(&test.file).display().to_string();
    let project = projects[test.project].name.clone();
    [project, file].into_iter().chain(test.titles.iter().cloned()).collect::<Vec<_>>().join(" › ")
}

pub struct Report<'a> {
    root: &'a Path,
    projects: &'a [Project],
    console: &'a Console,
    color: bool,
    entries: Vec<Entry<'a>>,
}

struct Entry<'a> {
    test: &'a Test,
    result: Option<TestResult>,
    attempts: u32,
    failed_before: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Passed,
    Flaky,
    Failed,
    Skipped,
    DidNotRun,
}

#[derive(Default, Serialize)]
struct Totals {
    passed: usize,
    flaky: usize,
    failed: usize,
    skipped: usize,
    did_not_run: usize,
}

impl Entry<'_> {
    fn verdict(&self) -> Verdict {
        match self.result.as_ref().map(|result| result.status) {
            None => Verdict::DidNotRun,
            Some(Status::Skipped) => Verdict::Skipped,
            Some(Status::Failed) => Verdict::Failed,
            Some(Status::Passed) if self.failed_before => Verdict::Flaky,
            Some(Status::Passed) => Verdict::Passed,
        }
    }
}

impl<'a> Report<'a> {
    pub fn new(root: &'a Path, projects: &'a [Project], tests: &'a [Test], console: &'a Console, color: bool) -> Self {
        let entries = tests.iter().map(|test| Entry { test, result: None, attempts: 0, failed_before: false }).collect();
        Self { root, projects, console, color, entries }
    }

    pub fn record(&mut self, project: usize, file: &Path, result: TestResult) {
        let found =
            self.entries.iter().position(|e| e.test.project == project && e.test.index == result.index && e.test.file == file);
        let Some(position) = found else { return };
        self.entries[position].attempts += 1;
        let title = self.name(self.entries[position].test);
        let (mark, style) = match result.status {
            Status::Passed => ("✓", "32"),
            Status::Failed => ("✗", "31"),
            Status::Skipped => ("-", "36"),
        };
        let retry = match self.entries[position].attempts {
            1 => String::new(),
            attempts => format!(" (retry {})", attempts - 1),
        };
        let duration = self.paint("2", &milliseconds(result.duration));
        self.console.line(format_args!("  {} {title}{retry} {duration}", self.paint(style, mark)));
        let previous = self.entries[position].result.replace(result);
        self.entries[position].failed_before |= previous.is_some_and(|previous| previous.status == Status::Failed);
    }

    /// Prints the outcome, writes the file, and answers whether everything passed.
    pub fn finish(self, elapsed: Duration, fails_on_flaky: bool) -> Result<bool> {
        for entry in self.entries.iter().filter(|entry| entry.verdict() == Verdict::Failed) {
            if let Some(result) = &entry.result {
                self.console.line(self.failure(entry.test, result));
            }
        }
        let mut totals = Totals::default();
        for entry in &self.entries {
            *match entry.verdict() {
                Verdict::Passed => &mut totals.passed,
                Verdict::Flaky => &mut totals.flaky,
                Verdict::Failed => &mut totals.failed,
                Verdict::Skipped => &mut totals.skipped,
                Verdict::DidNotRun => &mut totals.did_not_run,
            } += 1;
        }
        let parts = [
            (totals.failed, "failed", "31"),
            (totals.flaky, "flaky", "33"),
            (totals.did_not_run, "did not run", "33"),
            (totals.skipped, "skipped", "36"),
            (totals.passed, "passed", "32"),
        ];
        let shown: Vec<_> = parts
            .iter()
            .filter(|(count, ..)| *count > 0)
            .map(|(count, what, style)| self.paint(style, &format!("{count} {what}")))
            .collect();
        self.console.line(format_args!("\n  {} {}", shown.join(", "), self.paint("2", &format!("({})", seconds(elapsed)))));
        self.write_file(&totals, elapsed)?;
        Ok(totals.failed == 0 && totals.did_not_run == 0 && !(fails_on_flaky && totals.flaky > 0))
    }

    fn failure(&self, test: &Test, result: &TestResult) -> String {
        let mut text = format!("\n  {} {}\n", self.paint("31", "✗"), self.name(test));
        for error in &result.errors {
            text += &describe(error, self.root);
        }
        if let Some(page) = result.page.as_ref().filter(|page| page.missing && !page.similar.is_empty()) {
            text += "\n    Nothing on the page matches. The closest:\n";
            for element in &page.similar {
                let _ = writeln!(text, "      {element}");
            }
        }
        let mut steps = Vec::new();
        flatten(&result.steps, 0, &mut steps);
        if !steps.is_empty() {
            text += "\n    What happened:\n";
            let hidden = steps.len().saturating_sub(SHOWN_STEPS);
            if hidden > 0 {
                let _ = writeln!(text, "      … {hidden} earlier steps");
            }
            for (depth, step) in &steps[hidden..] {
                let mark = match step {
                    Step { unfinished: true, .. } => "…",
                    Step { error: Some(_), .. } => "✗",
                    _ => "✓",
                };
                let time = match step {
                    Step { unfinished: true, .. } => "still going".to_owned(),
                    Step { kept: true, .. } => "kept".to_owned(),
                    _ => milliseconds(step.duration),
                };
                let _ = writeln!(text, "      {}{mark} {} {time}", "  ".repeat(*depth), step.title);
            }
        }
        if !result.page_errors.is_empty() {
            text += "\n    Errors in the page:\n";
            for error in &result.page_errors {
                let _ = writeln!(text, "{}", indent(error, 6));
            }
        }
        if let Some(page) = &result.page {
            text += &outline(page);
        }
        text.extend(result.views.iter().map(sight));
        let file = test.file.strip_prefix(self.root).unwrap_or(&test.file);
        let _ = write!(text, "\n    Run it again: everytest check {}:{}", file.display(), test.line);
        if result.kept {
            text += "\n    It is kept where it stopped: the same command again carries on from there.";
        }
        text
    }

    /// How the test is called on the screen.
    fn name(&self, test: &Test) -> String {
        let tags: String = test.tags.iter().map(|tag| format!(" {tag}")).collect();
        self.title(test) + &tags
    }

    fn title(&self, test: &Test) -> String {
        let file = test.file.strip_prefix(self.root).unwrap_or(&test.file);
        let place = format!("{}:{}", file.display(), test.line);
        let project = match self.projects[test.project].name.as_str() {
            "" => String::new(),
            name => format!("[{name}] › "),
        };
        let round = if test.round > 0 { format!(" (round {})", test.round + 1) } else { String::new() };
        format!("{project}{place} › {}{round}", test.titles.join(" › "))
    }

    fn paint(&self, style: &str, text: &str) -> String {
        if self.color { format!("\x1b[{style}m{text}\x1b[0m") } else { text.to_owned() }
    }

    fn write_file(&self, totals: &Totals, elapsed: Duration) -> Result<()> {
        #[derive(Serialize)]
        struct File<'a> {
            totals: &'a Totals,
            duration_ms: u128,
            tests: Vec<Line<'a>>,
        }
        #[derive(Serialize)]
        struct Line<'a> {
            title: String,
            /// The same after lines were added above it.
            id: String,
            #[serde(skip_serializing_if = "<[_]>::is_empty")]
            tags: &'a [String],
            verdict: Verdict,
            attempts: u32,
            #[serde(flatten)]
            result: Option<&'a TestResult>,
        }
        let tests = self
            .entries
            .iter()
            .map(|entry| Line {
                title: self.title(entry.test),
                id: identity(entry.test, self.projects, self.root),
                tags: &entry.test.tags,
                verdict: entry.verdict(),
                attempts: entry.attempts,
                result: entry.result.as_ref(),
            })
            .collect();
        let path = self.root.join(LAST_RUN);
        let directory = path.parent().unwrap_or(self.root);
        let content =
            serde_json::to_vec(&File { totals, duration_ms: elapsed.as_millis(), tests }).map_err(std::io::Error::other);
        fs::create_dir_all(directory)
            .and(content)
            .and_then(|content| fs::write(&path, content))
            .map_err(Error::io(format!("cannot write {}", path.display())))
    }
}

/// A test file that could not be read, as text.
pub fn load_error(error: &LoadError, root: &Path) -> String {
    let file = error.file.strip_prefix(root).unwrap_or(&error.file);
    format!("\n  ✗ {} could not be loaded\n{}", file.display(), describe(&error.failure, root))
}

pub fn describe(failure: &Failure, root: &Path) -> String {
    let mut text = format!("\n{}\n", indent(&failure.message, 4));
    if let Some(location) = &failure.location {
        let file = location.file.strip_prefix(root).unwrap_or(&location.file);
        let _ = writeln!(text, "\n    at {}:{}:{}", file.display(), location.line, location.column);
    }
    if let Some(snippet) = &failure.snippet {
        let _ = writeln!(text, "{}", indent(snippet, 4));
    }
    text
}

/// What the fixture of a plugin showed at the end.
fn sight(subject: &SubjectView) -> String {
    let SubjectView { name, view } = subject;
    let mut text = format!("\n    The {name} then: {}\n", view.title);
    for line in &view.lines {
        let _ = writeln!(text, "      {line}");
    }
    text
}

/// The part of the page around the line that matters most.
fn outline(page: &PageView) -> String {
    let title = if page.title.is_empty() { String::new() } else { format!(" {:?}", page.title) };
    let mut text = format!("\n    The page then: {}{title}\n", page.url);
    let total = page.outline.len();
    let start = page.focus.unwrap_or(0).saturating_sub(SHOWN_LINES / 2).min(total.saturating_sub(SHOWN_LINES));
    let end = (start + SHOWN_LINES).min(total);
    if start > 0 {
        let _ = writeln!(text, "      … {start} lines above");
    }
    for line in &page.outline[start..end] {
        let _ = writeln!(text, "      {line}");
    }
    if end < total {
        let _ = writeln!(text, "      … {} lines below; all are in .everytest/last-run.json", total - end);
    }
    text
}

fn flatten<'a>(steps: &'a [Step], depth: usize, into: &mut Vec<(usize, &'a Step)>) {
    for step in steps {
        into.push((depth, step));
        flatten(&step.steps, depth + 1, into);
    }
}

fn indent(text: &str, by: usize) -> String {
    let space = " ".repeat(by);
    text.lines().map(|line| if line.is_empty() { String::new() } else { format!("{space}{line}") }).collect::<Vec<_>>().join("\n")
}

fn milliseconds(value: f64) -> String {
    if value < 1000.0 { format!("{value:.0}ms") } else { format!("{:.1}s", value / 1000.0) }
}

fn seconds(duration: Duration) -> String {
    format!("{:.2}s", duration.as_secs_f64())
}
