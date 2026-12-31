//! What a run did, as the `json` reporter of Playwright says it.

use std::time::SystemTime;

use serde_json::{Value, json};

use super::{Entry, Report, Run, Totals, Verdict, day};
use crate::{
    output::Output,
    worker::{Failure, Step, SuitePlace},
};

pub fn write(report: &Report, totals: &Totals, duration: f64) -> Value {
    let mut suites: Vec<Value> = Vec::new();
    for entry in &report.entries {
        let file = report.local(&entry.test.file);
        let suite = at(&mut suites, &SuitePlace { title: file.clone(), line: 0, column: 0 }, &file);
        let suite = entry.test.suites.iter().fold(suite, |suite, inner| {
            let within = suite.entry("suites").or_insert_with(|| json!([]));
            let Value::Array(within) = within else { unreachable!("it is made as a list") };
            at(within, inner, &file)
        });
        let is_ok = entry.is_ok();
        let title = entry.test.titles.last().cloned().unwrap_or_default();
        let (line, column) = (entry.test.line, entry.test.column);
        let Some(Value::Array(specs)) = suite.get_mut("specs") else { continue };
        let same = specs.iter_mut().find(|spec| spec["title"] == title && spec["line"] == line && spec["column"] == column);
        if let Some(Value::Array(tests)) = same.as_ref().map(|spec| &spec["tests"]) {
            let mut tests = tests.clone();
            tests.push(test(report, entry));
            if let Some(spec) = same {
                spec["ok"] = (spec["ok"] == true && is_ok).into();
                spec["tests"] = tests.into();
            }
            continue;
        }
        let tags = entry.test.all_tags.iter().map(|tag| tag.trim_start_matches('@').to_owned());
        specs.push(json!({
            "title": title, "ok": is_ok, "tags": tags.collect::<Vec<_>>(), "tests": [test(report, entry)],
            "id": entry.test.id, "file": file, "line": line, "column": column,
        }));
    }
    json!({
        "config": report.config.described,
        "suites": suites,
        "errors": report.stopped.iter().map(|why| json!({ "message": why })).collect::<Vec<_>>(),
        "stats": {
            "startTime": day(report.began), "duration": duration,
            "expected": totals.passed + totals.set_aside, "skipped": totals.skipped + totals.did_not_run + totals.interrupted,
            "unexpected": totals.failed, "flaky": totals.flaky,
        },
    })
}

/// The suite at a place in a list, which is added if it is not there yet.
fn at<'s>(suites: &'s mut Vec<Value>, place: &SuitePlace, file: &str) -> &'s mut serde_json::Map<String, Value> {
    let SuitePlace { title, line, column } = place;
    let found = suites.iter().position(|suite| suite["title"] == *title && suite["line"] == *line && suite["column"] == *column);
    let position = found.unwrap_or_else(|| {
        suites.push(json!({ "title": title, "file": file, "column": column, "line": line, "specs": [] }));
        suites.len() - 1
    });
    let Value::Object(suite) = &mut suites[position] else { unreachable!("it is made as an object") };
    suite
}

fn test(report: &Report, entry: &Entry) -> Value {
    let project = &report.config.projects[entry.test.project].name;
    let last = entry.runs.last().map(|run| &run.result);
    let mut runs = entry.runs.iter();
    let tries = 0..entry.runs.len() + entry.left_out.len();
    let results = tries
        .filter_map(|retry| Some(if entry.left_out.contains(&retry) { left_out(retry) } else { result(runs.next()?, retry) }));
    json!({
        "timeout": last.and_then(|result| result.timeout).unwrap_or(entry.test.timeout),
        "annotations": entry.annotations(),
        "expectedStatus": entry.runs.last().map_or("passed", |run| entry.expected(run)),
        "projectId": project,
        "projectName": project,
        "results": results.collect::<Vec<_>>(),
        "status": match entry.verdict() {
            Verdict::Passed | Verdict::SetAside => "expected",
            Verdict::Failed => "unexpected",
            Verdict::Flaky => "flaky",
            Verdict::Skipped | Verdict::DidNotRun | Verdict::Interrupted => "skipped",
        },
    })
}

/// A try that did not happen.
fn left_out(retry: usize) -> Value {
    json!({
        "workerIndex": -1, "parallelIndex": -1, "status": "skipped", "duration": 0, "errors": [], "stdout": [], "stderr": [],
        "retry": retry, "startTime": day(SystemTime::now()), "annotations": [], "attachments": [],
    })
}

fn result(run: &Run, retry: usize) -> Value {
    let texts = |wanted: fn(&Output) -> Option<&String>| {
        run.result.said.iter().filter_map(wanted).map(|text| json!({ "text": text })).collect::<Vec<_>>()
    };
    let errors: Vec<_> = run.errors().iter().map(error).collect();
    let mut told = json!({
        "workerIndex": run.place.0,
        "parallelIndex": run.place.1,
        "status": run.status(),
        "duration": run.result.duration,
        "errors": errors,
        "stdout": texts(|output| if let Output::Out(text) = output { Some(text) } else { None }),
        "stderr": texts(|output| if let Output::Err(text) = output { Some(text) } else { None }),
        "retry": retry,
        "startTime": day(run.began),
        "annotations": run.result.annotations,
        "attachments": run.result.attachments,
    });
    if let Some(first) = errors.first() {
        told["error"] = first.clone();
        if !first["location"].is_null() {
            told["errorLocation"] = first["location"].clone();
        }
    }
    let steps = steps(&run.result.steps);
    if !steps.is_empty() {
        told["steps"] = steps.into();
    }
    told
}

pub fn error(failure: &Failure) -> Value {
    let mut told = json!({ "message": failure.message });
    if let Some(location) = &failure.location {
        told["location"] = json!(location);
    }
    if let Some(snippet) = &failure.snippet {
        told["snippet"] = json!(snippet);
    }
    told
}

/// Those of `test.step()`.
fn steps(all: &[Step]) -> Vec<Value> {
    let own = all.iter().filter(|step| step.kind == "step");
    let tell = |step: &Step| {
        let mut told = json!({ "title": step.title, "duration": step.duration });
        if let Some(error) = &step.error {
            told["error"] = json!({ "message": error });
        }
        let inner = steps(&step.steps);
        if !inner.is_empty() {
            told["steps"] = inner.into();
        }
        told
    };
    own.map(tell).collect()
}
