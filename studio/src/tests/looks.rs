//! Looks at the window as it is drawn, with texts that are hard to fit, and finds what a person would call broken.

use std::{array, collections::BTreeSet, fs, iter::successors};

use jiff::{civil::DateTime, tz::TimeZone};
use rune::{
    ChromeInsets, Color, Cx, El, Env, Runtime,
    color::{srgb_decode, srgb_encode},
    el, row, text,
};
use serde_json::{Value, json};

use super::{
    NOW, began, click, drawn, ended, finished, keep, lines, list_runs, open, pages, press, settle, step, step_ended,
    team_answers, team_run, team_window, with_plugins,
};
use crate::state::{Panel, State};

const SIZES: [(f32, f32); 3] = [(900.0, 560.0), (1440.0, 900.0), (2560.0, 1300.0)];

const WORDS: [&str; 6] = [
    "AveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAveryAvery",
    "keeps the delivery note for the driver when somebody pays with a saved card, changes the address and comes back a day later",
    "يحتفظ بملاحظة التسليم للسائق عندما يدفع شخص ما ببطاقة محفوظة ثم يغير العنوان",
    "保存されたカードで支払った後に住所を変更しても配達員へのメモが残っていることを確認する",
    "Rechtsschutzversicherungsgesellschaftsangestelltenbetriebsratsvorsitzender",
    "👩‍👩‍👧‍👦🛒🚚👩‍👩‍👧‍👦🛒🚚👩‍👩‍👧‍👦🛒🚚👩‍👩‍👧‍👦🛒🚚👩‍👩‍👧‍👦🛒🚚",
];

/// The same fault in every row of a list is one fault.
fn faults<S>(window: &Runtime<S>) -> BTreeSet<String> {
    let elements = window.elements();
    let up = |at: usize| successors(Some(at), |&at| elements[at].parent);
    let place = |at: usize| {
        let keys: Vec<_> = up(at).filter_map(|at| elements[at].key.as_deref()).take(2).collect();
        keys.join(" in ").replace(|one: char| one.is_ascii_digit(), "")
    };
    let texts: Vec<_> = elements
        .iter()
        .enumerate()
        .filter(|(_, one)| !one.exiting && one.opacity > 0.05 && one.visible[2] > 1.0 && one.visible[3] > 1.0)
        .filter_map(|(at, one)| Some((at, one, one.text.as_deref().filter(|text| !text.trim().is_empty())?)))
        .collect();
    let mut faults = BTreeSet::new();
    for &(at, one, text) in &texts {
        let short: String = text.chars().take(40).collect();
        // The hint can say it in other words, but not leave out how it ends.
        let end: String =
            text.trim_end_matches(['”', ')', '\'']).chars().rev().take(12).collect::<Vec<_>>().into_iter().rev().collect();
        if one.text_cut && !up(at).any(|at| elements[at].help.as_ref().is_some_and(|help| help.contains(&end))) {
            faults.insert(format!("cut off: {} “{short}”, and nothing says the rest", place(at)));
        }
        // No hint helps where hardly a letter is left.
        if one.text_cut && one.rect[2] < 16.0 {
            faults.insert(format!("cut to nothing: {} “{short}” has {:.0} left", place(at), one.rect[2]));
        }
        let wide = if one.text_cut { one.rect[2] } else { one.text_size.map_or(one.rect[2], |size| size[0].max(one.rect[2])) };
        for holder in up(at).skip(1).map(|at| &elements[at]) {
            if holder.scroll_axes[0] {
                break;
            }
            let past = (one.rect[0] + wide - holder.rect[0] - holder.rect[2]).max(holder.rect[0] - one.rect[0]);
            if past > 2.0 {
                faults.insert(format!("sticks out: {} “{short}” goes {past:.0} past what holds it", place(at)));
                break;
            }
        }
    }
    let raised = |at: usize| up(at).find(|&at| elements[at].raised);
    for (nth, &(at, one, text)) in texts.iter().enumerate() {
        for &(other_at, other, other_text) in &texts[nth + 1..] {
            let across =
                (one.visible[0] + one.visible[2]).min(other.visible[0] + other.visible[2]) - one.visible[0].max(other.visible[0]);
            let down =
                (one.visible[1] + one.visible[3]).min(other.visible[1] + other.visible[3]) - one.visible[1].max(other.visible[1]);
            // A line is higher than its letters.
            if across > 3.0 && down > one.visible[3].min(other.visible[3]) * 0.4 && raised(at) == raised(other_at) {
                let [text, other_text] = [text, other_text].map(|text| text.chars().take(40).collect::<String>());
                faults.insert(format!("on top of each other: {} “{text}” and {} “{other_text}”", place(at), place(other_at)));
            }
        }
    }
    for &(at, one, text) in &texts {
        let Some(ink) = one.text_color.filter(|_| !one.disabled) else { continue };
        // Colours are laid over each other as they are written, not as light adds up.
        let on = |below: [f32; 3], color: Color, alpha: f32| {
            let color = [color.r, color.g, color.b].map(srgb_encode);
            array::from_fn(|at| color[at] * alpha + below[at] * (1.0 - alpha))
        };
        let light = |[r, g, b]: [f32; 3]| 0.2126 * srgb_decode(r) + 0.7152 * srgb_decode(g) + 0.0722 * srgb_decode(b);
        let fills: Vec<_> = up(at).filter_map(|at| elements[at].effective_fill).collect();
        let paper = fills.into_iter().rev().fold([1.0; 3], |below, fill| on(below, fill, fill.a));
        let [ink, paper] = [on(paper, ink, ink.a * one.opacity), paper].map(light);
        let contrast = (ink.max(paper) + 0.05) / (ink.min(paper) + 0.05);
        if contrast < 4.5 && text.chars().any(char::is_alphanumeric) {
            let short: String = text.chars().take(40).collect();
            faults.insert(format!("too little contrast: {} “{short}” has {contrast:.2}, and needs 4.5", place(at)));
        }
    }
    faults
}

