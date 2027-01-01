//! What a run did, as the `blob` reporter of Playwright says it, for `playwright merge-reports`.

use std::{
    collections::HashSet,
    fs,
    path::Path,
    time::{Duration, SystemTime},
};

use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use super::{Entry, Report, Run};
use crate::{
    output::Output,
    worker::{Failure, Location, Step, SuitePlace},
    zip::Archive,
};

/// The version of the format.
const VERSION: u32 = 2;

pub fn write(report: &Report, elapsed: Duration, passed: bool) -> Vec<u8> {
    let mut blob = Blob { messages: Vec::new(), archive: Archive::default(), files: HashSet::new(), steps: 0 };
    let config = report.config;
    let mut described = config.described.clone();
    described["globalSetup"] = Value::Null;
    described["globalTeardown"] = Value::Null;
    described["metadata"] = described["metadata"].as_object().cloned().unwrap_or_default().into();
    described["workers"] = config.workers.as_ref().and_then(|count| count.parse().ok()).unwrap_or(1_u32).into();
    if let Some(fields) = described.as_object_mut() {
        fields.remove("projects");
    }
    let agent = concat!("EveryTest/", env!("CARGO_PKG_VERSION"));
    let name = report.env.get("PWTEST_BOT_NAME");
    let separator = std::path::MAIN_SEPARATOR_STR;
    let metadata =
        json!({ "version": VERSION, "userAgent": agent, "name": name, "shard": config.shard, "pathSeparator": separator });
    blob.say("onBlobReportMetadata", metadata);
    blob.say("onConfigure", json!({ "config": described }));

    let ids = ids(&report.entries);
    for (index, project) in config.projects.iter().enumerate() {
        let of_project = report.entries.iter().zip(&ids).filter(|(entry, _)| entry.test.project == index);
        let mut suites = Vec::new();
        for (entry, id) in of_project {
            add(&mut suites, report, entry, id);
        }
        if suites.is_empty() {
            continue;
        }
        let known = &config.described["projects"][index];
        let folder = |name: &str| known[name].as_str().map(|folder| report.local(Path::new(folder)));
        blob.say(
            "onProject",
            json!({ "project": {
                "metadata": known["metadata"].as_object().cloned().unwrap_or_default(), "name": project.name,
                "outputDir": folder("outputDir"), "testDir": folder("testDir"), "snapshotDir": folder("testDir"),
                "repeatEach": known["repeatEach"], "retries": known["retries"], "timeout": known["timeout"],
                "testIgnore": patterns(&known["testIgnore"]), "testMatch": patterns(&known["testMatch"]),
                "grep": [], "grepInvert": [], "dependencies": project.dependencies, "teardown": project.teardown,
                "use": {}, "suites": suites,
            } }),
        );
    }
    blob.say("onBegin", Value::Null);
    for (entry, id) in report.entries.iter().zip(&ids) {
        let mut runs = entry.runs.iter();
        for retry in 0..entry.runs.len() + entry.left_out.len() {
            if entry.left_out.contains(&retry) {
                blob.left_out(entry, id, retry);
            } else if let Some(run) = runs.next() {
                blob.run(report, entry, id, run, retry);
            }
        }
    }
    let status = if passed { "passed" } else { "failed" };
    let result = json!({ "status": status, "startTime": milliseconds(report.began), "duration": elapsed.as_secs_f64() * 1000.0 });
    blob.say("onEnd", json!({ "result": result }));
    let mask = report.console.mask();
    let tell = |message: &mut Value| {
        mask.clean_json(message);
        format!("{message}\n")
    };
    let messages: String = blob.messages.iter_mut().map(tell).collect();
    blob.archive.add("report.jsonl", messages.as_bytes());
    blob.archive.finish()
}

struct Blob {
    messages: Vec<Value>,
    archive: Archive,
    /// Those in the archive.
    files: HashSet<String>,
    /// How many steps there were, which is what they are called.
    steps: usize,
}

