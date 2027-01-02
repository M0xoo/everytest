//! What a run says: lines for people as tests finish, and a file agents can read.

mod blob;
mod json;
mod junit;
mod reporters;
pub mod show;
mod told;

use std::{
    collections::HashMap,
    fmt::Write as _,
    fs,
    io::{Read, Write as _},
    path::{Component, Path, PathBuf},
    process::{self, Child, Command, Stdio},
    thread::{JoinHandle, sleep, spawn},
    time::{Duration, SystemTime},
};

use everytest_protocol::phase;
use reporters::{Format, Screen};
pub use reporters::{Reporters, places, with_added};
use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use told::{Chosen, Known, Told};

use crate::{
    Error, Result,
    aside::Aside,
    event::{Annotation, Attachment, Event, NO_PICTURE, Problem},
    output::{Console, Output},
    parts, processors,
    run::{Again, Busy, Late},
    runtime,
    worker::{
        Config, Failure, LoadError, Location, PageView, Project, Status, Step, SubjectView, Test, TestIndex, TestResult,
        Unloaded, is_unanswered,
    },
};

/// Steps shown before a failure; the file has all of them.
const SHOWN_STEPS: usize = 8;
/// Lines of the page shown with a failure; the file has all of them.
const SHOWN_LINES: usize = 20;
/// Lines of the page shown after steps that were tried, which no file has.
const LIVE_LINES: usize = 200;
/// How many failures the page of a job on GitHub shows, and how much of each, as it takes no more than 1 MB.
const ON_PAGE: usize = 20;
const OF_FAILURE: usize = 4000;

/// Where the file for agents is, from the root of the project.
pub const LAST_RUN: &str = ".everytest/last-run.json";

/// What a test is called wherever it is in its file.
pub fn identity(test: &Test, projects: &[Project], root: &Path) -> String {
    let file = test.file.strip_prefix(root).unwrap_or(&test.file).display().to_string();
    let project = projects[test.project].name.clone();
    [project, file].into_iter().chain(test.titles.iter().cloned()).collect::<Vec<_>>().join(" › ")
}

pub struct Report<'a> {
    config: &'a Config,
    reporters: &'a Reporters,
    /// The environment tests see.
    env: &'a HashMap<String, String>,
    console: &'a Console,
    color: bool,
    began: SystemTime,
    entries: Vec<Entry<'a>>,
    /// Where the entry of a test is, by its project, its file and its place there.
    places: HashMap<(usize, &'a Path, TestIndex), usize>,
    /// How many tests are over.
    done: usize,
    /// How many tests may run at once.
    pub workers: usize,
    /// The options of the command that a failure names.
    pub again: Again,
    /// The config that was asked for.
    pub config_file: Option<PathBuf>,
    /// Why the run ended before its tests did, as Playwright says it.
    pub stopped: Option<String>,
    /// Another file for what failed, as Playwright writes it.
    pub last_run: Option<PathBuf>,
    /// Whether another machine makes the report, and is told everything.
    pub is_told: bool,
    /// How long a report of Playwright may take.
    pub longest: Option<Duration>,
}

/// Reads all of it, so that whoever writes it never has to wait.
fn read(mut source: Option<impl Read + Send + 'static>) -> JoinHandle<Vec<u8>> {
    spawn(move || {
        let mut text = Vec::new();
        // What came before it broke is still worth showing.
        let _ = source.as_mut().map(|source| source.read_to_end(&mut text));
        text
    })
}

struct Entry<'a> {
    test: &'a Test,
    runs: Vec<Run>,
    /// Which of its tries did not happen, as a test it builds on had failed.
    left_out: Vec<usize>,
}

/// Whether a test's first error says that its time was up.
pub fn is_out_of_time(message: &str) -> bool {
    message.starts_with("Test timeout of ")
        || message.starts_with("Fixture \"") && message.contains("\" timeout of ")
        || message.starts_with('"') && message.contains("\" hook timeout of ")
}

/// A test that ran once.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "Whole", into = "Whole")]
pub struct Run {
    pub result: TestResult,
    /// The worker's index and its parallel index.
    pub place: (usize, usize),
    pub began: SystemTime,
}

/// A run with everything that the file for agents leaves out of its result, but the index of the test.
#[derive(Serialize, Deserialize)]
struct Whole {
    result: TestResult,
    attachments: Vec<Value>,
    video_starts: Vec<(PathBuf, f64)>,
    said: Vec<Output>,
    timeout: Option<u64>,
    expected: String,
    place: (usize, usize),
    began: SystemTime,
}

impl From<Run> for Whole {
    fn from(Run { mut result, place, began }: Run) -> Self {
        Self {
            attachments: std::mem::take(&mut result.attachments),
            video_starts: std::mem::take(&mut result.video_starts),
            said: std::mem::take(&mut result.said),
            timeout: result.timeout,
            expected: result.expected.clone(),
            result,
            place,
            began,
        }
    }
}