/// The hour and the day say different words on different days: here it is always the same Thursday.
fn set_clock() {
    let now: DateTime = "2026-09-24T23:08".parse().unwrap();
    NOW.set(Some(now.to_zoned_datetime(TimeZone::system()).unwrap()));
}

/// Days and hours as they are said on that Thursday, the widest among them.
const TIMES: [&str; 5] = ["2026-09-24T20:08", "2026-09-24T11:11", "2026-09-23T20:08", "2026-09-16T20:08", "2020-09-28T20:08"];

/// The faults in each size, light and dark.
fn everywhere(window: &mut Runtime<State>, state: &str) -> Vec<String> {
    let mut all = Vec::new();
    for size in SIZES {
        for dark in [false, true] {
            window.set_viewport(size, 1.0);
            window.set_system_dark(dark);
            window.frame(1.0);
            window.frame(1.0);
            let theme = if dark { "dark" } else { "light" };
            all.extend(faults(window).into_iter().map(|fault| format!("{state}, {}, {theme}: {fault}", size.0)));
        }
    }
    all
}

/// A window with an earlier run in it, in which everything is called `words`.
fn hard(words: &str) -> Runtime<State> {
    set_clock();
    let (mut window, root) = open();
    let list = fs::read_to_string(root.join("list")).unwrap().replace("saves for later", words);
    let title = format!("page.getByRole('button', {{ name: '{words}' }}).click()");
    let error = format!("TimeoutError: {title}: no element matches\n\n{words}\n{words}");
    let events = [
        began("saves", 0),
        step("saves", 1, &format!("page.goto('/{words}')")),
        step_ended("saves", 1, None),
        step("saves", 2, &title),
        step_ended("saves", 2, Some(&error)),
        json!({ "event": "printed", "text": format!("{words}\n{words}\n"), "is_error": false }),
        ended("saves", "failed", true, &[&error]),
        began("opens", 0),
        ended("opens", "passed", false, &[]),
        finished(false),
    ];
    for ago in 1..4 {
        keep(&root, ago, &(list.clone() + &lines(&events)), &json!({ "branch": words, "agent": words, "commit": words }));
    }
    list_runs(&mut window);
    window.update(|state, _| {
        let past = state.runs.as_ref().unwrap()[0].clone();
        state.open_run(past);
        state.wait_for_opened();
    });
    window.frame(3.0);
    fs::remove_dir_all(root).unwrap();
    window
}

