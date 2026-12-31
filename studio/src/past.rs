//! Runs that are over, and where they are kept.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant, SystemTime},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_protocol::event::{EVENTS, Event, PICTURES, RUNS, Run, SOURCE, SOURCES, Shown, VERSION};
use jiff::{Timestamp, ZonedDateTime, civil::Date, tz::TimeZone};

use crate::{model::Status, runner::News};

/// A place that keeps runs.
pub trait Runs: Send + Sync {
    /// What there is, the last one first.
    fn list(&self) -> Vec<Past>;
    /// Tells what happened in a run, `Over` last, for as long as `tell` wants to hear more. One that still goes on is
    /// followed to its end.
    fn tell(&self, id: &str, tell: &dyn Fn(News) -> bool);
    /// A file of the project as it was then.
    fn source(&self, id: &str, file: &Path) -> Option<String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Past {
    /// What its keeper calls it.
    pub id: String,
    /// What it calls itself.
    pub run: String,
    pub at: ZonedDateTime,
    /// Who or what started it, and on which branch.
    pub from: String,
    pub branch: Option<String>,
    pub end: End,
}

#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Running,
    /// How many tests there were, how many passed, and which failed.
    Finished {
        all: usize,
        passed: usize,
        /// How many passed only after they had failed.
        flaky: usize,
        failed: Vec<String>,
        /// How many failed, which the project says is fine for now.
        aside: usize,
        /// Whether it failed as a whole, and the reason if there is one, such as a clean-up that went wrong.
        problem: Option<String>,
    },
    Stopped {
        all: usize,
        ran: usize,
    },
    /// The tests did not run, for this reason.
    Problem(String),
    /// It cannot be opened, for this reason.
    Unreadable(&'static str),
}

const DAMAGED: &str = "Its file is damaged";
const GONE: &str = "Its file is not there or cannot be read";
const NEWER: &str = "A newer EveryTest wrote it";

impl Past {
    /// What came of it, and more about that.
    pub fn says(&self) -> (String, String) {
        let from = self.from.clone();
        match &self.end {
            End::Running => ("Running".into(), from),
            End::Finished { all, failed, .. } if !failed.is_empty() => match &failed[..] {
                [only] => (format!("{only} failed"), from),
                failed => (format!("{} of {all} failed", failed.len()), failed.join(", ")),
            },
            End::Finished { passed, problem: Some(problem), .. } => {
                let why = problem.trim().lines().next().map_or_else(|| format!("{passed} passed"), ToOwned::to_owned);
                ("The run failed".into(), why)
            }
            End::Finished { passed: 0, flaky: 0, aside: 0, .. } => ("All were skipped".into(), from),
            End::Finished { passed, flaky, aside, .. } => {
                let counts = [(flaky, "flaky"), (passed, "passed"), (aside, "set aside")];
                let counts = counts.into_iter().filter(|(count, _)| **count > 0);
                (counts.map(|(count, word)| format!("{count} {word}")).collect::<Vec<_>>().join(", "), from)
            }
            End::Stopped { all, ran } => (format!("Stopped after {ran} of {all}"), from),
            End::Problem(problem) => ("The tests did not run".into(), problem.trim().lines().next().unwrap_or_default().into()),
            End::Unreadable(reason) => ("Cannot be opened".into(), (*reason).into()),
        }
    }

    pub fn has_failed(&self) -> bool {
        match &self.end {
            End::Running => false,
            End::Finished { failed, problem, .. } => !failed.is_empty() || problem.is_some(),
            End::Stopped { .. } | End::Problem(_) | End::Unreadable(_) => true,
        }
    }

    /// When something happened, `at` milliseconds after the run began.
    pub fn since(&self, at: f64) -> Option<Instant> {
        let ago = Timestamp::now().as_millisecond() - self.at.timestamp().as_millisecond();
        Instant::now().checked_sub(Duration::from_secs_f64((ago as f64 - at).max(0.0) / 1000.0))
    }

    pub fn time(&self) -> String {
        self.at.strftime("%H:%M").to_string()
    }