impl From<Whole> for Run {
    fn from(Whole { result, attachments, video_starts, said, timeout, expected, place, began }: Whole) -> Self {
        Self { result: TestResult { attachments, video_starts, said, timeout, expected, ..result }, place, began }
    }
}

impl Run {
    /// What came of it, as Playwright says it.
    fn status(&self) -> &'static str {
        let is_expected_to_fail = self.result.expected == "failed";
        match self.result.status {
            Status::Skipped => "skipped",
            Status::Interrupted => "interrupted",
            Status::Failed if self.result.errors.first().is_some_and(|error| is_out_of_time(&error.message)) => "timedOut",
            Status::Passed if is_expected_to_fail => "failed",
            Status::Failed if is_expected_to_fail => "passed",
            Status::Passed => "passed",
            Status::Failed => "failed",
        }
    }

    pub fn event(&self, test: &Test, attempt: u32, is_over: bool) -> Event {
        let problem = |error: &Failure| Problem {
            message: error.message.clone(),
            file: error.location.as_ref().map(|at| at.file.clone()),
            line: error.location.as_ref().map(|at| at.line),
            snippet: error.snippet.clone(),
        };
        let is_ok = matches!(self.result.status, Status::Passed | Status::Skipped);
        // Whoever hears that it passed though it should not has to hear why that is wrong.
        let errors = if is_ok { self.errors() } else { &self.result.errors };
        let text = |value: &Value| value.as_str().map(ToOwned::to_owned);
        let note = |note: &Value| Some(Annotation { kind: text(&note["type"])?, description: text(&note["description"]) });
        let attachment = |given: &Value| {
            let path = given["path"].as_str().map(PathBuf::from);
            let starts = self.result.video_starts.iter().rfind(|(video, _)| Some(video) == path.as_ref());
            Some(Attachment {
                name: text(&given["name"])?,
                content_type: text(&given["contentType"]).unwrap_or_default(),
                start: starts.map(|(_, start)| *start),
                body: text(&given["body"]),
                path,
            })
        };
        let annotations = if self.result.annotations.is_empty() { &test.annotations } else { &self.result.annotations };
        let annotations = with_aside(test, annotations);
        Event::Ended {
            test: test.id.clone(),
            attempt,
            status: self.status().to_owned(),
            is_failure: Some(self.result.status == Status::Failed && !test.is_aside()),
            is_aside: self.result.status == Status::Failed && test.is_aside(),
            tries_again: self.result.status == Status::Failed && !is_over,
            duration: self.result.duration,
            kept: self.result.kept,
            errors: errors.iter().map(problem).collect(),
            page_errors: self.result.page_errors.clone(),
            annotations: annotations.iter().filter_map(note).collect(),
            attachments: self.result.attachments.iter().filter_map(attachment).collect(),
        }
    }

    /// What went wrong in the test itself. Passing against what it says is no error of that kind.
    fn errors(&self) -> &[Failure] {
        if self.status() == "passed" { &[] } else { &self.result.errors }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Verdict {
    Passed,
    Flaky,
    Failed,
    /// Failed, which the project says is fine for now.
    SetAside,
    Skipped,
    DidNotRun,
    Interrupted,
}

#[derive(Default, Serialize)]
struct Totals {
    passed: usize,
    flaky: usize,
    failed: usize,
    #[serde(skip_serializing_if = "is_zero")]
    set_aside: usize,
    skipped: usize,
    did_not_run: usize,
    interrupted: usize,
}

impl Verdict {
    fn is_failure(self) -> bool {
        matches!(self, Self::Failed | Self::SetAside)
    }
}

impl Entry<'_> {
    fn result(&self) -> Option<&TestResult> {
        // An earlier try says more than one that was interrupted.
        let whole = self.runs.iter().rfind(|run| run.result.status != Status::Interrupted);
        whole.or(self.runs.last()).map(|run| &run.result)
    }

    /// Those of its last run, or what is known of a test that never ran.
    fn annotations(&self) -> Vec<serde_json::Value> {
        let ran = self.result().map(|result| &result.annotations).filter(|annotations| !annotations.is_empty());
        with_aside(self.test, ran.unwrap_or(&self.test.annotations))
    }

    fn verdict(&self) -> Verdict {
        match self.result().map(|result| result.status) {
            None => Verdict::DidNotRun,
            Some(Status::Interrupted) => Verdict::Interrupted,
            Some(Status::Failed) if self.test.is_aside() => Verdict::SetAside,
            Some(Status::Failed) => Verdict::Failed,
            // One that skips itself on a retry has failed, too.
            Some(_) if self.runs.iter().any(|run| run.result.status == Status::Failed) => Verdict::Flaky,
            Some(Status::Skipped) => Verdict::Skipped,
            Some(Status::Passed) => Verdict::Passed,
        }
    }

    fn is_ok(&self) -> bool {
        self.verdict() != Verdict::Failed
    }

    /// How a run of it should end, for Playwright's reports: they know no other failure that is fine.
    fn expected<'r>(&self, run: &'r Run) -> &'r str {
        if self.verdict() == Verdict::SetAside { run.status() } else { &run.result.expected }
    }

    /// Milliseconds of all its runs.
    fn duration(&self) -> f64 {
        self.runs.iter().map(|run| run.result.duration).sum()
    }
}

