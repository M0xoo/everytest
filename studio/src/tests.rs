//! Presses in the window, with a stand-in for the engine that tells what it is told to.

use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_protocol::event::{EVENTS, PICTURES, RUNS, SOURCES};
use rune::{Env, Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use crate::{
    keys,
    model::Status,
    past::Past,
    state::{Goal, State},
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
    assert!(window.state.shows_code && window.find("code-failure").is_some());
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
    fs::read_to_string(root.join("fails")).unwrap()
        + "\n"
        + r#"{"event":"finished","passed":false,"duration":4100,"problem":null}"#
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
    let lock = fs::File::open(running.join(EVENTS)).unwrap();
    lock.lock().unwrap();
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
        |problem: &str| format!("{passes}\n{{\"event\":\"finished\",\"passed\":false,\"duration\":9,\"problem\":{problem}}}");
    keep(&root, 1, &finished("null"), &json!({}));
    keep(&root, 2, &finished("\"the server did not stop\""), &json!({}));
    list_runs(&mut window);
    let of = |more: &str| ("The run failed".to_owned(), more.to_owned());
    assert_eq!(says(&window), [of("1 passed"), of("the server did not stop")]);
    assert!(window.state.runs.iter().flatten().all(Past::has_failed));
    fs::remove_dir_all(root).unwrap();
}
