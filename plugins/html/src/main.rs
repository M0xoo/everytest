//! What a run did, as a page for people, with the pictures and videos of its tests beside it.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    process,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{
    Action, ActionKind, Events, Json, Plugin, PluginError, Result, Setting,
    connection::Target,
    event::{Attachment, Event, Listed, Problem, Seen},
    from_json,
    report::{Closing, KIND},
    serve, to_json,
};
use serde_json::{Map, Value, json, value::RawValue};

const PAGE: &str = include_str!("page.html");
/// Where the run belongs in it.
const PLACE: &str = "/*RUN*/";
/// How to tell a folder of ours from any other.
const MARK: &str = "<title>EveryTest report</title>";
/// The folder of the files, beside the page.
const FILES: &str = "data";
/// Where they are until the page is there too, with something to tell runs apart that write here at once.
const NEW: &str = "data.new";
/// How long a run can take, before what it kept is taken for that of one that was ended.
const LONGEST: Duration = Duration::from_secs(24 * 60 * 60);

const HEARD: &[(&str, &str)] = &[
    ("run", "Which run it is"),
    ("found", "The tests there are"),
    ("began", "A test begins"),
    ("step_began", "A step begins"),
    ("step_ended", "A step is over"),
    ("seen", "What was on the screen"),
    ("printed", "What a test printed"),
    ("ended", "A try of a test is over"),
    ("finished", "Writes the page"),
];

const OPTIONS: &[(&str, &str)] = &[
    ("outputFolder", "Where the page goes, `playwright-report` if not given"),
    ("open", "When to open it: `always`, `never` or `on-failure`, which is what it does if not given"),
    ("title", "What the page is called"),
    ("attachmentsBaseURL", "Where the files of the page will be, if not beside it"),
    ("host", "Not used: the page needs no server"),
    ("port", "Not used: the page needs no server"),
    ("noSnippets", "Not used"),
    ("noCopyPrompt", "Not used"),
    ("doNotInlineAssets", "Not used"),
];

struct Html;

/// A step, and the numbers of those inside of it.
struct Step {
    parent: u64,
    title: String,
    kind: String,
    start: f64,
    /// Once it is over: how long it took, and what went wrong.
    end: Option<(f64, Option<String>)>,
}

/// What a test did since it began.
#[derive(Default)]
struct Going {
    steps: Vec<(u64, Step)>,
    views: Vec<Value>,
    printed: String,
}

struct Tried {
    status: String,
    is_failure: bool,
    is_aside: bool,
    shown: Value,
}

/// A run, as far as it is known.
struct Page {
    root: PathBuf,
    folder: PathBuf,
    new: PathBuf,
    options: Map<String, Value>,
    started: u64,
    tests: Vec<Listed>,
    going: HashMap<String, Going>,
    tried: HashMap<String, Vec<Tried>>,
    notes: HashMap<String, Vec<String>>,
    files: usize,
}

impl Page {
    fn open(target: Target) -> Self {
        static OPENED: AtomicUsize = AtomicUsize::new(0);
        let Target { directory, options } = target;
        let folder = directory.join(options.get("outputFolder").and_then(Value::as_str).unwrap_or("playwright-report"));
        let number = OPENED.fetch_add(1, Ordering::Relaxed);
        Self {
            new: folder.join(format!("{NEW}-{}-{number}", process::id())),
            folder,
            root: directory,
            options,
            started: 0,
            tests: Vec::new(),
            going: HashMap::new(),
            tried: HashMap::new(),
            notes: HashMap::new(),
            files: 0,
        }
    }

    fn option(&self, name: &str) -> Option<&str> {
        self.options.get(name).and_then(Value::as_str)
    }

    fn going(&mut self, test: String) -> &mut Going {
        self.going.entry(test).or_default()
    }