impl Blob {
    fn say(&mut self, method: &str, params: Value) {
        self.messages.push(json!({ "method": method, "params": params }));
    }

    fn left_out(&mut self, entry: &Entry, id: &str, retry: usize) {
        let result = format!("{id}-{retry}");
        let start = json!({
            "id": result, "retry": retry, "workerIndex": -1, "parallelIndex": -1, "startTime": milliseconds(SystemTime::now()),
        });
        self.say("onTestBegin", json!({ "testId": id, "result": start }));
        let test = json!({ "testId": id, "expectedStatus": "passed", "timeout": entry.test.timeout, "annotations": [] });
        let end = json!({ "id": result, "duration": 0, "status": "skipped", "errors": [] });
        self.say("onTestEnd", json!({ "test": test, "result": end }));
    }

    fn run(&mut self, report: &Report, entry: &Entry, id: &str, run: &Run, retry: usize) {
        let result = format!("{id}-{retry}");
        let (worker, parallel) = run.place;
        let began = milliseconds(run.began);
        let start = json!({ "id": result, "retry": retry, "workerIndex": worker, "parallelIndex": parallel, "startTime": began });
        self.say("onTestBegin", json!({ "testId": id, "result": start }));
        let place = json!({ "testId": id, "resultId": result });
        self.steps(&run.result.steps, &place, &Value::Null, began);
        for output in &run.result.said {
            let (kind, text) = match output {
                Output::Out(text) => ("stdout", text),
                Output::Err(text) => ("stderr", text),
                Output::Event(_) | Output::Kept(_) | Output::Ran { .. } | Output::Idle { .. } => continue,
            };
            self.say("onStdIO", json!({ "testId": id, "resultId": result, "type": kind, "data": text, "isBase64": false }));
        }
        let attachments: Vec<_> = run.result.attachments.iter().map(|attachment| self.attach(attachment)).collect();
        if !attachments.is_empty() {
            self.say("onAttach", json!({ "testId": id, "resultId": result, "attachments": attachments }));
        }
        let timeout = run.result.timeout.unwrap_or(entry.test.timeout);
        let test = json!({ "testId": id, "expectedStatus": entry.expected(run), "timeout": timeout, "annotations": [] });
        let end = json!({
            "id": result, "duration": run.result.duration, "status": run.status(),
            "errors": run.errors().iter().map(error).collect::<Vec<_>>(),
            "annotations": annotations(report, &super::with_aside(entry.test, &run.result.annotations)),
        });
        self.say("onTestEnd", json!({ "test": test, "result": end }));
    }

    fn steps(&mut self, steps: &[Step], place: &Value, parent: &Value, began: f64) {
        for step in steps {
            self.steps += 1;
            let id = Value::from(format!("step-{}", self.steps));
            let category = match step.kind.as_str() {
                "step" => "test.step",
                "hook" => "hook",
                _ if step.title.starts_with("expect") => "expect",
                _ => "pw:api",
            };
            let mut told = place.clone();
            told["step"] = json!({ "id": id, "title": step.title, "category": category, "startTime": began + step.start });
            if !parent.is_null() {
                told["step"]["parentStepId"] = parent.clone();
            }
            self.say("onStepBegin", told);
            self.steps(&step.steps, place, &id, began);
            if step.unfinished {
                continue;
            }
            let mut told = place.clone();
            told["step"] = json!({ "id": id, "duration": step.duration });
            if let Some(error) = &step.error {
                told["step"]["error"] = json!({ "message": error });
            }
            self.say("onStepEnd", told);
        }
    }