#[test]
fn the_buttons_of_a_window_lie_on_nothing() {
    use crate::view::{EDGE, TOP};

    const WIDE: f32 = 138.0;
    let below = |window: &mut Runtime<State>| {
        window.set_chrome_insets(ChromeInsets::new(0.0, WIDE, TOP));
        let mut all = Vec::new();
        for size in SIZES {
            window.set_viewport(size, 1.0);
            window.frame(1.0);
            window.frame(1.0);
            let elements = window.elements();
            let on_bar = elements.iter().filter(|one| one.text.is_some() && one.visible[1] < EDGE + TOP);
            let covered = on_bar.filter(|one| one.visible[0] + one.visible[2] > size.0 - WIDE);
            all.extend(covered.map(|one| format!("{}: {:?}", size.0, one.text)));
            all.extend(faults(window).into_iter().map(|fault| format!("{}: {fault}", size.0)));
        }
        all
    };
    let (mut window, root) = open();
    let mut all = below(&mut window);
    click(&mut window, "button", "Record a test");
    all.extend(below(&mut window));
    let (answers, team) = team_answers();
    all.extend(below(&mut team_window(answers)));
    for folder in [root, team] {
        fs::remove_dir_all(folder).unwrap();
    }
    assert!(all.is_empty(), "{}", all.join("\n"));
}

#[test]
fn every_word_fits_in_an_earlier_run() {
    let mut all = Vec::new();
    for words in WORDS {
        let mut window = hard(words);
        all.extend(everywhere(&mut window, "steps"));
        window.update(|state, _| state.panel = Panel::Code);
        all.extend(everywhere(&mut window, "code"));
        window.update(|state, _| state.panel = Panel::Output);
        all.extend(everywhere(&mut window, "output"));
        window.update(|state, _| (state.panel, state.lists_runs) = (Panel::Steps, true));
        all.extend(everywhere(&mut window, "the list of runs"));
        window.update(|state, _| state.lists_runs = false);
        for time in TIMES {
            began_at(&mut window, time);
            all.extend(everywhere(&mut window, time));
        }
    }
    assert!(all.is_empty(), "{}", all.join("\n"));
}

fn began_at(window: &mut Runtime<State>, time: &str) {
    let at = time.parse::<DateTime>().unwrap().to_zoned_datetime(TimeZone::system()).unwrap();
    window.update(|state, _| state.opened.as_mut().unwrap().past.at = at);
}

#[test]
fn the_branch_of_an_earlier_run_can_be_read_or_is_not_there() {
    let mut all = Vec::new();
    // A long title takes the room that a short one leaves.
    for title in ["saves for later", WORDS[4]] {
        let mut window = hard(title);
        for branch in ["main", "new-cart", WORDS[0], WORDS[3]] {
            for (is_of_team, hides_side) in [(false, false), (false, true), (true, false)] {
                window.update(|state, _| {
                    state.hides_side = hides_side;
                    let opened = state.opened.as_mut().unwrap();
                    opened.is_of_team = is_of_team;
                    opened.past.branch = Some(branch.into());
                });
                for time in TIMES {
                    began_at(&mut window, time);
                    let mut is_shown = false;
                    for wide in (900..1500).step_by(50) {
                        window.set_viewport((wide as f32, 560.0), 1.0);
                        window.frame(1.0);
                        window.frame(1.0);
                        let elements = window.elements();
                        let find = |said: &str| {
                            elements
                                .iter()
                                .find(|one| one.rect[1] < 60.0 && one.text.as_deref() == Some(said))
                                .map(|one| (one.rect[2], one.text_cut))
                        };
                        let shown = find(branch);
                        if shown.is_some() != find("on").is_some() {
                            all.push(format!("{wide}, {time}: “on” without a branch"));
                        }
                        if let Some((left, true)) = shown.filter(|(left, _)| *left < 48.0) {
                            all.push(format!("{wide}, {time}: {left:.0} left of the branch {branch:.10}"));
                        }
                        if is_shown && shown.is_none() {
                            all.push(format!("{wide}, {time}: the branch goes where there is more room"));
                        }
                        is_shown |= shown.is_some();
                    }
                    assert!(is_shown, "never a branch at {time}");
                }
            }
        }
    }
    assert!(all.is_empty(), "{}", all.join("\n"));
}