    fn hear(&mut self, event: Event) -> io::Result<Closing> {
        match event {
            Event::Run(run) => {
                self.started = run.started;
                self.root = run.root;
            }
            Event::Found { tests } => self.tests = tests,
            Event::Began { test, .. } => {
                self.going.insert(test, Going::default());
            }
            Event::StepBegan { test, step, parent, title, kind, start, .. } => {
                self.going(test).steps.push((step, Step { parent, title, kind, start, end: None }));
            }
            Event::StepEnded { test, step, duration, title, error, .. } => {
                if let Some((_, known)) = self.going(test).steps.iter_mut().rfind(|(number, _)| *number == step) {
                    known.end = Some((duration, error));
                    known.title = title.unwrap_or_else(|| std::mem::take(&mut known.title));
                }
            }
            Event::Seen { test, view } => self.going(test).views.extend(views(&view)),
            Event::Printed { text, test: Some(test), .. } => self.going(test).printed += &text,
            Event::Ended {
                test, status, is_failure, is_aside, duration, errors, page_errors, annotations, attachments, ..
            } => {
                let notes = annotations.into_iter().map(|note| match note.description {
                    Some(text) if note.kind == "set aside" => format!("Set aside {text}"),
                    Some(text) => format!("{}: {text}", note.kind),
                    None => note.kind,
                });
                self.notes.insert(test.clone(), notes.collect());
                let kept = attachments.iter().filter_map(|file| self.keep(file).transpose()).collect::<io::Result<Vec<_>>>()?;
                let Going { steps, mut views, printed } = self.going.remove(&test).unwrap_or_default();
                if !page_errors.is_empty() {
                    views.push(json!({ "title": "Errors in the page", "lines": page_errors }));
                }
                let problem = |error: Problem| json!({ "message": error.message, "snippet": error.snippet });
                let shown = json!({
                    "status": if status == "timedOut" { "failed" } else { &status },
                    "duration": duration,
                    "errors": errors.into_iter().map(problem).collect::<Vec<_>>(),
                    "steps": inside(&steps, 0),
                    "attachments": kept,
                    "views": if status == "skipped" { Vec::new() } else { views },
                    "output": printed,
                });
                self.tried.entry(test).or_default().push(Tried {
                    status,
                    is_failure: is_failure.unwrap_or_default(),
                    is_aside,
                    shown,
                });
            }
            Event::Finished { duration, .. } => return self.write(duration),
            _ => {}
        }
        Ok(Closing::default())
    }

    /// Puts what was attached beside the page, right away: a test may delete it later. Answers how the page finds it.
    fn keep(&mut self, attachment: &Attachment) -> io::Result<Option<Value>> {
        let from = attachment.path.as_ref().map(|path| self.root.join(path)).filter(|path| path.is_file());
        let body = attachment.body.as_ref().and_then(|body| BASE64_STANDARD.decode(body).ok());
        if from.is_none() && body.is_none() {
            return Ok(None);
        }
        if self.files == 0 {
            remove_abandoned(&self.folder)?;
            fs::create_dir_all(&self.new)?;
        }
        self.files += 1;
        let name = match &from {
            Some(from) => from.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            None => attachment.name.clone(),
        };
        let extension = Path::new(&name).extension().and_then(|extension| extension.to_str());
        let extension = extension.filter(|extension| extension.chars().all(|character| character.is_ascii_alphanumeric()));
        let kept = extension.map_or_else(|| self.files.to_string(), |extension| format!("{}.{extension}", self.files));
        match (from, body) {
            (Some(from), _) => fs::copy(from, self.new.join(&kept)).map(drop)?,
            (None, body) => fs::write(self.new.join(&kept), body.unwrap_or_default())?,
        }
        let path = match self.option("attachmentsBaseURL") {
            Some(base) => format!("{}/{kept}", base.trim_end_matches('/')),
            None => format!("{FILES}/{kept}"),
        };
        Ok(Some(json!({
            "name": attachment.name, "contentType": attachment.content_type, "path": path, "file": name, "start": attachment.start,
        })))
    }