    /// The day it was, seen from `today`.
    pub fn day(&self, today: Date) -> String {
        let day = self.at.date();
        match () {
            () if day == today => "Today".into(),
            () if today.yesterday().is_ok_and(|yesterday| day == yesterday) => "Yesterday".into(),
            () if day.year() == today.year() => self.at.strftime("%A, %-d %B").to_string(),
            () => self.at.strftime("%-d %B %Y").to_string(),
        }
    }
}

/// The folder in which EveryTest keeps the last runs of a project.
pub struct Folder {
    runs: PathBuf,
    /// What was found the last time, by its name, and how long its file was and when it changed.
    known: Mutex<HashMap<String, (Changed, Past)>>,
}

type Changed = Option<(u64, SystemTime)>;

impl Folder {
    pub fn of(project: &Path) -> Self {
        Self { runs: project.join(RUNS), known: Mutex::default() }
    }

    /// Reads a run, unless nothing has happened to it since `known`.
    fn look(&self, id: String, known: Option<(Changed, Past)>) -> (Changed, Past) {
        let file = File::open(self.runs.join(&id).join(EVENTS));
        let about = file.as_ref().ok().and_then(|file| file.metadata().ok());
        let changed = about.and_then(|about| Some((about.len(), about.modified().ok()?)));
        let is_running = file.as_ref().is_ok_and(is_locked);
        if let Some(known) = known
            && known.0 == changed
            && changed.is_some()
            && is_running == (known.1.end == End::Running)
        {
            return known;
        }
        (changed, self.read(id, file.ok(), is_running))
    }

    fn read(&self, id: String, file: Option<File>, is_running: bool) -> Past {
        let is_there = file.is_some();
        let mut lines = file.into_iter().flat_map(|file| BufReader::new(file).lines().map_while(Result::ok)).peekable();
        let first = lines.next().unwrap_or_default();
        let unreadable = |reason| {
            let started = id.split('-').next().and_then(|started| started.parse().ok()).unwrap_or_default();
            Past {
                run: String::new(),
                at: time(started),
                from: String::new(),
                branch: None,
                end: End::Unreadable(reason),
                id: id.clone(),
            }
        };
        if !is_there {
            return unreadable(GONE);
        }
        let run = match begins(&first) {
            Ok(run) => run,
            Err(reason) => return unreadable(reason),
        };
        let mut titles: HashMap<String, String> = HashMap::new();
        // How each test ended the last time it ran.
        let mut ended: Vec<(String, Status)> = Vec::new();
        let mut has_failed_before = HashSet::new();
        let mut finished = None;
        while let Some(line) = lines.next() {
            let Ok(event) = serde_json::from_str(&line) else {
                // The last line of a run that was stopped can end anywhere.
                if lines.peek().is_none() {
                    break;
                }
                return unreadable(DAMAGED);
            };
            let status = Status::after(&event);
            match event {
                Event::Found { tests } => {
                    titles.extend(tests.into_iter().map(|mut test| (test.id, test.titles.pop().unwrap_or_default())));
                }
                Event::Began { test, attempt, carries_on, .. } => {
                    if attempt == 0 {
                        has_failed_before.remove(&test);
                    } else if !carries_on && ended.iter().any(|(known, status)| *known == test && status.is_bad()) {
                        has_failed_before.insert(test.clone());
                    }
                    ended.retain(|(known, _)| *known != test);
                    finished = None;
                }
                Event::Ended { test, .. } => ended.extend(status.map(|status| (test, status))),
                Event::Finished { passed, problem, .. } => finished = Some((passed, problem)),
                _ => {}
            }
        }
        let count = |status| ended.iter().filter(|(_, known)| *known == status).count();
        let (passed, skipped, stopped) = (count(Status::Passed), count(Status::Skipped), count(Status::Stopped));
        let flaky = ended.iter().filter(|(test, status)| *status == Status::Passed && has_failed_before.contains(test)).count();
        let failed = ended.iter().filter(|(_, status)| *status == Status::Failed);
        let end = match finished {
            _ if is_running => End::Running,
            Some((_, Some(problem))) if ended.is_empty() => End::Problem(problem),
            _ if stopped > 0 => End::Stopped { all: titles.len(), ran: ended.len() - stopped },
            None => End::Stopped { all: titles.len(), ran: ended.len() },
            Some((is_ok, problem)) => End::Finished {
                all: titles.len() - skipped.min(titles.len()),
                passed: passed - flaky,
                flaky,
                aside: count(Status::Aside),
                failed: failed.map(|(test, _)| titles.get(test).cloned().unwrap_or_default()).collect(),
                problem: if is_ok { None } else { Some(problem.unwrap_or_default()) },
            },
        };
        let from = [run.agent.or(run.ci), run.branch.clone()].into_iter().flatten().collect::<Vec<_>>().join(" on ");
        Past { run: run.id, at: time(run.started), from, branch: run.branch, end, id }
    }
}

fn time(started: u64) -> ZonedDateTime {
    let started = i64::try_from(started).ok().and_then(|started| Timestamp::from_millisecond(started).ok());
    started.unwrap_or_default().to_zoned_datetime(TimeZone::system())
}

/// Whether a folder is called as EveryTest calls that of a run, beginning with the time.
fn is_run(id: &str) -> bool {
    id.split_once('-').is_some_and(|(at, _)| at.len() == 13 && at.bytes().all(|digit| digit.is_ascii_digit()))
}

fn is_locked(file: &File) -> bool {
    let is_free = file.try_lock_shared().is_ok();
    if is_free {
        let _ = file.unlock();
    }
    !is_free
}

/// What the first line says about a run.
fn begins(line: &str) -> Result<Run, &'static str> {
    let known: serde_json::Value = serde_json::from_str(line).map_err(|_| DAMAGED)?;
    if known["version"].as_u64().is_some_and(|version| version > VERSION.into()) {
        return Err(NEWER);
    }
    match serde_json::from_value(known) {
        Ok(Event::Run(run)) => Ok(run),
        _ => Err(DAMAGED),
    }
}

