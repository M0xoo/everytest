//! Presses in the window, with a stand-in for the engine that tells what it is told to.

use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

use rune::{Env, Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use crate::{
    keys,
    model::Status,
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
    let lines = |events: &[Value]| events.iter().map(|event| format!("{event}\n")).collect::<String>();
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