    /// Writes the page over that of an earlier run.
    fn write(&mut self, duration: f64) -> io::Result<Closing> {
        let file = self.folder.join("index.html");
        let files = self.folder.join(FILES);
        if fs::read_to_string(&file).is_ok_and(|before| before.contains(MARK)) {
            remove_files(&files)?;
        }
        fs::create_dir_all(&self.folder)?;
        if self.files > 0 {
            fs::create_dir_all(&files)?;
            for kept in fs::read_dir(&self.new)? {
                let kept = kept?;
                fs::rename(kept.path(), files.join(kept.file_name()))?;
            }
            fs::remove_dir(&self.new)?;
        }
        let tests: Vec<_> = self.tests.iter().map(|test| self.test(test)).collect();
        let is_bad = |test: &Value| test["verdict"] == "failed" || test["verdict"] == "flaky";
        let opens = match self.option("open") {
            Some("always") => true,
            Some("never") => false,
            _ => tests.iter().any(is_bad),
        };
        let run = json!({ "started": self.started, "duration": duration, "title": self.option("title"), "tests": tests });
        fs::write(&file, PAGE.replacen(PLACE, &inside_a_script(&run), 1))?;
        let shown = file.strip_prefix(&self.root).unwrap_or(&file).display().to_string().replace('\\', "/");
        Ok(Closing { lines: vec![format!("The report: {shown}")], files: vec![self.folder.clone()], open: opens.then_some(file) })
    }

    fn test(&self, test: &Listed) -> Value {
        let mut titles = test.titles.clone();
        if test.round > 0
            && let Some(last) = titles.last_mut()
        {
            *last += &format!(" (round {})", test.round + 1);
        }
        let tried = self.tried.get(&test.id).map_or(&[][..], Vec::as_slice);
        json!({
            "id": format!("{}-{}-{}", test.project, test.id, test.round),
            "file": test.file,
            "line": test.line,
            "titles": titles,
            "project": test.project,
            "verdict": verdict(tried),
            "notes": self.notes.get(&test.id),
            "runs": tried.iter().map(|tried| &tried.shown).collect::<Vec<_>>(),
        })
    }
}

fn verdict(tried: &[Tried]) -> &'static str {
    // An earlier try says more than one that was interrupted.
    match tried.iter().rfind(|tried| tried.status != "interrupted") {
        None => "did_not_run",
        Some(last) if last.is_failure => "failed",
        Some(last) if last.is_aside => "set_aside",
        // One that skips itself on a retry has failed, too.
        Some(_) if tried.iter().any(|tried| tried.is_failure || tried.is_aside) => "flaky",
        Some(last) if last.status == "skipped" => "skipped",
        Some(_) => "passed",
    }
}

fn views(seen: &Seen) -> Vec<Value> {
    let mut views = Vec::new();
    if seen.missing && !seen.similar.is_empty() {
        views.push(json!({ "title": "Nothing on the page matches. The closest", "lines": seen.similar }));
    }
    let what = seen.url.as_ref().unwrap_or(&seen.title);
    views.push(json!({ "title": format!("The {} then: {what}", seen.name), "lines": seen.lines }));
    views
}

/// The steps inside of `parent`, in the order they began.
fn inside(steps: &[(u64, Step)], parent: u64) -> Vec<Value> {
    let own = steps.iter().filter(|(_, step)| step.parent == parent);
    let shown = own.map(|(number, step)| {
        let (duration, error) = step.end.as_ref().map_or((0.0, None), |(duration, error)| (*duration, error.as_deref()));
        json!({
            "title": step.title, "kind": step.kind, "start": step.start, "duration": duration, "error": error,
            "unfinished": step.end.is_none(), "steps": inside(steps, *number),
        })
    });
    shown.collect()
}

/// Removes what an earlier run put there, which has a number for a name.
fn remove_files(folder: &Path) -> io::Result<()> {
    for file in fs::read_dir(folder).into_iter().flatten() {
        let path = file?.path();
        let stem = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or_default();
        if path.is_file() && stem.chars().all(|character| character.is_ascii_digit()) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Removes the files of runs that ended before their page was there.
fn remove_abandoned(folder: &Path) -> io::Result<()> {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        let is_old =
            || file.metadata().and_then(|about| about.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age > LONGEST));
        if file.file_name().to_string_lossy().starts_with(NEW) && is_old() {
            remove_files(&file.path())?;
            // Not if somebody has put something else into it.
            let _ = fs::remove_dir(file.path());
        }
    }
    Ok(())
}

