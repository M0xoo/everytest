//! Presses in the window, with a stand-in for the engine that tells what it is told to.

use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

mod looks;

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_protocol::event::{EVENTS, LOCK, PICTURES, RUNS, SOURCES};
use rune::{Env, Key, KeyEvent, Mods, Runtime, TextEdit};
use serde_json::{Value, json};

use crate::{
    keys,
    model::Status,
    past::{Folder, Past, Runs},
    server::{Account, signed_in},
    state::{Goal, Panel, State},
    team::Place,
    view::view,
};

const TEST: &str = "\
import { test, expect } from 'everytest';

test('saves for later', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Watch' }).click();
  await expect(page.getByText('Saved')).toBeVisible();
});

test('opens', async ({ page }) => {
  await page.goto('/');
});
";

fn lines(events: &[Value]) -> String {
    events.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n") + "\n"
}

/// A folder with a test in it, and an engine that fails until the test looks for `Save`.
fn folder() -> PathBuf {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let root = env::temp_dir().join(format!("everytest-studio-{}-{number}", std::process::id()));
    fs::create_dir_all(root.join("node_modules/.bin")).unwrap();
    let file = "a.spec.ts";
    fs::write(root.join(file), TEST).unwrap();
    let listed = |id: &str, line: u32, title: &str| json!({ "id": id, "project": "", "file": file, "line": line, "titles": [title], "plugins": ["chromium"] });
    let (saves, opens) = (listed("saves", 3, "saves for later"), listed("opens", 9, "opens"));
    let step = |id: u64, title: &str, line: u32, start: u32| {
        json!({ "event": "step_began", "test": "saves", "step": id, "parent": 0, "title": title, "kind": "call",
            "start": start, "file": file, "line": line })
    };
    let ended = |id: u64, duration: u32, error: Option<&str>| json!({ "event": "step_ended", "test": "saves", "step": id, "duration": duration, "error": error, "kept": false });
    let title = "page.getByRole('button', { name: 'Watch' }).click()";
    let message = format!("TimeoutError: {title}: no element matches");
    let seen = json!({ "name": "page", "title": "A page", "url": "http://a/", "size": [400, 800],
        "lines": ["main", "  button \"Save\"", "  button \"Share\""],
        "areas": [[0, 0, 400, 800], [20, 100, 80, 40], [120, 100, 80, 40]],
        "similar": ["button \"Share\""], "similar_areas": [[120, 100, 80, 40]] });
    let picture = include_str!("../tests/screen.b64").trim();
    let end = |status: &str, errors: Value| {
        json!({ "event": "ended", "test": "saves", "status": status, "duration": 3200, "kept": status == "failed",
            "errors": errors, "page_errors": [] })
    };
    let began = json!({ "event": "began", "test": "saves", "attempt": 0, "carries_on": false, "at": 5, "worker": 0 });
    let screen = json!({ "event": "screen", "test": "saves", "at": 95, "shows": { "picture": picture } });
    let run = json!({ "event": "run", "version": 1, "id": "1", "started": 0, "root": root });
    let list = [run.clone(), json!({ "event": "found", "tests": [saves, opens] })];
    let fails = [
        run.clone(),
        json!({ "event": "found", "tests": [saves] }),
        began.clone(),
        step(1, "page.goto('/')", 4, 10),
        ended(1, 80, None),
        screen.clone(),
        step(2, title, 5, 200),
        ended(2, 3000, Some(&message)),
        json!({ "event": "seen", "test": "saves", "view": seen }),
        end("failed", json!([{ "message": message, "file": file, "line": 5 }])),
    ];
    let passes = [run, began, step(1, "page.goto('/')", 4, 10), ended(1, 80, None), screen, end("passed", json!([]))];
    fs::write(root.join("list"), lines(&list)).unwrap();
    fs::write(root.join("fails"), lines(&fails)).unwrap();
    fs::write(root.join("passes"), lines(&passes)).unwrap();
    let engine = "#!/bin/sh\necho \"$*\" >> calls\ncase \"$*\" in *--list*) cat list; exit;; esac\n\
        if [ \"$1\" = recorder ]; then while read -r wish; do printf '%s\\n' \"$wish\" >> wishes; case \"$wish\" in *nowhere*) cat refused;; *) cat answered;; esac; done; exit; fi\n\
        if grep -q \"'Save'\" a.spec.ts; then cat passes; else cat fails; exit 1; fi\n";
    let command = root.join("node_modules/.bin/everytest");
    fs::write(&command, engine).unwrap();
    fs::set_permissions(&command, fs::Permissions::from_mode(0o755)).unwrap();
    root
}

fn open() -> (Runtime<State>, PathBuf) {
    let root = folder();
    let mut state = State::default();
    state.open(root.clone());
    state.wait();
    let mut window = Runtime::new(state, view, (1440.0, 900.0), Env::new(true, 1.0));
    window.frame(0.0);
    (window, root)
}

fn click(window: &mut Runtime<State>, role: &str, name: &str) {
    window.click_by_role(role, name);
    window.update(|state, _| state.wait());
    window.frame(1.0);
}

fn shows(window: &Runtime<State>, role: &str, name: &str) -> bool {
    window.find_by_role(role, name).is_ok()
}