/// The annotations of a test, and that it is set aside.
fn with_aside(test: &Test, annotations: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let aside = test.aside.as_ref().filter(|_| test.is_aside()).map(Aside::annotation);
    annotations.iter().cloned().chain(aside).collect()
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde calls it")]
fn is_zero(count: &usize) -> bool {
    *count == 0
}

impl<'a> Report<'a> {
    pub fn new(
        config: &'a Config,
        reporters: &'a Reporters,
        env: &'a HashMap<String, String>,
        tests: &'a [Test],
        console: &'a Console,
        color: bool,
    ) -> Self {
        let entries = tests.iter().map(|test| Entry { test, runs: Vec::new(), left_out: Vec::new() }).collect();
        let place = |(at, test): (usize, &'a Test)| ((test.project, test.file.as_path(), test.index), at);
        let places = tests.iter().enumerate().map(place).collect();
        Self {
            config,
            reporters,
            env,
            console,
            color,
            began: SystemTime::now(),
            entries,
            places,
            done: 0,
            workers: 1,
            again: Again::default(),
            config_file: None,
            stopped: None,
            last_run: None,
            longest: None,
            is_told: false,
        }
    }

    /// How often a test was tried.
    pub fn attempt(&self, test: &Test) -> u32 {
        let entry = self.entries.iter().find(|entry| std::ptr::eq(entry.test, test));
        entry.map_or(0, |entry| u32::try_from(entry.runs.len() + entry.left_out.len()).unwrap_or(u32::MAX))
    }

    /// Drops how a test went that was over, as it runs again on another machine.
    pub fn forget(&mut self, test: &Test) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| std::ptr::eq(entry.test, test)) {
            entry.runs.clear();
            entry.left_out.clear();
            self.done -= 1;
        }
    }

    /// Notes that a test did not get its next try, as one that it builds on failed.
    pub fn leave_out(&mut self, test: &Test) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| std::ptr::eq(entry.test, test)) {
            entry.left_out.push(entry.runs.len() + entry.left_out.len());
            if self.is_told {
                self.console.ran(parts::name(test, &self.config.projects, &self.config.root), None, false);
            }
        }
    }

    /// Adds how a test went. `is_over` says that it is not tried again.
    pub fn record(&mut self, project: usize, file: &Path, run: Run, is_over: bool) {
        let Some(&position) = self.places.get(&(project, file, run.result.index)) else { return };
        let duration = run.result.duration;
        let status = run.result.status;
        if self.is_told {
            let name = parts::name(self.entries[position].test, &self.config.projects, &self.config.root);
            self.console.ran(name, Some(run.clone()), is_over);
        }
        self.entries[position].runs.push(run);
        self.done += usize::from(is_over);
        let entry = &self.entries[position];
        let retry = match entry.runs.len() {
            1 => String::new(),
            runs => format!(" (retry {})", runs - 1),
        };
        let title = self.name(entry.test, true);
        match self.reporters.screen {
            Screen::List => {
                let (mark, style) = match status {
                    Status::Passed => ("✓", "32"),
                    Status::Failed => ("✗", "31"),
                    Status::Skipped => ("-", "36"),
                    Status::Interrupted => ("!", "33"),
                };
                let duration = self.paint("2", &milliseconds(duration));
                self.console.line(format_args!("  {} {title}{retry} {duration}", self.paint(style, mark)));
            }
            Screen::Line => {
                // One line that changes, where there is somebody to see it.
                let (before, after) = if self.color { ("\r\x1b[2K", "") } else { ("", "\n") };
                self.console.send(Output::Out(format!("{before}[{}/{}] {title}{retry}{after}", self.done, self.entries.len())));
                if let Some(result) = entry.result().filter(|_| is_over && entry.verdict().is_failure()) {
                    self.console.line(format_args!("{before}{}", self.failure(entry.test, result, true, self.color)));
                }
            }
            Screen::Dot => {
                let (mark, style) = match entry.verdict() {
                    Verdict::Skipped | Verdict::DidNotRun => ("°", "33"),
                    Verdict::Failed | Verdict::SetAside if !is_over => ("×", "2"),
                    Verdict::Failed => ("F", "31"),
                    Verdict::SetAside => ("F", "33"),
                    Verdict::Flaky => ("±", "33"),
                    Verdict::Interrupted => ("!", "33"),
                    Verdict::Passed => ("·", "32"),
                };
                let runs: usize = self.entries.iter().map(|entry| entry.runs.len()).sum();
                let end = if runs.is_multiple_of(80) { "\n" } else { "" };
                self.console.send(Output::Out(self.paint(style, mark) + end));
            }
            Screen::Nothing => {}
        }
    }

    /// Prints the outcome, writes the files, and answers whether everything passed.
    pub fn finish(self, elapsed: Duration, fails_on_flaky: bool) -> Result<bool> {
        match self.reporters.screen {
            Screen::Dot | Screen::Line => self.console.line(""),
            Screen::List | Screen::Nothing => {}
        }
        if matches!(self.reporters.screen, Screen::List | Screen::Dot) {
            for entry in self.entries.iter().filter(|entry| entry.verdict().is_failure()) {
                if let Some(result) = entry.result() {
                    self.console.line(self.failure(entry.test, result, true, self.color));
                }
            }
        }
        let mut totals = Totals::default();
        for entry in &self.entries {
            *match entry.verdict() {
                Verdict::Passed => &mut totals.passed,
                Verdict::Flaky => &mut totals.flaky,
                Verdict::Failed => &mut totals.failed,
                Verdict::SetAside => &mut totals.set_aside,
                Verdict::Skipped => &mut totals.skipped,
                Verdict::DidNotRun => &mut totals.did_not_run,
                Verdict::Interrupted => &mut totals.interrupted,
            } += 1;
        }
        let parts = [
            (totals.failed, "failed", "31"),
            (totals.set_aside, "failed but set aside", "33"),
            (totals.interrupted, "interrupted", "33"),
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
        let summary = format!("{} {}", shown.join(", "), self.paint("2", &format!("({})", seconds(elapsed))));
        if self.reporters.screen != Screen::Nothing {
            let reasons = self.reasons_to_skip();
            if !reasons.is_empty() {
                self.console.line("");
            }
            for (reason, count) in reasons {
                self.console.line(format_args!("  {}", self.paint("36", &format!("{count} skipped: {reason}"))));
            }
            self.console.line(format_args!("\n  {summary}"));
        }
        if self.reporters.github {
            self.entries.iter().for_each(|entry| self.annotate(entry));
            self.console.line(format_args!("::notice title=EveryTest::{}", for_github(&summary)));
            if let Some(page) = self.env.get("GITHUB_STEP_SUMMARY").filter(|page| !page.is_empty()) {
                let counts: Vec<_> =
                    parts.iter().filter(|(count, ..)| *count > 0).map(|(count, what, _)| format!("{count} {what}")).collect();
                let text = self.for_page(&format!("{} ({})", counts.join(", "), seconds(elapsed)));
                let written =
                    fs::File::options().append(true).create(true).open(page).and_then(|mut page| page.write_all(text.as_bytes()));
                if let Err(error) = written {
                    self.console.line(format_args!("  ! the page of this job on GitHub does not show the results: {error}"));
                }
            }
        }
        self.write_file(&totals, elapsed)?;
        let is_flaky = |entry: &Entry| entry.verdict() == Verdict::Flaky && !entry.test.is_aside();
        let passed = totals.failed == 0 && totals.did_not_run == 0 && !(fails_on_flaky && self.entries.iter().any(is_flaky));
        self.write_last_run(passed)?;
        self.write_documents(&totals, elapsed, passed)?;
        Ok(self.report_elsewhere(elapsed, passed)? && passed)
    }

    /// Why tests were skipped, each reason once with the number of its tests.
    fn reasons_to_skip(&self) -> Vec<(String, usize)> {
        let mut reasons: Vec<(String, usize)> = Vec::new();
        for entry in self.entries.iter().filter(|entry| entry.verdict() == Verdict::Skipped) {
            let annotations = entry.annotations();
            let skip = annotations.iter().rfind(|note| matches!(note["type"].as_str(), Some("skip" | "fixme")));
            let reason = skip.and_then(|note| note["description"].as_str()).unwrap_or_default();
            let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
            let reason = if reason.is_empty() { "no reason given".to_owned() } else { reason };
            match reasons.iter_mut().find(|(known, _)| *known == reason) {
                Some((_, count)) => *count += 1,
                None => reasons.push((reason, 1)),
            }
        }
        reasons
    }

    /// Gives the run to the reporters that Playwright has to do, and answers whether they are content with it.
    fn report_elsewhere(&self, elapsed: Duration, passed: bool) -> Result<bool> {
        if self.reporters.elsewhere.is_empty() {
            return Ok(true);
        }
        let folder = std::env::temp_dir().join(format!("everytest-{}-reports", std::process::id()));
        let known = serde_json::json!({
            "root": self.config.root, "testDir": self.config.test_root, "reporters": self.reporters.elsewhere,
        });
        fs::create_dir_all(&folder)
            .and_then(|()| fs::write(folder.join("reporters.json"), known.to_string()))
            .and_then(|()| fs::write(folder.join("report.zip"), blob::write(self, elapsed, passed)))
            .map_err(Error::io(format!("cannot write to {}", folder.display())))?;
        let names: Vec<_> = self.reporters.elsewhere.iter().map(|(name, _)| name.as_str()).collect();
        let started = Command::new("node")
            .arg("--disable-warning=ExperimentalWarning")
            .arg(runtime::script("reports.mjs")?)
            .current_dir(&self.config.root)
            .env_clear()
            .envs(self.env)
            .env("EVERYTEST_REPORTS", &folder)
            .env("PLAYWRIGHT_HTML_OPEN", "never")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(Error::io("cannot start Node, which reporters of Playwright need"))?;
        let done = self.wait(started, &format!("The {} report", names.join(", ")))?;
        let has_finished = folder.join("finished").exists();
        let _ = fs::remove_dir_all(&folder);
        let Some(done) = done else { return Ok(false) };
        for (text, is_error) in [(done.stdout, false), (done.stderr, true)] {
            let text = String::from_utf8_lossy(&text);
            match text.trim_end() {
                "" => {}
                text if is_error => self.console.error_line(text),
                text => self.console.line(text),
            }
        }
        if !has_finished && done.status.success() {
            self.console.error_line(format_args!("  ! no {} report: Playwright ended before it was written", names.join(", ")));
        }
        Ok(has_finished && done.status.success())
    }

    /// Waits for `process` to end, and answers with nothing if it took longer than it may.
    fn wait(&self, mut process: Child, what: &str) -> Result<Option<process::Output>> {
        const LOOKS_EVERY: Duration = Duration::from_millis(5);
        let (stdout, stderr) = (read(process.stdout.take()), read(process.stderr.take()));
        let mut busy = Busy::without_limit(what);
        loop {
            if let Some(status) = process.try_wait().map_err(Error::io("cannot wait for Node"))? {
                let [stdout, stderr] = [stdout, stderr].map(|text| text.join().unwrap_or_default());
                return Ok(Some(process::Output { status, stdout, stderr }));
            }
            match busy.late(self.longest) {
                Some(Late::Long(why)) => self.console.error_line(format_args!("  ! {why}")),
                Some(Late::Stuck(why)) => {
                    self.console.error_line(format_args!("  ! {why}"));
                    // It may have ended by itself just now.
                    let _ = process.kill();
                    let _ = process.wait();
                    return Ok(None);
                }
                None => sleep(LOOKS_EVERY),
            }
        }
    }

    /// Messages for GitHub to show next to the code.
    fn annotate(&self, entry: &Entry) {
        let test = entry.test;
        let top = self.env.get("GITHUB_WORKSPACE").map_or(self.config.root.as_path(), Path::new);
        let escaped = |text: &str| for_github(text).replace(':', "%3A").replace(',', "%2C");
        let place = format!("{}:{}:{}", relative(&test.file, &self.config.root), test.line, test.column);
        let title = escaped(&(self.title_at(test, &place) + &added_tags(test)));
        for run in entry.runs.iter().filter(|run| run.result.status == Status::Failed) {
            let at = run.result.errors.iter().find_map(|error| error.location.as_ref());
            let (file, line, column) = at.map_or((&test.file, test.line, test.column), |at| (&at.file, at.line, at.column));
            let file = escaped(&relative(file, top));
            let text = for_github(self.failure(test, &run.result, true, false).trim_matches('\n'));
            let level = if test.is_aside() { "warning" } else { "error" };
            self.console.line(format_args!("::{level} file={file},title={title},line={line},col={column}::{text}"));
        }
    }

    /// What the page of a job on GitHub shows. All that comes from tests is code there, so none of it is a link or HTML.
    fn for_page(&self, summary: &str) -> String {
        let mut text = format!("### EveryTest: {summary}\n\n");
        let failed: Vec<_> = self.entries.iter().filter(|entry| entry.verdict().is_failure()).collect();
        for entry in failed.iter().take(ON_PAGE) {
            let failure = entry.result().map(|result| self.failure(entry.test, result, true, false)).unwrap_or_default();
            // Half of a secret would not be found any more.
            let failure = self.cleaned(failure);
            let failure = failure.trim_matches('\n');
            let mut short: String = failure.chars().take(OF_FAILURE).collect();
            if short.len() < failure.len() {
                short.push('…');
            }
            let longest = short.split(|letter| letter != '`').map(str::len).max().unwrap_or_default();
            let fence = "`".repeat(longest.max(2) + 1);
            let _ = write!(text, "{fence}text\n{short}\n{fence}\n\n");
        }
        if failed.len() > ON_PAGE {
            let _ = write!(text, "{} more failed: see the output of this job.\n\n", failed.len() - ON_PAGE);
        }
        text
    }

    fn write_documents(&self, totals: &Totals, elapsed: Duration, passed: bool) -> Result<()> {
        for document in &self.reporters.documents {
            let text = match document.format {
                Format::Json => {
                    let mut report = json::write(self, totals, elapsed.as_secs_f64() * 1000.0);
                    self.console.mask().clean_json(&mut report);
                    serde_json::to_string_pretty(&report).map_err(|error| Error::Setup(error.to_string()))?.into_bytes()
                }
                Format::Junit => {
                    junit::write(self, totals, elapsed.as_secs_f64(), &document.options, document.file.as_deref()).into_bytes()
                }
                Format::Blob => blob::write(self, elapsed, passed),
            };
            let Some(file) = &document.file else {
                self.console.send_document(Output::Out(String::from_utf8_lossy(&text).into_owned() + "\n"));
                continue;
            };
            let folder = file.parent().unwrap_or(&self.config.root);
            if document.format == Format::Blob && !document.has_own_file(self.env) {
                forget_blobs(folder);
            }
            let written = fs::create_dir_all(folder).and_then(|()| fs::write(file, text));
            written.map_err(Error::io(format!("cannot write {}", file.display())))?;
        }
        Ok(())
    }

    /// Where a file is, from where the test files are.
    fn local(&self, file: &Path) -> String {
        relative(file, &self.config.test_root)
    }

    fn failure(&self, test: &Test, result: &TestResult, has_tags: bool, has_color: bool) -> String {
        let mark = if has_color { "\x1b[31m✗\x1b[0m" } else { "✗" };
        let mut text = format!("\n  {mark} {}\n", self.name(test, has_tags));
        if let Some(aside) = &test.aside {
            let _ = writeln!(text, "\n    {}", aside.describe());
        }
        for error in &result.errors {
            text += &describe(error, self.config.root.as_path());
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
                let note = if is_unanswered(&step.phases) { format!(", {}", phase::UNANSWERED) } else { String::new() };
                let _ = writeln!(text, "      {}{mark} {} {time}{note}", "  ".repeat(*depth), step.title);
            }
        }
        if !result.page_errors.is_empty() {
            text += "\n    Errors in the page:\n";
            for error in &result.page_errors {
                let _ = writeln!(text, "{}", indent(error, 6));
            }
        }
        if let Some(page) = &result.page {
            text += &outline(page, &self.config.root);
        }
        text.extend(result.views.iter().map(sight));
        for note in result.annotations.iter().filter(|note| note["type"] == NO_PICTURE) {
            let why = note["description"].as_str().unwrap_or_default();
            let _ = writeln!(text, "\n    There is no picture of this failure. {why}");
        }
        let _ = write!(text, "\n    Run it again: {}", self.command(test));
        if result.kept {
            let others =
                self.repeated(&self.again.finds).and(self.again.others.as_ref()).and_then(|others| self.repeated(others));
            text.push_str(others.as_deref().unwrap_or_default());
            text.push_str("\n    It waits where it stopped, for ten minutes");
            text.push_str(if others.is_some() {
                ": this command carries on from there."
            } else {
                ". To carry on from there, repeat what you ran, with all its options. The command above starts over."
            });
        }
        text
    }

    /// How the test is called on the screen.
    fn name(&self, test: &Test, has_tags: bool) -> String {
        if has_tags { self.title(test) + &added_tags(test) } else { self.title(test) }
    }

    /// What runs `test` again, from its start.
    fn command(&self, test: &Test) -> String {
        let file = test.file.strip_prefix(self.config.root.as_path()).unwrap_or(&test.file);
        let on = self.env.get("EVERYTEST_ON").map(|machine| format!("--on {machine} ")).unwrap_or_default();
        let place = format!("{}:{}", file.display(), test.line);
        let place = quoted(&place, cfg!(windows)).unwrap_or(place);
        format!("everytest check {on}{place}{}", self.repeated(&self.again.finds).unwrap_or_default())
    }

    /// Options for the command line, unless they would show a secret.
    fn repeated(&self, options: &[String]) -> Option<String> {
        let mut all = String::new();
        for word in options {
            if self.cleaned(word.clone()) != *word {
                return None;
            }
            let _ = write!(all, " {}", quoted(word, cfg!(windows))?);
        }
        Some(all)
    }

    fn cleaned(&self, mut said: String) -> String {
        self.console.mask().clean(&mut said);
        said
    }

    /// Its identity, or its number if that says what nobody should read.
    fn identity(&self, test: &Test) -> String {
        let identity = identity(test, &self.config.projects, &self.config.root);
        if self.cleaned(identity.clone()) == identity { identity } else { test.id.clone() }
    }

    pub fn title(&self, test: &Test) -> String {
        let file = test.file.strip_prefix(&self.config.root).unwrap_or(&test.file);
        self.title_at(test, &format!("{}:{}", file.display(), test.line))
    }

    fn title_at(&self, test: &Test, place: &str) -> String {
        let project = match self.config.projects[test.project].name.as_str() {
            "" => String::new(),
            name => format!("[{name}] › "),
        };
        let round = if test.round > 0 { format!(" (round {})", test.round + 1) } else { String::new() };
        format!("{project}{place} › {}{round}", test.titles.join(" › "))
    }

    fn paint(&self, style: &str, text: &str) -> String {
        if self.color { format!("\x1b[{style}m{text}\x1b[0m") } else { text.to_owned() }
    }

    /// Writes what failed or never ran as Playwright does, if a file for it was named.
    fn write_last_run(&self, passed: bool) -> Result<()> {
        let Some(file) = &self.last_run else { return Ok(()) };
        let is_open = |entry: &&Entry| matches!(entry.verdict(), Verdict::Failed | Verdict::DidNotRun | Verdict::Interrupted);
        let failed: Vec<_> = self.entries.iter().filter(is_open).map(|entry| &entry.test.id).collect();
        let content = serde_json::json!({ "status": if passed { "passed" } else { "failed" }, "failedTests": failed });
        file.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(file, format!("{content:#}")))
            .map_err(Error::io(format!("cannot write {}", file.display())))
    }

    fn write_file(&self, totals: &Totals, elapsed: Duration) -> Result<()> {
        #[derive(Serialize)]
        struct File<'a> {
            /// Its config, from the folder that this is kept for.
            #[serde(skip_serializing_if = "Option::is_none")]
            config: Option<&'a Path>,
            totals: &'a Totals,
            duration_ms: u128,
            workers: usize,
            /// Processors of the computer it ran on.
            processors: usize,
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
            attempts: usize,
            /// The command that runs it again, if it failed.
            #[serde(skip_serializing_if = "Option::is_none")]
            again: Option<String>,
            #[serde(flatten)]
            place: Option<Place>,
            /// The tries before the last one.
            #[serde(skip_serializing_if = "Vec::is_empty")]
            tried: Vec<Tried>,
            /// What it printed the last time.
            #[serde(skip_serializing_if = "<[_]>::is_empty")]
            output: &'a [Output],
            #[serde(flatten)]
            result: Option<&'a TestResult>,
        }
        /// Where and when its last try ran.
        #[derive(Serialize)]
        struct Place {
            worker: usize,
            /// Milliseconds since the run began.
            began: u128,
        }
        #[derive(Serialize)]
        struct Tried {
            #[serde(flatten)]
            place: Place,
            duration: f64,
        }
        let started = SystemTime::now().checked_sub(elapsed).unwrap_or(SystemTime::UNIX_EPOCH);
        let place =
            |run: &Run| Place { worker: run.place.1, began: run.began.duration_since(started).unwrap_or_default().as_millis() };
        let tried = |run: &Run| Tried { place: place(run), duration: run.result.duration };
        let tests = self
            .entries
            .iter()
            .map(|entry| Line {
                title: self.cleaned(self.title(entry.test)),
                id: self.identity(entry.test),
                tags: &entry.test.tags,
                verdict: entry.verdict(),
                attempts: entry.runs.len(),
                again: matches!(entry.verdict(), Verdict::Failed | Verdict::SetAside | Verdict::Flaky)
                    .then(|| self.cleaned(self.command(entry.test))),
                place: entry.runs.last().map(place),
                tried: entry.runs.iter().rev().skip(1).rev().map(tried).collect(),
                result: entry.result(),
                output: entry.runs.last().map_or(&[][..], |run| &run.result.said),
            })
            .collect();
        let processors = processors();
        let path = self.config.root.as_path().join(LAST_RUN);
        let directory = path.parent().unwrap_or(self.config.root.as_path());
        let config = self.config_file.as_deref().and_then(Path::file_name).map(Path::new);
        let file = File { config, totals, duration_ms: elapsed.as_millis(), workers: self.workers, processors, tests };
        let content = serde_json::to_vec(&file).map_err(std::io::Error::other);
        fs::create_dir_all(directory)
            .and(content)
            .and_then(|content| fs::write(&path, content))
            .map_err(Error::io(format!("cannot write {}", path.display())))
    }
}