/// Text that cannot end the element it is in.
fn inside_a_script(value: &Value) -> String {
    value.to_string().replace('<', "\\u003c")
}

impl Plugin for Html {
    type Session = Mutex<Page>;

    fn name(&self) -> &str {
        "html"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned()]
    }

    fn actions(&self) -> Vec<Action> {
        let action = |(name, description): &(&str, &str)| Action {
            name: (*name).into(),
            description: (*description).into(),
            kind: ActionKind::Act,
        };
        HEARD.iter().map(action).collect()
    }

    fn options(&self) -> Option<Vec<Setting>> {
        let setting = |(name, description): &(&str, &str)| Setting { name: (*name).into(), description: (*description).into() };
        Some(OPTIONS.iter().map(setting).collect())
    }

    async fn open(&self, config: Option<&RawValue>, _events: Events) -> Result<Mutex<Page>> {
        Ok(Mutex::new(Page::open(from_json(config)?)))
    }

    async fn call(&self, page: &Mutex<Page>, action: &str, params: Option<&RawValue>) -> Result<Json> {
        if !HEARD.iter().any(|(name, _)| *name == action) {
            return Err(PluginError::unsupported(action));
        }
        let mut event: Value = from_json(params)?;
        event["event"] = action.into();
        let event = serde_json::from_value(event).map_err(PluginError::internal)?;
        let mut page = page.lock().unwrap();
        let folder = page.folder.display().to_string();
        let closing = page.hear(event).map_err(|error| PluginError::internal(format!("cannot write to {folder}: {error}")))?;
        to_json(&(action == "finished").then_some(closing))
    }

    async fn close(&self, _page: &Mutex<Page>) -> Result<()> {
        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    serve(Html).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_one_place_for_the_run() {
        assert_eq!(PAGE.matches(PLACE).count(), 1);
        assert!(PAGE.contains(MARK));
    }

    #[test]
    fn stays_inside_its_element() {
        let text = inside_a_script(&json!({ "title": "</script><b>" }));
        assert!(!text.contains('<'));
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["title"], "</script><b>");
    }

    #[test]
    fn says_what_came_of_a_test() {
        let tried = |all: &[(&str, bool)]| {
            let tried = |(status, is_failure): &(&str, bool)| Tried {
                status: status.trim_start_matches("aside ").to_owned(),
                is_failure: *is_failure,
                is_aside: status.starts_with("aside "),
                shown: Value::Null,
            };
            verdict(&all.iter().map(tried).collect::<Vec<_>>())
        };
        assert_eq!(tried(&[]), "did_not_run");
        assert_eq!(tried(&[("failed", true), ("passed", false)]), "flaky");
        assert_eq!(tried(&[("failed", true), ("timedOut", true)]), "failed");
        // One that should fail, and does.
        assert_eq!(tried(&[("failed", false)]), "passed");
        assert_eq!(tried(&[("skipped", false)]), "skipped");
        assert_eq!(tried(&[("failed", true), ("skipped", false)]), "flaky");
        assert_eq!(tried(&[("aside failed", false), ("aside failed", false)]), "set_aside");
        assert_eq!(tried(&[("aside failed", false), ("passed", false)]), "flaky");
    }

    #[test]
    fn puts_steps_into_each_other() {
        let step = |parent, end| Step { parent, title: String::new(), kind: String::new(), start: 1.0, end };
        let steps = [(1, step(0, Some((2.0, None)))), (2, step(1, None)), (3, step(0, None))];
        let shown = Value::from(inside(&steps, 0));
        assert_eq!(shown.as_array().unwrap().len(), 2);
        assert_eq!(shown[0]["steps"][0]["unfinished"], true);
        assert_eq!(shown[0]["unfinished"], false);
    }
}