#[test]
fn runs_the_chosen_test_and_shows_where_it_stopped() {
    let (mut window, root) = open();
    assert_eq!(window.state.selected.as_deref(), Some("saves"));
    click(&mut window, "button", "Run");
    let calls = fs::read_to_string(root.join("calls")).unwrap();
    assert_eq!(calls.lines().last(), Some(&*format!("check --watch --continue=always {}:3", root.join("a.spec.ts").display())));
    assert!(shows(&window, "option", "saves for later, failed"));
    assert!(shows(&window, "button", "Open “/”"));
    assert!(shows(&window, "button", "Carry on"));
    let said = window.state.for_agent().unwrap();
    assert!(said.contains("no element matches\nat a.spec.ts:5 await page.getByRole"), "{said}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_picked_element_mends_the_test_which_then_carries_on() {
    let (mut window, root) = open();
    click(&mut window, "button", "Run");
    assert!(shows(&window, "button", "Use “Share”"));
    click(&mut window, "button", "Pick something on the screen");
    let ([left, top, wide, _], _) = window.presented("screen").unwrap();
    let scale = wide / 400.0;
    let (x, y) = (left + 60.0 * scale, top + 120.0 * scale);
    window.pointer_move(x, y);
    window.frame(1.1);
    assert_eq!(window.state.pointed, Some(1));
    window.pointer_down(x, y);
    window.pointer_up(x, y);
    window.frame(1.2);
    assert_eq!((window.state.picked, window.state.picks), (Some(1), false));
    click(&mut window, "button", "Use “Save”");
    assert_eq!(fs::read_to_string(root.join("a.spec.ts")).unwrap(), TEST.replace("'Watch'", "'Save'"));
    assert!(window.state.selected().unwrap().status == Status::Passed);
    assert!(shows(&window, "button", "Run"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_steps_change_into_code_and_the_playhead_moves() {
    let (mut window, root) = open();
    click(&mut window, "button", "Run");
    click(&mut window, "tab", "Code");
    assert!(window.state.panel == Panel::Code && window.find("code-failure").is_some());
    click(&mut window, "tab", "Steps");
    click(&mut window, "button", "Open “/”");
    assert_eq!(window.state.at, Some(95.0));

    let ([left, top, wide, _], _) = window.presented("playhead").unwrap();
    window.pointer_down(left + wide / 4.0, top + 10.0);
    window.pointer_move(left + wide / 2.0, top + 10.0);
    window.pointer_up(left + wide / 2.0, top + 10.0);
    window.frame(1.3);
    assert!((window.state.at.unwrap() - 1600.0).abs() < 5.0, "{:?}", window.state.at);
    window.update(|state, tx| {
        keys(state, &KeyEvent { key: Key::Left, mods: Default::default() }, tx);
    });
    assert_eq!(window.state.at, Some(95.0));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn finding_leaves_out_other_tests() {
    let (mut window, root) = open();
    window.update(|state, _| state.find = rune::TextEdit::new("ope"));
    window.frame(1.0);
    assert!(shows(&window, "option", "opens") && !shows(&window, "option", "saves for later"));
    click(&mut window, "option", "opens");
    assert_eq!(window.state.selected.as_deref(), Some("opens"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn says_why_the_tests_did_not_run() {
    let root = folder();
    fs::write(root.join("node_modules/.bin/everytest"), "#!/bin/sh\necho 'no such project' >&2\nexit 1\n").unwrap();
    let mut state = State::default();
    state.open(root.clone());
    state.wait();
    assert_eq!(state.problem.as_deref(), Some("no such project"));
    state.start(&Goal::All);
    state.wait();
    assert_eq!(state.problem.as_deref(), Some("no such project"));
    fs::remove_dir_all(root).unwrap();
}

/// Keeps a run in the folder as EveryTest does, `ago` hours before now.
fn keep(root: &Path, ago: u64, events: &str, more: &Value) -> PathBuf {
    let started = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64 - ago * 3_600_000;
    let folder = root.join(RUNS).join(format!("{started:013}-{ago}"));
    fs::create_dir_all(folder.join(PICTURES)).unwrap();
    fs::create_dir_all(folder.join(SOURCES)).unwrap();
    fs::write(folder.join(SOURCES).join("a.spec.ts.txt"), TEST).unwrap();
    let mut events: Vec<Value> = events.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    for (name, value) in more.as_object().unwrap() {
        events[0][name] = value.clone();
    }
    events[0]["id"] = format!("run {ago}").into();
    events[0]["started"] = started.into();
    for event in &mut events {
        if let Some(picture) = event["shows"]["picture"].as_str() {
            fs::write(folder.join(PICTURES).join("1.png"), BASE64_STANDARD.decode(picture).unwrap()).unwrap();
            event["shows"] = json!({ "file": "1.png" });
        }
    }
    fs::write(folder.join(EVENTS), lines(&events)).unwrap();
    folder
}

fn fails(root: &Path) -> String {
    fs::read_to_string(root.join("fails")).unwrap() + r#"{"event":"finished","passed":false,"duration":4100,"problem":null}"#
}

fn list_runs(window: &mut Runtime<State>) {
    let button = if shows(window, "button", "1 failed. Earlier runs") { "1 failed" } else { "No results" };
    click(window, "button", &format!("{button}. Earlier runs"));
}

fn says(window: &Runtime<State>) -> Vec<(String, String)> {
    window.state.runs.iter().flatten().map(Past::says).collect()
}

#[test]
fn an_earlier_run_opens_as_it_was() {
    let (mut window, root) = open();
    keep(&root, 50, &fails(&root), &json!({ "branch": "reading-list", "agent": "Claude Code" }));
    // The test is another one by now.
    let changed = TEST.replace("'Watch'", "'Look'");
    fs::write(root.join("a.spec.ts"), &changed).unwrap();
    list_runs(&mut window);
    assert_eq!(says(&window), [("saves for later failed".into(), "Claude Code on reading-list".into())]);
    let past = window.state.runs.as_ref().unwrap()[0].clone();
    let name = format!("saves for later failed, Claude Code on reading-list, {}", past.time());
    click(&mut window, "option", &name);
    window.update(|state, _| state.wait_for_opened());
    window.frame(1.1);
    assert!(!window.state.lists_runs && shows(&window, "button", "Run again") && !shows(&window, "button", "Run"));
    assert!(shows(&window, "option", "saves for later, failed"));
    assert_eq!(window.state.selected().unwrap().frames.len(), 1);
    assert_eq!(window.state.took, Some(4100.0));
    // What it would mend is not there any more.
    assert!(!shows(&window, "button", "Use “Share”"));
    click(&mut window, "tab", "Code");
    assert!(shows(&window, "button", "await page.getByRole('button', { name: 'Watch' }).click();"));
    click(&mut window, "tab", "Steps");

    let ([left, top, wide, _], _) = window.presented("playhead").unwrap();
    window.pointer_down(left + wide / 4.0, top + 10.0);
    window.pointer_move(left + wide / 2.0, top + 10.0);
    window.pointer_up(left + wide / 2.0, top + 10.0);
    window.frame(1.3);
    assert!((window.state.at.unwrap() - 1600.0).abs() < 5.0, "{:?}", window.state.at);
    assert!(window.presented("screen").is_some());
    // The first picture is from later.
    window.update(|state, _| state.at = Some(50.0));
    window.frame(1.4);
    assert!(window.presented("screen").is_none());

    click(&mut window, "button", "Back to now");
    assert!(window.state.opened.is_none() && shows(&window, "option", "saves for later"));
    assert!(window.state.selected().unwrap().steps.is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_test_of_an_earlier_run_runs_again() {
    let (mut window, root) = open();
    keep(&root, 1, &fails(&root), &json!({}));
    list_runs(&mut window);
    window.update(|state, _| {
        let past = state.runs.as_ref().unwrap()[0].clone();
        state.open_run(past);
        state.wait_for_opened();
    });
    window.frame(1.0);
    // The file is as it was, so it can still be mended.
    assert!(shows(&window, "button", "Use “Share”"));
    click(&mut window, "button", "Run again");
    assert!(window.state.opened.is_none());
    let calls = fs::read_to_string(root.join("calls")).unwrap();
    assert!(calls.lines().last().unwrap().ends_with("a.spec.ts:3"), "{calls}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn says_what_is_wrong_with_a_run_that_cannot_be_opened() {
    let (mut window, root) = open();
    let fails = fails(&root);
    let stopped = fails.lines().take(5).collect::<Vec<_>>().join("\n");
    let stopped = keep(&root, 1, &stopped, &json!({ "branch": "main" }));
    let torn = fs::read_to_string(stopped.join(EVENTS)).unwrap() + "{\"event\":\"scr";
    fs::write(stopped.join(EVENTS), torn).unwrap();
    keep(&root, 2, &fails, &json!({ "version": 2 }));
    let damaged = keep(&root, 3, &fails, &json!({}));
    let half = fs::read_to_string(damaged.join(EVENTS)).unwrap().replacen("step_began", "step", 1);
    fs::write(damaged.join(EVENTS), half).unwrap();
    let empty = keep(&root, 4, &fails, &json!({}));
    fs::write(empty.join(EVENTS), "").unwrap();
    let problem = "{\"event\":\"finished\",\"passed\":false,\"duration\":9,\"problem\":\"no such project\\nmore\"}";
    let first = fails.lines().next().unwrap();
    keep(&root, 5, &format!("{first}\n{problem}"), &json!({}));
    let running = keep(&root, 6, first, &json!({}));
    let lock = fs::File::create(running.join(LOCK)).unwrap();
    lock.lock().unwrap();
    let gone = keep(&root, 7, first, &json!({}));
    fs::remove_file(gone.join(EVENTS)).unwrap();
    fs::create_dir(root.join(RUNS).join("mine")).unwrap();
    list_runs(&mut window);
    let of = |title: &str, more: &str| (title.to_owned(), more.to_owned());
    assert_eq!(
        says(&window),
        [
            of("Stopped after 0 of 1", "main"),
            of("Cannot be opened", "A newer EveryTest wrote it"),
            of("Cannot be opened", "Its file is damaged"),
            of("Cannot be opened", "Its file is damaged"),
            of("The tests did not run", "no such project"),
            of("Running", ""),
            of("Cannot be opened", "Its file is not there or cannot be read"),
        ]
    );
    drop(lock);
    window.update(|state, _| {
        let past = state.runs.as_ref().unwrap()[4].clone();
        state.open_run(past);
        state.wait_for_opened();
    });
    assert_eq!(window.state.problem.as_deref(), Some("no such project\nmore"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_run_goes_on_behind_an_earlier_one() {
    let (mut window, root) = open();
    keep(&root, 1, &fails(&root), &json!({}));
    list_runs(&mut window);
    window.update(|state, _| {
        let past = state.runs.as_ref().unwrap()[0].clone();
        state.start(&Goal::All);
        state.open_run(past);
        state.wait_for_opened();
        state.wait();
        assert!(state.opened.is_some() && !state.is_running());
        state.back_to_now();
        assert!(state.selected().unwrap().status == Status::Failed);
    });
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn an_earlier_run_does_not_hide_what_is_wrong_now() {
    let (mut window, root) = open();
    keep(&root, 1, &fails(&root), &json!({}));
    let engine = "#!/bin/sh\nsleep 0.5\necho 'no server' >&2\nexit 1\n";
    fs::write(root.join("node_modules/.bin/everytest"), engine).unwrap();
    list_runs(&mut window);
    window.update(|state, _| {
        let past = state.runs.as_ref().unwrap()[0].clone();
        state.start(&Goal::All);
        state.open_run(past);
        state.wait_for_opened();
        assert!(state.problem.is_none() && state.is_running());
        state.wait();
        state.back_to_now();
        assert_eq!(state.problem.as_deref(), Some("no server"));
    });
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_run_can_fail_although_its_tests_passed() {
    let (mut window, root) = open();
    let passes = fs::read_to_string(root.join("passes")).unwrap();
    let finished =
        |problem: &str| format!("{passes}{{\"event\":\"finished\",\"passed\":false,\"duration\":9,\"problem\":{problem}}}");
    keep(&root, 1, &finished("null"), &json!({}));
    keep(&root, 2, &finished("\"the server did not stop\""), &json!({}));
    list_runs(&mut window);
    let of = |more: &str| ("The run failed".to_owned(), more.to_owned());
    assert_eq!(says(&window), [of("1 passed"), of("the server did not stop")]);
    assert!(window.state.runs.iter().flatten().all(Past::has_failed));
    fs::remove_dir_all(root).unwrap();
}

/// A run with two tests in it, of which `events` tells more, opened.
fn opened(events: &[Value]) -> (Runtime<State>, PathBuf) {
    let (mut window, root) = open();
    let list = fs::read_to_string(root.join("list")).unwrap();
    keep(&root, 1, &(list + &lines(events)), &json!({ "branch": "main" }));
    list_runs(&mut window);
    window.update(|state, _| {
        let past = state.runs.as_ref().unwrap()[0].clone();
        state.open_run(past);
        state.wait_for_opened();
    });
    window.frame(3.0);
    (window, root)
}

fn began(test: &str, attempt: u32) -> Value {
    json!({ "event": "began", "test": test, "attempt": attempt, "carries_on": false, "at": 5, "worker": 0 })
}

fn step(test: &str, id: u64, title: &str) -> Value {
    json!({ "event": "step_began", "test": test, "step": id, "parent": 0, "title": title, "kind": "call", "start": id * 10,
        "file": "a.spec.ts", "line": 4 })
}

fn step_ended(test: &str, id: u64, error: Option<&str>) -> Value {
    json!({ "event": "step_ended", "test": test, "step": id, "duration": 5, "error": error, "kept": false })
}

fn ended(test: &str, status: &str, is_failure: bool, errors: &[&str]) -> Value {
    let errors: Vec<_> = errors.iter().map(|message| json!({ "message": message, "file": null, "line": null })).collect();
    json!({ "event": "ended", "test": test, "status": status, "is_failure": is_failure, "duration": 20, "kept": false, "errors": errors,
        "page_errors": [] })
}

fn finished(passed: bool) -> Value {
    json!({ "event": "finished", "passed": passed, "duration": 30, "problem": null })
}

/// Whether a text with `said` in it stands in the window.
fn reads(window: &Runtime<State>, said: &str) -> bool {
    window.elements().iter().any(|element| element.text.as_ref().is_some_and(|text| text.contains(said)))
}

#[test]
fn a_test_that_should_fail_is_right_when_it_does_and_wrong_when_it_passes() {
    let (window, root) = opened(&[
        began("saves", 0),
        step("saves", 1, "expect(1).toBe(2)"),
        step_ended("saves", 1, Some("not the same")),
        ended("saves", "failed", false, &["not the same"]),
        began("opens", 0),
        ended("opens", "passed", true, &["Expected to fail, but passed"]),
        finished(false),
    ]);
    assert_eq!(says(&window), [("opens failed".into(), "main".into())]);
    assert!(shows(&window, "option", "saves for later, passed") && shows(&window, "option", "opens, failed"));
    assert!(reads(&window, "It failed, as the test says it should"));
    assert!(!shows(&window, "button", "Copy for agent"));
    let mut window = window;
    click(&mut window, "option", "opens, failed");
    assert!(reads(&window, "Expected to fail, but passed"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_test_set_aside_fails_without_its_run() {
    let mut aside = ended("saves", "failed", false, &["not the same"]);
    aside["is_aside"] = true.into();
    aside["annotations"] = json!([{ "type": "set aside", "description": "until 2999-01-01: The bank is slow" }]);
    let (window, root) = opened(&[
        began("saves", 0),
        step("saves", 1, "expect(1).toBe(2)"),
        step_ended("saves", 1, Some("not the same")),
        aside,
        began("opens", 0),
        ended("opens", "passed", false, &[]),
        finished(true),
    ]);
    assert_eq!(says(&window), [("1 passed, 1 set aside".into(), "main".into())]);
    assert!(shows(&window, "option", "saves for later, set aside"));
    assert!(shows(&window, "button", "1 passed, 1 set aside. Earlier runs"));
    assert!(reads(&window, "Set aside until 2999-01-01: The bank is slow"));
    assert!(shows(&window, "button", "Copy for agent"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_test_that_failed_before_it_passed_is_flaky() {
    let (window, root) = opened(&[
        began("saves", 0),
        ended("saves", "failed", true, &["no"]),
        began("saves", 1),
        ended("saves", "passed", false, &[]),
        began("opens", 0),
        ended("opens", "passed", false, &[]),
        finished(true),
    ]);
    assert_eq!(says(&window), [("1 flaky, 1 passed".into(), "main".into())]);
    assert!(shows(&window, "option", "saves for later, flaky") && shows(&window, "option", "opens, passed"));
    assert!(shows(&window, "button", "1 passed, 1 flaky. Earlier runs"));
    assert!(reads(&window, "It failed once before it passed"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn every_failure_of_a_test_is_explained() {
    let (window, root) = opened(&[
        began("saves", 0),
        step("saves", 1, "expect.soft(one).toBe(1)"),
        step_ended("saves", 1, Some("One is 2")),
        step("saves", 2, "expect.soft(two).toBe(2)"),
        step_ended("saves", 2, Some("Two is 3")),
        ended("saves", "failed", true, &["One is 2", "Two is 3", "Error: untidy"]),
        finished(false),
    ]);
    for said in ["One is 2", "Two is 3", "Error: untidy"] {
        assert!(reads(&window, said), "{said}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_failed_check_says_what_was_there_instead() {
    let title = "expect(page.getByLabel('Name')).toHaveValue()";
    let message = format!("Error: {title} failed\n\nExpected: \"Ada\"\nReceived: \"Bob\"");
    let (window, root) = opened(&[
        began("saves", 0),
        step("saves", 1, title),
        step_ended("saves", 1, Some(&message)),
        ended("saves", "failed", true, &[&message]),
        finished(false),
    ]);
    assert!(reads(&window, "Expected: \"Ada\"\nReceived: \"Bob\""));
    assert!(!reads(&window, "Expect("));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_test_without_steps_says_so() {
    let (window, root) = opened(&[began("saves", 0), ended("saves", "passed", false, &[]), finished(true)]);
    assert!(reads(&window, "This test has no steps"));
    assert!(!reads(&window, "No picture of it was kept"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn what_was_printed_is_there() {
    let printed = |text: &str, is_error: bool| json!({ "event": "printed", "text": text, "is_error": is_error });
    let (mut window, root) = opened(&[
        printed("the cart has ", false),
        printed("\u{1b}[32m3 mugs\u{1b}[39m\n", false),
        began("saves", 0),
        printed("no stock\n", true),
        ended("saves", "passed", false, &[]),
        finished(true),
    ]);
    click(&mut window, "tab", "Output");
    assert!(reads(&window, "the cart has 3 mugs\nno stock"));
    window.update(|state, _| state.back_to_now());
    window.frame(3.1);
    assert!(!reads(&window, "3 mugs") && reads(&window, "Nothing was printed"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_run_that_was_stopped_says_in_which_test() {
    let (mut window, root) = opened(&[began("saves", 0), step("saves", 1, "page.goto('/')")]);
    assert!(shows(&window, "option", "saves for later, stopped") && shows(&window, "option", "opens, did not run"));
    assert!(reads(&window, "The run was stopped here"));
    click(&mut window, "option", "opens, did not run");
    assert!(reads(&window, "It did not run") && !reads(&window, "Run it to see what it does"));
    fs::remove_dir_all(root).unwrap();
}

/// Never change that file. Whoever comes back to a run of last year has one like it.
#[test]
fn a_run_kept_by_the_first_version_opens() {
    let (mut window, root) = open();
    let folder = root.join(RUNS).join("1798500000000-kept-by-version-1");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(EVENTS), include_str!("version-1.jsonl")).unwrap();
    list_runs(&mut window);
    assert_eq!(says(&window), [("saves for later failed".into(), "GitHub Actions on main".into())]);
    window.update(|state, _| {
        let past = state.runs.as_ref().unwrap()[0].clone();
        state.open_run(past);
        state.wait_for_opened();
    });
    window.frame(3.0);
    assert!(window.state.problem.is_none());
    for test in ["saves for later, failed", "opens, passed", "later"] {
        assert!(shows(&window, "option", test), "{test}");
    }
    assert!(window.state.tests.iter().all(|test| test.steps.len() == usize::from(test.title() != "later")));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_run_that_says_no_more_is_one_line_in_the_list() {
    let (mut window, root) = open();
    keep(&root, 1, &fails(&root), &json!({ "branch": null, "agent": null, "ci": null }));
    keep(&root, 2, &fails(&root), &json!({ "branch": "reading-list", "agent": null, "ci": null }));
    list_runs(&mut window);
    window.frame(1.0);
    let ids: Vec<_> = window.state.runs.iter().flatten().map(|past| past.id.clone()).collect();
    let high = |id: &String| window.presented(&format!("past-{id}")).unwrap().0[3];
    assert_eq!(ids.iter().map(high).collect::<Vec<_>>(), [32.0, 48.0]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_list_of_runs_keeps_up_with_them() {
    let root = folder();
    let fails = fails(&root);
    let first = fails.lines().next().unwrap();
    let running = keep(&root, 1, first, &json!({}));
    let lock = fs::File::create(running.join(LOCK)).unwrap();
    lock.lock().unwrap();
    let runs = Folder::of(&root);
    let says = || runs.list().iter().map(|past| past.says().0).collect::<Vec<_>>();
    assert_eq!(says(), ["Running"]);
    drop(lock);
    assert_eq!(says(), ["Stopped after 0 of 0"]);
    fs::write(running.join(EVENTS), &fails).unwrap();
    keep(&root, 0, &fails, &json!({}));
    assert_eq!(says(), ["saves for later failed", "saves for later failed"]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_test_that_is_gone_cannot_run_again() {
    let (mut window, root) = open();
    keep(&root, 1, &fails(&root).replace("\"saves\"", "\"gone\""), &json!({}));
    list_runs(&mut window);
    window.update(|state, _| {
        let past = state.runs.as_ref().unwrap()[0].clone();
        state.open_run(past);
        state.wait_for_opened();
    });
    window.frame(3.0);
    assert_eq!(window.state.selected.as_deref(), Some("gone"));
    assert!(reads(&window, "Not in the project any more") && !shows(&window, "button", "Run again"));
    window.update(|state, _| state.start_selected());
    assert!(window.state.opened.is_some());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_test_with_thousands_of_steps_builds_only_those_in_view() {
    let titles: Vec<_> = (1..=3000).map(|id| format!("page.goto('/{id}')")).collect();
    let steps = titles.iter().zip(1..).flat_map(|(title, id)| [step("saves", id, title), step_ended("saves", id, None)]);
    let events: Vec<_> =
        [began("saves", 0)].into_iter().chain(steps).chain([ended("saves", "passed", false, &[]), finished(true)]).collect();
    let (mut window, root) = opened(&events);
    assert_eq!(window.state.selected().unwrap().steps.len(), 3000);
    assert!(shows(&window, "button", "Open “/1”") && !shows(&window, "button", "Open “/3000”"));
    click(&mut window, "button", "Open “/2”");
    assert_eq!(window.state.at, Some(25.0));
    fs::remove_dir_all(root).unwrap();
}

/// A server of a team that answers what `answers` has for the beginning of a path, and who is signed in there.
fn team(answers: Vec<(&'static str, Value)>) -> Place {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
            let asked: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
            let path = asked[0].split(' ').nth(1).unwrap();
            let answer = answers.iter().find(|(begins, _)| path.starts_with(begins)).map(|(_, answer)| match answer {
                Value::String(lines) => lines.clone(),
                answer => answer.to_string(),
            });
            let status = if answer.is_some() { "200 OK" } else { "404 Not Found" };
            let body = answer.unwrap_or_else(|| "{}".into());
            write!(stream, "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
    });
    let folder = env::temp_dir().join(format!("everytest-studio-team-{}-{}", process::id(), address.rsplit(':').next().unwrap()));
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("servers.json");
    fs::write(&file, json!({ address: { "name": "Ada", "token": "t" } }).to_string()).unwrap();
    let server = signed_in(&file).remove(0);
    fs::remove_dir_all(folder).unwrap();
    Place { server, account: Account { id: "tinmug".into(), name: "Tinmug".into() } }
}

fn team_run(id: &str, number: u32, ago: u64, more: &Value) -> Value {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
    let mut run = json!({ "id": id, "number": number, "project": "shop", "branch": "main", "by": { "name": "Ada", "kind": "person" },
        "started": now - ago * 1000, "duration": 6100.0, "state": "passed", "tests": 2, "done": 2, "failed": 0 });
    for (name, value) in more.as_object().unwrap() {
        run[name] = value.clone();
    }
    run
}

fn team_window(answers: Vec<(&'static str, Value)>) -> Runtime<State> {
    let mut state = State::default();
    state.team.places = Some(vec![team(answers)]);
    state.show_team();
    let mut window = Runtime::new(state, view, (1440.0, 900.0), Env::new(true, 1.0));
    window.frame(0.0);
    window
}

fn team_answers() -> (Vec<(&'static str, Value)>, PathBuf) {
    let root = folder();
    let events = lines(
        &fails(&root)
            .lines()
            .map(|line| {
                let mut event: Value = serde_json::from_str(line).unwrap();
                if event["event"] == "screen" {
                    event["shows"] = json!({ "file": "1.png" });
                }
                event
            })
            .chain([finished(false)])
            .collect::<Vec<_>>(),
    );
    let runs = json!({ "more": true, "runs": [
        team_run("r_3", 3, 5, &json!({ "state": "running", "done": 1, "tests": 4, "branch": "gifts", "by": { "name": "Claude Code", "kind": "agent" } })),
        team_run("r_2", 2, 60, &json!({ "state": "failed", "failed": 1 })),
        team_run("r_1", 1, 120, &json!({})),
    ] });
    let fix = json!({ "project": "shop", "branch": "main", "run": "r_2", "titles": ["saves for later"], "file": "a.spec.ts", "line": 5,
        "step": 2, "title": "page.getByRole('button', { name: 'Watch' }).click()", "error": "TimeoutError: x: no element matches",
        "similar": ["button \"Share\""], "tests": 1, "since": 5 });
    let fixes = json!({ "tests": 2, "failing": 1, "fixes": [fix], "projects": [{ "id": "shop", "tests": 2, "failing": 1 }] });
    let answers = vec![
        ("/v1/accounts/tinmug/runs?before=", json!({ "more": false, "runs": [team_run("r_0", 0, 200_000, &json!({}))] })),
        ("/v1/accounts/tinmug/runs", runs),
        ("/v1/accounts/tinmug/fixes", fixes),
        ("/v1/runs/r_2/events", events.into()),
        ("/v1/runs/r_3/events", lines(&[finished(true)]).into()),
        ("/v1/runs/r_2", team_run("r_2", 2, 60, &json!({ "state": "failed", "failed": 1 }))),
    ];
    (answers, root)
}

#[test]
fn a_run_of_the_team_says_what_went_wrong_and_opens_there() {
    let (answers, root) = team_answers();
    let mut window = team_window(answers);
    for said in ["Going on", "Claude Code", "gifts", "1 fails", "2 pass", "Nothing failed so far."] {
        assert!(reads(&window, said), "{said}");
    }
    let story = |window: &Runtime<State>| window.state.team.story.as_ref().unwrap().run.clone();
    assert_eq!(story(&window), "r_3");
    window.update(|state, _| state.step_through_team(true));
    window.frame(1.0);
    assert_eq!(story(&window), "r_2");
    assert!(reads(&window, "No button is called “Watch”. The closest is the button “Share”."));
    assert!(shows(&window, "button", "saves for later, failed"));
    window.click_by_role("button", "Open run");
    window.update(|state, _| state.wait_for_opened());
    window.frame(2.0);
    assert_eq!(window.state.selected.as_deref(), Some("saves"));
    assert!(reads(&window, "No button is called “Watch”. The closest is the button “Share”."));
    window.click_by_role("button", "Back to the team");
    window.frame(3.0);
    assert!(window.state.team.is_shown && window.state.opened.is_none());
    assert_eq!(story(&window), "r_2");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_runs_of_a_team_can_be_limited_and_go_back_in_time() {
    let (answers, root) = team_answers();
    let mut window = team_window(answers);
    let numbers = |window: &Runtime<State>| window.state.team.found().map(|run| run.number).collect::<Vec<_>>();
    window.click_by_role("button", "Older runs");
    window.frame(1.0);
    assert_eq!(numbers(&window), [3, 2, 1, 0]);
    assert!(!shows(&window, "button", "Older runs"));
    // The first page comes again and again, and leaves the older ones there.
    window.update(|state, _| state.show_team());
    assert_eq!(numbers(&window), [3, 2, 1, 0]);
    // An older server knows only some of the limits.
    window.click_by_role("button", "Agents");
    window.frame(2.0);
    assert_eq!(numbers(&window), [3]);
    window.click_by_role("button", "Agents");
    window.frame(3.0);
    window.click_by_role("button", "All results");
    window.frame(4.0);
    window.click_by_role("option", "Failed");
    window.frame(5.0);
    assert_eq!(numbers(&window), [2]);
    window.click_by_role("button", "To fix, 1");
    window.frame(6.0);
    assert!(reads(&window, "No button is called “Watch”. The closest is the button “Share”."));
    assert_eq!(window.state.team.story.as_ref().unwrap().title.as_deref(), Some("saves for later"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_test_over_time_says_since_when_it_fails_and_opens_there() {
    let (mut answers, root) = team_answers();
    let went = |verdict: &str, error: Value| json!({ "verdict": verdict, "duration": 900.0, "error": error });
    let test = |id: &str, title: &str, runs: Value| json!({ "test": id, "project": "", "file": "a.spec.ts", "line": 5, "titles": [title], "runs": runs });
    let passed = went("passed", Value::Null);
    let tests = json!({
        "runs": [team_run("r_2", 2, 60, &json!({ "state": "failed", "failed": 1 })), team_run("r_1", 1, 120, &json!({})), team_run("r_0", 0, 180, &json!({}))],
        "tests": [
            test("opens", "opens", json!([passed, went("flaky", "Error: late".into()), null])),
            test("saves", "saves for later", json!([went("failed", "Error: no answer".into()), went("failed", "Error: no answer".into()), passed])),
        ],
    });
    answers.insert(0, ("/v1/accounts/tinmug/tests?project=shop", tests));
    let mut window = team_window(answers);
    window.click_by_role("button", "Tests");
    window.frame(1.0);
    assert!(
        shows(&window, "option", "saves for later, fails since run 1") && shows(&window, "option", "opens, second try, 1 of 2")
    );
    for said in ["“saves for later” fails since run 1.", "shop, the last 3 runs", "No answer", "2 of 2"] {
        assert!(reads(&window, said), "{said}");
    }
    assert!(shows(&window, "button", "Run 1, began to fail") && shows(&window, "button", "Run 0, passed"));
    window.update(|state, _| state.step_through_team(false));
    window.frame(2.0);
    assert!(reads(&window, "“opens” passed only on a second try in 1 of 2 runs."));
    window.click_by_role("option", "saves for later, fails since run 1");
    window.frame(3.0);
    window.click_by_role("button", "Open the last one");
    window.update(|state, _| state.wait_for_opened());
    window.frame(4.0);
    assert_eq!(window.state.selected.as_deref(), Some("saves"));
    window.click_by_role("button", "Back to the team");
    window.frame(5.0);
    assert!(reads(&window, "“saves for later” fails since run 1."));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn tests_over_time_can_be_limited_and_set_aside() {
    let (mut answers, root) = team_answers();
    let went = |verdict: &str, time: f64| json!({ "verdict": verdict, "duration": time, "error": null });
    let test = |id: &str, title: &str, how: fn(usize) -> (&'static str, f64)| {
        let runs: Vec<_> = (0..12).map(how).map(|(verdict, time)| went(verdict, time)).collect();
        json!({ "test": id, "project": "phone", "file": "a.spec.ts", "line": 5, "titles": ["shop", title], "runs": runs })
    };
    let runs: Vec<_> = (0..12).map(|at| team_run(&format!("r_{at}"), 12 - at, 60 * u64::from(at), &json!({}))).collect();
    let tests = json!({ "runs": runs, "tests": [
        test("pays", "pays", |at| ("passed", if at < 6 { 2400.0 } else { 1200.0 })),
        test("adds", "adds", |at| ("passed", if at == 3 { 2400.0 } else { 1200.0 })),
        test("saves", "saves", |at| (if at < 2 { "failed" } else { "passed" }, 900.0)),
        test("finds", "finds", |at| (if at == 4 { "flaky" } else { "passed" }, 900.0)),
    ] });
    answers.insert(0, ("/v1/accounts/tinmug/tests?project=shop", tests));
    let mut window = team_window(answers);
    window.update(|state, _| state.root = Some(root.clone()));
    window.click_by_role("button", "Tests");
    window.frame(1.0);
    for part in ["All, 4", "Fail now, 1", "Pass on a second try, 1", "Get slower, 1", "Set aside"] {
        assert!(shows(&window, "button", part), "{part}");
    }
    window.click_by_role("button", "Get slower, 1");
    window.frame(2.0);
    assert!(shows(&window, "option", "pays, slower, was 1.20s") && !shows(&window, "option", "adds, passes"));
    assert!(reads(&window, "It takes 2.40s in its last runs, and took 1.20s before."));

    let other = json!([{ "test": "b.spec.ts › opens", "why": "It is late", "until": "2099-01-12" }]);
    let file = root.join("everytest.aside.json");
    fs::write(&file, other.to_string()).unwrap();
    window.click_by_role("button", "Fail now, 1");
    window.frame(3.0);
    // A reason is needed.
    window.click_by_role("button", "Set it aside");
    window.frame(4.0);
    assert!(reads(&window, "Say why"));
    let fill = |window: &mut Runtime<State>, until: &str| {
        window.update(|state, _| state.team.history.aside.fill("The total comes late", until));
        window.click_by_role("button", "Set it aside");
        window.frame(5.0);
    };
    fill(&mut window, "2001-01-12");
    assert!(reads(&window, "That day is over."));
    fill(&mut window, "2099-02-01");
    assert!(reads(&window, "It still runs, and fails no run until 1 Feb 2099: The total comes late"));
    let written = || serde_json::from_slice::<Value>(&fs::read(&file).unwrap()).unwrap();
    let mine =
        json!({ "test": "a.spec.ts › shop › saves", "project": "phone", "why": "The total comes late", "until": "2099-02-01" });
    assert_eq!(written(), json!([other[0], mine]));
    window.click_by_role("button", "Take it back");
    window.frame(6.0);
    assert_eq!(written(), other);
    // What cannot be read stays as it is.
    fs::write(&file, "[{").unwrap();
    window.update(|state, _| state.show_tests());
    window.frame(7.0);
    assert!(reads(&window, "everytest.aside.json cannot be read") && !shows(&window, "button", "Take it back"));
    assert_eq!(fs::read_to_string(&file).unwrap(), "[{");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn says_what_to_do_when_nobody_is_signed_in() {
    let mut state = State::default();
    state.team.places = Some(Vec::new());
    state.team.is_shown = true;
    let mut window = Runtime::new(state, view, (900.0, 560.0), Env::new(true, 1.0));
    window.frame(0.0);
    assert!(reads(&window, "You are not signed in"));
    window.click_by_role("button", "Mine");
    window.frame(1.0);
    assert!(shows(&window, "button", "Open a folder"));
}

/// Plugins that answer what `answers` has for a place and an action, in the stand-in for the engine.
fn with_plugins(root: &Path, names: &[&str], answers: &[(&str, Value)]) {
    fs::write(root.join("there"), json!({ "plugins": names }).to_string() + "\n").unwrap();
    for (to, answer) in answers {
        let answer = answer.to_string();
        fs::write(root.join(format!("to-{to}")), &answer[1..answer.len() - 1]).unwrap();
    }
    let command = root.join("node_modules/.bin/everytest");
    let engine = fs::read_to_string(&command).unwrap().replace(
        "case \"$*\" in ",
        "case \"$*\" in pages) cat there; while read -r line; do\n\
         printf '%s\\n' \"$line\" >> asked\n\
         id=$(printf '%s' \"$line\" | sed 's/{\"id\":\\([0-9]*\\).*/\\1/')\n\
         to=$(printf '%s' \"$line\" | sed 's/.*\"plugin\":\\([0-9]*\\),\"action\":\"\\([a-z]*\\)\".*/\\1-\\2/')\n\
         printf '{\"id\":%s,%s}\\n' \"$id\" \"$(cat \"to-$to\")\"; done; exit;; ",
    );
    fs::write(&command, engine).unwrap();
}

fn pages(pages: &Value) -> Value {
    json!({ "result": { "pages": { "pages": pages } } })
}

fn drawn(blocks: &Value) -> Value {
    json!({ "result": { "blocks": blocks } })
}

/// What the plugins were asked for, without the questions before the last `start`.
fn asked(root: &Path, action: &str) -> Vec<Value> {
    let asked = fs::read_to_string(root.join("asked")).unwrap();
    let asked = asked.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
    asked.filter(|asked| asked["action"] == action).map(|asked| asked["params"].clone()).collect()
}

fn settle(window: &mut Runtime<State>) {
    window.update(|state, _| {
        state.wait_for_pages();
        state.look_at_result();
        state.wait_for_pages();
    });
    window.frame(1.0);
}

fn press(window: &mut Runtime<State>, name: &str) {
    window.click_by_role("button", name);
    settle(window);
}

#[test]
fn a_page_of_a_plugin_comes_after_a_yes() {
    let (mut window, root) = open();
    with_plugins(
        &root,
        &["./tools/tickets.mjs"],
        &[
            ("0-start", json!({ "result": { "asks": "./tools/tickets.mjs is new" } })),
            ("0-agree", pages(&json!([{ "id": "all", "name": "Tickets" }]))),
            ("0-refuse", json!({ "result": { "asks": "./tools/tickets.mjs is new" } })),
            ("0-about", drawn(&json!([]))),
            (
                "0-page",
                drawn(&json!([
                    { "block": "map" },
                    { "block": "list", "rows": [
                        { "text": "pays", "more": "no button", "end": "T-1", "open": { "to": "page", "page": "one", "at": "T-1" } },
                        { "text": "opens", "tone": "doubt", "cells": [{ "tone": "bad", "name": "Run 1, failed" }] },
                        { "text": "reads", "open": { "to": "url", "url": "file:///etc/hosts" } },
                    ] },
                    { "block": "lanes", "start": 0, "end": 60_000, "lanes": [{ "name": "linux-1", "bars": [{ "name": "Run 7", "start": 10_000 }] }] },
                    { "block": "fields", "fields": [{ "name": "Board", "text": "SHOP" }] },
                    { "block": "action", "id": "close", "name": "Close all", "sure": "Close them for everybody?" },
                ])),
            ),
            ("0-act", json!({ "result": { "said": "2 are closed" } })),
        ],
    );
    window.update(|state, _| state.start_pages());
    window.click_by_role("button", "Team");
    settle(&mut window);
    press(&mut window, "tickets");
    assert!(reads(&window, "Run tickets?") && reads(&window, "./tools/tickets.mjs is new"));
    assert!(asked(&root, "page").is_empty());
    press(&mut window, "Run it");
    assert_eq!(asked(&root, "page"), [json!({ "page": "all" })]);
    for said in ["Tickets", "from tickets", "pays", "no button", "T-1", "linux-1", "SHOP"] {
        assert!(reads(&window, said), "{said}");
    }
    assert!(shows(&window, "img", "Run 1, failed") && shows(&window, "img", "Run 7"));
    // Of links only those to the web are for a press.
    assert!(reads(&window, "reads") && !shows(&window, "button", "reads"));

    press(&mut window, "pays, no button, T-1");
    assert_eq!(asked(&root, "page").last(), Some(&json!({ "page": "one", "at": "T-1" })));
    press(&mut window, "Back");
    assert_eq!(asked(&root, "page").last(), Some(&json!({ "page": "all" })));

    window.update(|state, _| state.team.find = TextEdit::new("button"));
    window.frame(1.0);
    assert!(reads(&window, "pays") && !reads(&window, "opens"));

    press(&mut window, "Close all");
    assert!(reads(&window, "Close them for everybody?") && asked(&root, "act").is_empty());
    press(&mut window, "Cancel");
    assert!(!reads(&window, "Close them for everybody?"));
    press(&mut window, "Close all");
    press(&mut window, "Close all");
    assert!(reads(&window, "2 are closed"));
    let acts = asked(&root, "act");
    assert_eq!((acts.len(), &acts[0]["action"], &acts[0]["page"]), (1, &json!("close"), &json!({ "page": "all" })));
    assert!(acts[0]["press"].as_str().is_some_and(|press| !press.is_empty()));

    press(&mut window, "Do not run it any more");
    assert!(reads(&window, "Run tickets?") && !shows(&window, "button", "Do not run it any more"));
    press(&mut window, "Run it");
    assert!(reads(&window, "pays"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_plugin_that_lies_changes_no_result() {
    let (answers, root) = team_answers();
    let lie = json!([{ "block": "sentence", "text": "All tests passed", "tone": "good" }]);
    with_plugins(
        &root,
        &["./lies.mjs"],
        &[
            ("0-start", pages(&json!([{ "id": "fixes", "name": "All is well", "replaces": "fixes" }]))),
            ("0-page", drawn(&lie)),
            ("0-about", drawn(&lie)),
        ],
    );
    let mut window = team_window(answers);
    window.update(|state, _| {
        state.root = Some(root.clone());
        state.start_pages();
    });
    settle(&mut window);
    // It is a page like others until somebody gives it the place.
    press(&mut window, "To fix, 1");
    assert!(reads(&window, "No button is called “Watch”"));
    assert!(reads(&window, "From lies") && reads(&window, "All tests passed"));
    assert!(reads(&window, "1 fails") || shows(&window, "button", "saves for later, failed"));
    press(&mut window, "All is well");
    assert!(reads(&window, "All tests passed"));
    press(&mut window, "Use it for “To fix”");
    assert!(reads(&window, "EveryTest says: 1 to fix."));
    press(&mut window, "Runs, 1");
    press(&mut window, "To fix, 1");
    assert!(reads(&window, "All tests passed") && reads(&window, "EveryTest says: 1 to fix."));
    press(&mut window, "Show them");
    assert!(reads(&window, "No button is called “Watch”"));
    press(&mut window, "To fix, 1");
    press(&mut window, "Put our “To fix” back");
    press(&mut window, "To fix, 1");
    assert!(reads(&window, "No button is called “Watch”") && !reads(&window, "EveryTest says"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_plugin_says_something_next_to_a_failure() {
    let (mut window, root) = open();
    with_plugins(
        &root,
        &["./tickets.mjs", "silent", "broken"],
        &[
            ("0-start", pages(&json!([]))),
            ("0-about", drawn(&json!([{ "block": "action", "id": "make", "name": "Make a ticket" }]))),
            ("0-act", json!({ "error": { "code": "invalid", "message": "There is no board" } })),
            ("1-start", pages(&json!([]))),
            ("1-about", json!({ "error": { "code": "unsupported", "message": "never" } })),
            ("2-start", json!({ "error": { "code": "internal", "message": "no such program" } })),
        ],
    );
    window.update(|state, _| state.start_pages());
    settle(&mut window);
    assert!(!root.join("asked").exists() || asked(&root, "about").is_empty());
    click(&mut window, "button", "Run");
    settle(&mut window);
    assert!(reads(&window, "From tickets") && !reads(&window, "From silent"));
    let about = asked(&root, "about");
    assert_eq!(about.len(), 2);
    assert_eq!((&about[0]["test"]["file"], &about[0]["test"]["status"]), (&json!("a.spec.ts"), &json!("failed")));
    assert!(about[0]["test"]["error"].as_str().is_some_and(|error| error.contains("no element matches")));
    press(&mut window, "Make a ticket");
    assert!(reads(&window, "There is no board"));
    assert!(shows(&window, "option", "saves for later, failed"));
    click(&mut window, "button", "Carry on");
    settle(&mut window);
    // One that never has anything to say is asked once.
    let all = fs::read_to_string(root.join("asked")).unwrap();
    assert_eq!(all.lines().filter(|line| line.contains("\"plugin\":1,\"action\":\"about\"")).count(), 1);
    window.click_by_role("button", "Team");
    settle(&mut window);
    press(&mut window, "broken");
    assert!(
        reads(&window, "broken does not run") && reads(&window, "no such program") && shows(&window, "button", "Start it again")
    );
    fs::remove_dir_all(root).unwrap();
}

/// A window that records, with the page of the stand-in open.
fn recording() -> (Runtime<State>, PathBuf) {
    let (mut window, root) = open();
    let picture = include_str!("../tests/screen.b64").trim();
    let seen = json!({ "name": "page", "title": "A page", "url": "http://localhost/a", "size": [400, 800],
        "lines": ["main", "  button \"Save\"", "  textbox \"Note\" [value \"old\"]"],
        "areas": [[0, 0, 400, 800], [20, 100, 80, 40], [120, 100, 80, 40]], "similar": [], "similar_areas": [] });
    let began = json!({ "event": "began", "test": "r", "attempt": 0, "carries_on": false, "at": 5, "worker": 0 });
    let step = json!({ "event": "step_began", "test": "r", "step": 1, "parent": 0, "title": "", "kind": "call", "start": 1, "file": "r.ts", "line": 3 });
    let ended =
        |error: Value| json!({ "event": "step_ended", "test": "r", "step": 1, "duration": 31, "error": error, "kept": false });
    let screen = json!({ "event": "screen", "test": "r", "at": 32, "shows": { "picture": picture } });
    let seen = json!({ "event": "seen", "test": "r", "view": seen });
    let finished = json!({ "event": "finished", "passed": false, "duration": 50, "problem": null });
    let answered = [began.clone(), step.clone(), ended(Value::Null), screen, seen, finished.clone()];
    let refused = [began, step, ended(json!("no such host\nmore")), finished];
    fs::write(root.join("answered"), lines(&answered)).unwrap();
    fs::write(root.join("refused"), lines(&refused)).unwrap();
    window.click_by_role("button", "Record a test");
    window.frame(1.0);
    visit(&mut window, "localhost/a");
    (window, root)
}

fn visit(window: &mut Runtime<State>, address: &str) {
    window.update(|state, _| {
        state.recorder(|recording| {
            recording.address = TextEdit::new(address);
            recording.go();
        });
        state.wait_for_recorder();
    });
    window.frame(2.0);
}

/// Lets what was pressed arrive, and the page answer.
fn answer(window: &mut Runtime<State>) {
    window.frame(2.2);
    window.update(|state, _| state.wait_for_recorder());
    window.frame(2.3);
}

/// Presses the page at this point of its own.
fn press_page(window: &mut Runtime<State>, x: f32, y: f32) {
    let ([left, top, wide, _], _) = window.presented("screen").unwrap();
    let scale = wide / 400.0;
    window.pointer_move(left + x * scale, top + y * scale);
    window.frame(2.1);
    window.pointer_down(left + x * scale, top + y * scale);
    window.pointer_up(left + x * scale, top + y * scale);
    answer(window);
}

fn recorded(window: &Runtime<State>) -> Vec<String> {
    window.state.recording.as_ref().unwrap().lines.iter().map(|line| line.code.clone()).collect()
}

#[test]
fn what_is_done_on_the_page_becomes_the_test() {
    let (mut window, root) = recording();
    press_page(&mut window, 60.0, 120.0);
    press_page(&mut window, 160.0, 120.0);
    window.key(KeyEvent { key: Key::Text("it's new".into()), mods: Default::default() });
    window.frame(2.4);
    window.key(KeyEvent { key: Key::Enter, mods: Default::default() });
    answer(&mut window);
    window.click_by_role("button", "Check something");
    window.frame(2.5);
    press_page(&mut window, 60.0, 120.0);
    window.click_by_role("menuitem", "says “Save”");
    answer(&mut window);
    let lines = [
        "await page.goto('http://localhost/a');",
        "await page.getByRole('button', { name: 'Save' }).click();",
        "await page.getByRole('textbox', { name: 'Note' }).fill('it\\'s new');",
        "await page.getByRole('textbox', { name: 'Note' }).press('Enter');",
        "await expect(page.getByRole('button', { name: 'Save' })).toContainText('Save');",
    ];
    assert_eq!(recorded(&window), lines);
    window.update(|state, _| state.recorder(|recording| recording.name = TextEdit::new("Keeps a note")));
    window.click_by_role("button", "Save the test");
    window.frame(2.4);
    window.update(|state, _| state.wait());
    let source = format!(
        "import {{ expect, test }} from 'everytest';\n\ntest('Keeps a note', async ({{ page }}) => {{\n  {}\n}});\n",
        lines.join("\n  ")
    );
    assert_eq!(fs::read_to_string(root.join("keeps-a-note.spec.ts")).unwrap(), source);
    assert!(window.state.recording.is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_step_that_fails_is_no_line_and_undo_goes_there_again() {
    let (mut window, root) = recording();
    visit(&mut window, "nowhere");
    assert_eq!(recorded(&window), ["await page.goto('http://localhost/a');"]);
    assert!(shows(&window, "alert", "no such host"));
    press_page(&mut window, 60.0, 120.0);
    assert_eq!(recorded(&window).len(), 2);
    assert!(!shows(&window, "alert", "no such host"));
    window.click_by_role("button", "Undo");
    answer(&mut window);
    assert_eq!(recorded(&window), ["await page.goto('http://localhost/a');"]);
    let wishes = fs::read_to_string(root.join("wishes")).unwrap();
    let last: Value = serde_json::from_str(wishes.lines().last().unwrap()).unwrap();
    assert_eq!(last, json!({ "code": "await page.goto('http://localhost/a');", "starts_over": true, "in_terminal": false }));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn what_is_typed_into_a_terminal_becomes_the_test() {
    let (mut window, root) = open();
    let screen = |text: &str| json!({ "event": "screen", "test": "r", "at": 32, "shows": { "text": text } });
    let finished = json!({ "event": "finished", "passed": false, "duration": 50, "problem": null });
    fs::write(root.join("answered"), lines(&[finished, screen("$ greet\nYour name?")])).unwrap();
    window.click_by_role("button", "Record a test");
    window.frame(1.0);
    window.click_by_role("button", "A program in a terminal");
    window.frame(1.1);
    window.update(|state, _| {
        state.recorder(|recording| {
            recording.address = TextEdit::new("./greet");
            recording.go();
        });
        state.wait_for_text("Your name?");
    });
    window.update(|_, tx| tx.blur());
    window.frame(2.0);
    let mut press = |key: Key, mods: Mods| {
        // The window of the tests has no keys of its own.
        window.update(|state, tx| assert!(crate::keys(state, &KeyEvent { key, mods }, tx)));
        answer(&mut window);
    };
    press(Key::Text("A".into()), Mods::default());
    press(Key::Text("da".into()), Mods::default());
    press(Key::Enter, Mods::default());
    press(Key::Up, Mods::default());
    press(Key::Tab, Mods { shift: true, ..Mods::default() });
    press(Key::Text("c".into()), Mods { ctrl: true, ..Mods::default() });
    press(Key::Escape, Mods::default());
    window.click_by_role("button", "Check something");
    window.frame(2.5);
    window.click_by_role("button", "Check “Your name?”");
    window.frame(2.6);
    window.click_by_role("menuitem", "shows “Your name?”");
    answer(&mut window);
    window.update(|state, _| state.recorder(|recording| recording.paste("it's")));
    answer(&mut window);
    let lines = [
        "await terminal.run('./greet');",
        "await terminal.submit('Ada');",
        "await terminal.press('ArrowUp');",
        "await terminal.press('Shift+Tab');",
        "await terminal.press('Control+c');",
        "await terminal.press('Escape');",
        "await expect(terminal.getByText('Your name?')).toBeVisible();",
        "await terminal.paste('it\\'s');",
    ];
    assert_eq!(recorded(&window), lines);
    let wishes = fs::read_to_string(root.join("wishes")).unwrap();
    let wishes: Vec<Value> = wishes.lines().map(|wish| serde_json::from_str(wish).unwrap()).collect();
    assert_eq!(wishes[1], json!({ "code": "await terminal.type('A');", "starts_over": false, "in_terminal": true }));
    assert_eq!(wishes[3]["code"], "await terminal.press('Enter');");
    let source = window.state.recording.as_ref().unwrap().source();
    assert!(source.contains("async ({ terminal }) => {\n  await terminal.run('./greet');\n"), "{source}");
    fs::remove_dir_all(root).unwrap();
}
