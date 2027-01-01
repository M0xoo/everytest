//! EveryTest Studio: the tests of a project, and what each of them does.
//! `cargo run -- <folder>` opens the window; `cargo run -- --snap a.png --scene steps` draws it without one.

#![cfg_attr(not(test), windows_subsystem = "windows")]

mod aside;
mod blocks;
mod board;
mod code;
mod history;
mod model;
mod pages;
mod panel;
mod past;
mod recorder;
mod runner;
mod saves;
mod server;
mod stage;
mod state;
mod team;
#[cfg(all(test, unix))]
mod tests;
mod timeline;
mod ui;
mod view;
mod words;

use std::{env, path::PathBuf, time::Duration};

use rune::{App, AppSpec, ColorScheme, ImageCache, Key, KeyEvent, MenuItem, TextEdit, Titlebar, Tx};

use recorder::Recording;
use state::{Goal, Panel, State};
use team::Page;

fn keys(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if state.team.is_shown {
        return team_keys(state, event, tx);
    }
    if state.recording.is_some() {
        return recorder::keys(state, event, tx);
    }
    let is = |key: char| event.is_command(key);
    match &event.key {
        _ if is('r') && event.mods.shift => state.start(&Goal::All),
        _ if is('r') => state.start_selected(),
        _ if is('.') => state.stop(),
        _ if is('k') => {
            state.hides_side = false;
            tx.focus("find", false);
        }
        _ if is('e') => {
            state.panel = if state.panel == Panel::Code { Panel::Steps } else { Panel::Code };
            if state.panel == Panel::Code {
                tx.scroll_into_view("code-here");
            }
        }
        _ if is('b') => state.hides_side = !state.hides_side,
        _ if is('o') => state.ask_for_folder(tx),
        Key::Escape if state.picks => state.toggle_picks(),
        Key::Escape if state.is_choosing => state.is_choosing = false,
        Key::Escape if state.lists_runs => state.lists_runs = false,
        Key::Escape if tx.focused() == Some("find") => {
            state.find = rune::TextEdit::new("");
            tx.blur();
        }
        Key::Up | Key::Down if matches!(tx.focused(), None | Some("find")) => {
            state.step_through(if event.key == Key::Up { -1 } else { 1 });
        }
        Key::Left | Key::Right if tx.focused().is_none() => state.step_by(if event.key == Key::Left { -1 } else { 1 }),
        Key::Enter if tx.focused().is_none() => state.use_fix(),
        _ => return false,
    }
    true
}

fn team_keys(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let is = |key: char| event.is_command(key);
    match &event.key {
        _ if is('k') => {
            state.hides_side = false;
            tx.focus("find", false);
        }
        _ if is('b') => state.hides_side = !state.hides_side,
        _ if is('o') => state.ask_for_folder(tx),
        Key::Escape if state.team.menu.is_some() => state.team.menu = None,
        Key::Escape if tx.focused() == Some("find") => {
            state.team.find = rune::TextEdit::new("");
            tx.blur();
        }
        Key::Up | Key::Down if matches!(tx.focused(), None | Some("find")) => {
            state.step_through_team(event.key == Key::Down);
        }
        Key::Enter if tx.focused().is_none() => state.open_team_run(),
        _ => return false,
    }
    true
}

/// The folder that `EVERYTEST_SCENE` names, after a run of its tests.
fn ran(state: &mut State) {
    let Some(folder) = env::var_os("EVERYTEST_SCENE") else { return };
    state.open(folder.into());
    state.wait();
    state.start(&Goal::All);
    state.wait();
    let failed = state.tests.iter().find(|test| test.status.is_bad()).map(|test| test.listed.id.clone());
    if let Some(failed) = failed {
        state.select(&failed);
    }
}

/// The same with the first of its earlier runs open.
fn opened(state: &mut State) {
    ran(state);
    // Without the app nothing is looked for in the background.
    let handle = state.handle.take();
    state.toggle_runs();
    state.handle = handle;
    let first = state.runs.as_ref().and_then(|runs| runs.last()).cloned();
    if let Some(first) = first {
        state.open_run(first);
        state.wait_for_opened();
    }
}

/// A test of the first page of the project that is being recorded, with the pointer on one of its buttons.
fn recording(state: &mut State) {
    let Some(folder) = env::var_os("EVERYTEST_SCENE") else { return };
    state.open(folder.into());
    state.wait();
    state.record();
    state.recorder(|recording| {
        recording.address = TextEdit::new("/");
        recording.go();
    });
    state.wait_for_recorder();
    state.recorder(Recording::point_at_button);
}