#[test]
fn every_word_fits_in_a_project() {
    let mut nothing = Runtime::new(State::default(), crate::view::view, SIZES[0], Env::new(true, 1.0));
    let mut all = everywhere(&mut nothing, "no project");
    let (mut window, root) = open();
    all.extend(everywhere(&mut window, "before a run"));
    click(&mut window, "option", "saves for later");
    window.update(|state, _| {
        state.start_selected();
        state.wait();
    });
    all.extend(everywhere(&mut window, "after a run"));
    for words in WORDS {
        window.update(|state, _| state.problem = Some(format!("{words}\n{words}")));
        all.extend(everywhere(&mut window, "a problem"));
    }
    fs::remove_dir_all(root).unwrap();
    assert!(all.is_empty(), "{}", all.join("\n"));
}

#[test]
fn every_word_fits_in_the_runs_of_a_team() {
    set_clock();
    let mut all = Vec::new();
    for words in WORDS {
        let (answers, root) = team_answers();
        let harder = |answer: &Value| {
            let said = answer.to_string();
            let said = ["saves for later", "gifts", "Claude Code"].iter().fold(said, |said, easy| said.replace(easy, words));
            serde_json::from_str(&said).unwrap()
        };
        let mut window = team_window(answers.iter().map(|(path, answer)| (*path, harder(answer))).collect());
        all.extend(everywhere(&mut window, "the team"));
        fs::remove_dir_all(root).unwrap();
    }
    assert!(all.is_empty(), "{}", all.join("\n"));
}

#[test]
fn every_word_fits_in_tests_over_time() {
    set_clock();
    let mut all = Vec::new();
    for words in WORDS {
        let (mut answers, root) = team_answers();
        let went = |verdict: &str| json!({ "verdict": verdict, "duration": 900.0, "error": format!("Error: {words}") });
        let runs: Vec<_> = (0..12).map(|at| team_run(&format!("r_{at}"), 12 - at, 60, &json!({ "branch": words }))).collect();
        let tests: Vec<_> = ["failed", "flaky", "passed"]
            .map(|verdict| json!({ "test": verdict, "project": words, "file": format!("{words}.spec.ts"), "line": 5, "titles": [words, words], "runs": vec![went(verdict); 12] }))
            .into();
        answers.insert(0, ("/v1/accounts/tinmug/tests?project=shop", json!({ "runs": runs, "tests": tests })));
        let mut window = team_window(answers);
        window.update(|state, _| state.root = Some(root.clone()));
        window.click_by_role("button", "Tests");
        all.extend(everywhere(&mut window, "tests over time"));
        fs::remove_dir_all(root).unwrap();
    }
    assert!(all.is_empty(), "{}", all.join("\n"));
}