impl Runs for Folder {
    fn list(&self) -> Vec<Past> {
        let folders = fs::read_dir(&self.runs).into_iter().flatten().flatten();
        let mut ids: Vec<_> =
            folders.filter_map(|folder| folder.file_name().into_string().ok()).filter(|id| is_run(id)).collect();
        ids.sort_by(|one, other| other.cmp(one));
        let mut known = self.known.lock().unwrap();
        let found: Vec<_> = ids.into_iter().map(|id| (id.clone(), self.look(id.clone(), known.remove(&id)))).collect();
        let runs = found.iter().map(|(_, (_, past))| past.clone()).collect();
        *known = found.into_iter().collect();
        runs
    }

    fn tell(&self, id: &str, tell: &dyn Fn(News) -> bool) {
        let folder = self.runs.join(id);
        let over = |problem: Option<&str>| {
            tell(News::Over { is_ok: problem.is_none(), said: problem.unwrap_or_default().to_owned() });
        };
        let Ok(file) = File::open(folder.join(EVENTS)) else { return over(Some("This run is not there any more.")) };
        // Asking for the lock at the end of the file, before reading on, leaves out nothing that is written until then.
        let lock = file.try_clone().ok();
        let is_running = || lock.as_ref().is_some_and(is_locked);
        let mut lines = BufReader::new(file);
        let mut line = String::new();
        let mut problem = None;
        loop {
            let goes_on = is_running();
            while lines.read_line(&mut line).is_ok_and(|read| read > 0) && line.ends_with('\n') {
                if let Ok(mut event) = serde_json::from_str(&line) {
                    if let Event::Screen { shows, .. } = &mut event
                        && let Shown::File(name) = shows
                    {
                        // A picture that is gone leaves a gap, like a moment nobody looked at.
                        let picture = fs::read(folder.join(PICTURES).join(&*name)).unwrap_or_default();
                        *shows = Shown::Picture(BASE64_STANDARD.encode(picture));
                    }
                    if let Event::Finished { problem: said, .. } = &event {
                        problem.clone_from(said);
                    }
                    if !tell(News::Happened(Box::new(event))) {
                        return;
                    }
                }
                line.clear();
            }
            if !goes_on {
                return over(problem.as_deref());
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn source(&self, id: &str, file: &Path) -> Option<String> {
        fs::read_to_string(self.runs.join(id).join(SOURCES).join(format!("{}{SOURCE}", file.display()))).ok()
    }
}