/// A test of a program that is being recorded, once it has asked for something.
fn recording_terminal(state: &mut State) {
    let (Some(folder), Ok(command)) = (env::var_os("EVERYTEST_SCENE"), env::var("EVERYTEST_SCENE_COMMAND")) else { return };
    state.open(folder.into());
    state.wait();
    state.record();
    state.recorder(|recording| {
        recording.use_terminal(true);
        recording.address = TextEdit::new(command);
        recording.go();
    });
    state.wait_for_text("?");
}

/// What the server says to whoever is signed in.
fn team(state: &mut State, page: Page) {
    let handle = state.handle.take();
    state.team.page = page;
    state.show_team();
    state.handle = handle;
}

const SIZE: (f32, f32) = (1440.0, 900.0);

/// Whether the window has room on a screen. A Mac sees to that itself.
fn fits_a_screen() -> bool {
    let displays = rune::displays();
    displays.is_empty()
        || displays.iter().any(|display| {
            let (wide, high) = display.work_area().1;
            f64::from(wide) >= f64::from(SIZE.0) * display.scale && f64::from(high) >= f64::from(SIZE.1) * display.scale
        })
}

fn main() {
    rune::set_app_id("dev.everytest.studio");
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    #[cfg(target_os = "linux")]
    let _ = rune::set_app_icon(include_bytes!("../icon.png"));
    let spec = AppSpec::<State> {
        min_size: Some((900.0, 560.0)),
        poll: Some(|state, _, _| state.look_at_result()),
        setup: Some(|state, waker| state.images = Some(ImageCache::new(waker))),
        scenes: &[
            ("welcome", |state| state.root = None),
            ("steps", ran),
            ("terminal", |state| {
                ran(state);
                let terminal = state.tests.iter().find(|test| test.runs_on("terminal")).map(|test| test.listed.id.clone());
                if let Some(terminal) = terminal {
                    state.select(&terminal);
                }
            }),
            ("runs", |state| {
                ran(state);
                state.toggle_runs();
            }),
            ("earlier", opened),
            ("team", |state| team(state, Page::Runs)),
            ("fixes", |state| team(state, Page::Fixes)),
            ("tests", |state| {
                state.root = env::var_os("EVERYTEST_SCENE").map(Into::into);
                team(state, Page::Tests);
            }),
            ("page", |state| {
                ran(state);
                team(state, Page::Runs);
                state.wait_for_pages();
                state.open_plugin(0);
                state.wait_for_pages();
            }),
            ("about", |state| {
                ran(state);
                state.wait_for_pages();
            }),
            ("recording", recording),
            ("check", |state| {
                recording(state);
                state.recorder(Recording::check_pointed);
            }),
            ("recording-terminal", recording_terminal),
            ("check-terminal", |state| {
                recording_terminal(state);
                state.recorder(|recording| {
                    recording.toggle_checks();
                    recording.point_at_last_row();
                    recording.check_pointed();
                });
            }),
            ("code", |state| {
                ran(state);
                state.panel = Panel::Code;
            }),
        ],
        ..AppSpec::new("EveryTest Studio", SIZE, State::default, view::view)
    };
    let app = App::new(spec)
        .color_scheme(ColorScheme::System)
        .titlebar(Titlebar::new(view::TOP).traffic_lights(16.0, 15.0))
        .settle_ready(Duration::from_secs(20), State::has_pictures);
    let app = if cfg!(target_os = "macos") { app } else { app.centered() };
    let (handle, window) = (app.handle(), app.handle());
    let given = env::args().nth(1).filter(|given| !given.starts_with('-')).map(PathBuf::from);
    app.init(move || {
        let mut state = State::default();
        state.handle = Some(handle);
        state.remember();
        let folder = given.and_then(|given| runner::whole(&given));
        if let Some(folder) = folder.or_else(|| state.recent.first().cloned()) {
            state.open(folder);
        }
        state
    })
    .on_ready(move |_| {
        window.update(|_, tx| {
            if cfg!(not(target_os = "macos")) && !tx.window_maximized() && !fits_a_screen() {
                tx.toggle_maximized();
            }
        });
    })
    .on_key_capture(keys)
    .menu_item(MenuItem::new("Open Folder…", |state: &mut State, tx: &mut Tx| state.ask_for_folder(tx)).menu("File"))
    .run();
}