#[test]
fn every_word_fits_in_a_page_of_a_plugin() {
    let mut all = Vec::new();
    for words in WORDS {
        let (mut window, root) = open();
        let blocks = json!([
            { "block": "sentence", "text": words, "tone": "bad" },
            { "block": "list", "title": words, "rows": [
                { "text": words, "more": words, "end": words, "open": { "to": "page", "page": "one" } },
                { "text": words, "tone": "doubt", "cells": [{ "tone": "bad", "name": words }] },
            ] },
            { "block": "strip", "name": words, "cells": [{ "tone": "good", "name": words }] },
            { "block": "lanes", "start": 0, "end": 60_000, "lanes": [{ "name": words, "bars": [{ "name": words, "start": 10_000 }] }] },
            { "block": "fields", "fields": [{ "name": words, "text": words }] },
            { "block": "action", "id": "close", "name": format!("{words}!"), "sure": words },
        ]);
        let plugins = [
            ("0-start", json!({ "result": { "asks": words } })),
            ("0-agree", pages(&json!([{ "id": "all", "name": words }]))),
            ("0-page", drawn(&blocks)),
            ("0-about", drawn(&blocks)),
        ];
        with_plugins(&root, &["./tickets.mjs"], &plugins);
        window.update(|state, _| state.start_pages());
        window.click_by_role("button", "Team");
        settle(&mut window);
        press(&mut window, "tickets");
        all.extend(everywhere(&mut window, "a plugin asks"));
        press(&mut window, "Run it");
        all.extend(everywhere(&mut window, "a page of a plugin"));
        press(&mut window, &format!("{words}!"));
        all.extend(everywhere(&mut window, "a plugin's question"));
        fs::remove_dir_all(root).unwrap();
    }
    assert!(all.is_empty(), "{}", all.join("\n"));
}

/// What `faults` says of a window with only this in it.
fn alone(view: fn(&(), &mut Cx<()>) -> El) -> Vec<String> {
    let mut window = Runtime::new((), view, (400.0, 300.0), Env::new(false, 1.0));
    window.frame(0.0);
    faults(&window).into_iter().map(|fault| fault.split(':').next().unwrap().to_owned()).collect()
}

fn line() -> El {
    text(WORDS[1]).color(Color::srgb(0)).max_lines(1)
}

/// A name that is at least so wide, next to a long one.
fn beside(wide: f32) -> El {
    let name = text("Tinmug").color(Color::srgb(0)).max_lines(1).truncate().help("Tinmug").min_w(wide);
    // What is outermost is as wide as the window.
    el().child(row().w(200.0).child(name).child(line().truncate().help(WORDS[1]).min_w(0.0)))
}

fn word(left: f32) -> El {
    text("Tinmug").color(Color::srgb(0)).absolute(left, 10.0)
}

fn on_white(color: u32) -> El {
    el().size(300.0, 60.0).fill(Color::WHITE).child(text("Tinmug").color(Color::srgb(color)))
}

#[test]
fn each_kind_of_fault_is_seen_and_what_is_meant_is_not() {
    let nothing: [&str; 0] = [];
    assert_eq!(alone(|_, _| el().w(120.0).child(line().truncate())), ["cut off"]);
    assert_eq!(alone(|_, _| el().w(120.0).help(WORDS[1]).child(line().truncate())), nothing);
    assert_eq!(alone(|_, _| beside(0.0)), ["cut to nothing"]);
    assert_eq!(alone(|_, _| beside(80.0)), nothing);
    assert_eq!(alone(|_, _| el().w(120.0).child(text(WORDS[0]).color(Color::srgb(0)).w_full().wrap())), ["sticks out"]);
    assert_eq!(alone(|_, _| el().w(120.0).child(text(WORDS[0]).color(Color::srgb(0)).w_full().wrap_anywhere())), nothing);
    assert_eq!(alone(|_, _| el().size(300.0, 60.0).child(word(10.0)).child(word(20.0))), ["on top of each other"]);
    assert_eq!(alone(|_, _| el().size(300.0, 60.0).child(word(10.0)).child(word(150.0))), nothing);
    assert_eq!(alone(|_, _| on_white(0xc0_c0c0)), ["too little contrast"]);
    assert_eq!(alone(|_, _| on_white(0x40_4040)), nothing);
}