    /// Files go into the archive, and what is in memory into the message.
    fn attach(&mut self, attachment: &Value) -> Value {
        let mut told = json!({ "name": attachment["name"], "contentType": attachment["contentType"] });
        if let Some(path) = attachment["path"].as_str() {
            let ending = Path::new(path).extension().map_or("dat".into(), |ending| ending.to_string_lossy());
            let mark: String = Sha1::digest(path).iter().map(|byte| format!("{byte:02x}")).collect();
            let name = format!("resources/{mark}.{ending}");
            if !self.files.contains(&name)
                && let Ok(content) = fs::read(path)
            {
                self.archive.add(&name, &content);
                self.files.insert(name.clone());
            }
            told["path"] = name.into();
        }
        match &attachment["body"] {
            Value::String(body) => told["base64"] = body.as_str().into(),
            // A buffer of Node.
            Value::Object(buffer) => {
                let bytes = buffer.get("data").and_then(Value::as_array).into_iter().flatten();
                let bytes: Vec<u8> = bytes.filter_map(|byte| u8::try_from(byte.as_u64()?).ok()).collect();
                told["base64"] = BASE64_STANDARD.encode(bytes).into();
            }
            _ => {}
        }
        told
    }
}

/// Reporters find the place of an error in its stack.
fn error(failure: &Failure) -> Value {
    let mut told = super::json::error(failure);
    if let Some(Location { file, line, column }) = &failure.location {
        told["stack"] = format!("Error: {}\n    at {}:{line}:{column}", failure.message, file.display()).into();
    }
    told
}

/// What each test is called, which no other one may be.
fn ids(entries: &[Entry]) -> Vec<String> {
    let mut known = HashSet::new();
    let name = |(index, entry): (usize, &Entry)| {
        let id = &entry.test.id;
        let id = if id.is_empty() || known.contains(id) { format!("{id}test-{index}") } else { id.clone() };
        known.insert(id.clone());
        id
    };
    entries.iter().enumerate().map(name).collect()
}

fn add(suites: &mut Vec<Value>, report: &Report, entry: &Entry, id: &str) {
    let test = entry.test;
    let file = report.local(&test.file);
    let top = SuitePlace { title: file.clone(), line: 0, column: 0 };
    let within = std::iter::once(&top).chain(&test.suites).fold(suites, |suites, place| entries_of(suites, place, &file));
    within.push(json!({
        "testId": id, "title": test.titles.last(), "location": { "file": file, "line": test.line, "column": test.column },
        "retries": test.retries, "tags": test.all_tags, "repeatEachIndex": test.round,
        "annotations": annotations(report, &super::with_aside(test, &test.annotations)),
    }));
}

/// What is in the suite at a place in a list, which is added if it is not there yet.
fn entries_of<'s>(suites: &'s mut Vec<Value>, place: &SuitePlace, file: &str) -> &'s mut Vec<Value> {
    let suite = json!({ "file": file, "line": place.line, "column": place.column });
    let is_it = |one: &Value| one["entries"].is_array() && one["title"] == place.title && one["location"] == suite;
    let position = suites.iter().position(is_it).unwrap_or_else(|| {
        suites.push(json!({ "title": place.title, "location": suite, "entries": [] }));
        suites.len() - 1
    });
    let Value::Array(entries) = &mut suites[position]["entries"] else { unreachable!("it is made as a list") };
    entries
}

fn annotations(report: &Report, all: &[Value]) -> Vec<Value> {
    let tell = |annotation: &Value| {
        let mut annotation = annotation.clone();
        if let Some(file) = annotation["location"]["file"].as_str().map(|file| report.local(Path::new(file))) {
            annotation["location"]["file"] = file.into();
        }
        annotation
    };
    all.iter().map(tell).collect()
}

/// Expressions say `/source/flags`, and everything else is a pattern for files.
fn patterns(all: &Value) -> Vec<Value> {
    let tell = |pattern: &str| match pattern.strip_prefix('/').and_then(|rest| rest.rsplit_once('/')) {
        Some((source, flags)) if flags.chars().all(|flag| flag.is_ascii_lowercase()) => {
            json!({ "r": { "source": source, "flags": flags } })
        }
        _ => json!({ "s": pattern }),
    };
    all.as_array().into_iter().flatten().filter_map(Value::as_str).map(tell).collect()
}

/// Since 1970.
fn milliseconds(time: SystemTime) -> f64 {
    time.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as f64
}