/// The tags of a test that its titles do not say.
fn added_tags(test: &Test) -> String {
    test.tags.iter().map(|tag| format!(" {tag}")).collect()
}

/// Text as a command for GitHub takes it.
fn for_github(text: &str) -> String {
    text.replace('%', "%25").replace('\r', "%0D").replace('\n', "%0A")
}

/// The way to a file from a folder.
pub fn relative(file: &Path, from: &Path) -> String {
    let (file, from): (Vec<Component>, Vec<Component>) = (file.components().collect(), from.components().collect());
    let shared = file.iter().zip(&from).take_while(|(a, b)| a == b).count();
    let up = from[shared..].iter().map(|_| Component::ParentDir);
    up.chain(file[shared..].iter().copied()).collect::<PathBuf>().display().to_string()
}

/// A time such as `2026-12-28T10:34:26.743Z`.
fn day(time: SystemTime) -> String {
    jiff::Timestamp::try_from(time).map_or_else(|_| String::new(), |time| format!("{time:.3}"))
}

/// Test files that could not be read, as text. A reason that all of them share is said once.
pub fn load_errors(errors: &[LoadError], root: &Path) -> String {
    let (first, others) = match errors {
        [first, others @ ..] if !others.is_empty() => (&first.failure, others),
        _ => return errors.iter().map(|error| load_error(error, root)).collect(),
    };
    let is_shared = |error: &LoadError| error.failure.location.is_none() && error.failure.message == first.message;
    if first.location.is_some() || !others.iter().all(is_shared) {
        return errors.iter().map(|error| load_error(error, root)).collect();
    }
    let files = errors.iter().map(|error| format!("\n  ✗ {}", relative(&error.file, root)));
    format!("{}\n{}", files.collect::<String>(), describe(first, root))
}

/// A test file that could not be read, as text.
fn load_error(error: &LoadError, root: &Path) -> String {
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

/// How steps of a live test went, and what there is to see after them.
pub fn live(result: &TestResult, root: &Path) -> String {
    let mut text = match &result.errors[..] {
        [] => "  ✓ done\n".to_owned(),
        errors => format!("  ✗ stopped\n{}", errors.iter().map(|error| describe(error, root)).collect::<String>()),
    };
    if let Some(page) = result.page.as_ref().filter(|page| page.missing && !page.similar.is_empty()) {
        text += "\n    Nothing on the page matches. The closest:\n";
        for element in &page.similar {
            let _ = writeln!(text, "      {element}");
        }
    }
    if !result.page_errors.is_empty() {
        text += "\n    Errors in the page:\n";
        for error in &result.page_errors {
            let _ = writeln!(text, "{}", indent(error, 6));
        }
    }
    if let Some(page) = &result.page {
        let shown = unloaded(page, root).unwrap_or_else(|| format!("{} {:?}", page.url, page.title));
        let _ = writeln!(text, "\n    The page now: {shown}");
        for line in page.outline.iter().take(LIVE_LINES) {
            let _ = writeln!(text, "      {line}");
        }
        if let Some(more @ 1..) = page.outline.len().checked_sub(LIVE_LINES) {
            let _ = writeln!(text, "      … {more} more lines; print a part with console.log(await locator.ariaSnapshot())");
        }
    }
    text.extend(result.views.iter().map(sight));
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

/// What did not load, why, and which step asked for it.
fn unloaded(page: &PageView, root: &Path) -> Option<String> {
    let Unloaded { url, error, step, location, .. } = page.unloaded.as_ref()?;
    let mut text = format!("{url} did not load");
    if let Some(error) = error {
        let _ = write!(text, ": {error}");
    }
    if let Some(step) = step {
        let _ = write!(text, "\n      {step} asked for it");
    }
    if let Some(Location { file, line, .. }) = location {
        let _ = write!(text, ", at {}:{line}", file.strip_prefix(root).unwrap_or(file).display());
    }
    Some(text)
}

/// The part of the page around the line that matters most.
fn outline(page: &PageView, root: &Path) -> String {
    let title = if page.title.is_empty() { String::new() } else { format!(" {:?}", page.title) };
    let mut text = format!("\n    The page then: {}\n", unloaded(page, root).unwrap_or_else(|| page.url.clone() + &title));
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

/// A word as a shell has to be given it. `None` if PowerShell and cmd would need different ones.
fn quoted(word: &str, on_windows: bool) -> Option<String> {
    let harmless = if on_windows { r"_-.:/=+\" } else { "_-.,:/=@%+" };
    if !word.is_empty() && word.chars().all(|c| c.is_alphanumeric() || harmless.contains(c)) {
        return Some(word.to_owned());
    }
    if !on_windows {
        return Some(format!("'{}'", word.replace('\'', r"'\''")));
    }
    let is_same_in_both = !word.contains(['"', '$', '`', '%', '“', '”', '„']) && !word.ends_with('\\');
    is_same_in_both.then(|| format!("\"{word}\""))
}

fn indent(text: &str, by: usize) -> String {
    let space = " ".repeat(by);
    text.lines().map(|line| if line.is_empty() { String::new() } else { format!("{space}{line}") }).collect::<Vec<_>>().join("\n")
}

/// Removes reports of earlier runs, which would be merged with this one.
fn forget_blobs(folder: &Path) {
    let old = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    for file in old.filter(|file| file.extension().is_some_and(|ending| ending == "zip")) {
        let _ = fs::remove_file(file);
    }
}

fn milliseconds(value: f64) -> String {
    if value < 1000.0 { format!("{value:.0}ms") } else { format!("{:.1}s", value / 1000.0) }
}

fn seconds(duration: Duration) -> String {
    format!("{:.2}s", duration.as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn quotes_for_the_shell_of_the_system() {
        let all = |on_windows| {
            let words = ["a.spec.ts:3", "html,list", "my config.ts", "Ada's phone", "$HOME", r"some folder\", ""];
            words.map(|word| quoted(word, on_windows).unwrap_or_else(|| "none".into()))
        };
        assert_eq!(
            all(false),
            ["a.spec.ts:3", "html,list", "'my config.ts'", r"'Ada'\''s phone'", "'$HOME'", r"'some folder\'", "''"]
        );
        assert_eq!(
            all(true),
            ["a.spec.ts:3", r#""html,list""#, r#""my config.ts""#, r#""Ada's phone""#, "none", "none", r#""""#]
        );
    }
}
