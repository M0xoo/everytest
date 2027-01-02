//! The window: the tests at the left, and what the chosen one does beside them.

use rune::{Cx, El, ScrollSpec, col, el, row, text, text_input};

use crate::{
    board,
    model::{Status, Test, short},
    panel,
    past::{End, Past},
    recorder, stage,
    state::{Goal, Opened, Panel, State},
    timeline,
    ui::{BODY, Icon, MONO, Paint, SMALL, STRONG, button, icon, icon_button, label, press, shortcut},
    words,
};

pub const SIDE: f32 = 236.0;
/// Of a branch that gets less than this, hardly a word is left: it is not shown.
const LEAST_BRANCH: f32 = 64.0;
pub const EDGE: f32 = 8.0;
pub const TOP: f32 = 44.0;

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let paint = Paint::new(state.dark.unwrap_or(cx.env().system_dark));
    let (width, height) = cx.window_size();
    let lights = cx.titlebar_inset();
    // Where a system has the buttons of a window at the right, they are on the bar.
    let right = 10.0f32.max(cx.chrome_insets().trailing);
    let whole = row().w_full().h_full().fill(paint.window);
    if state.team.is_shown {
        return board::view(state, paint, whole, (width, height), (lights, right));
    }
    if state.root.is_none() && state.opened.is_none() {
        return whole.child(welcome(state, paint));
    }
    if let Some(recording) = &state.recording {
        let (wide, high) = (width - 2.0 * EDGE, height - 2.0 * EDGE);
        return whole
            .child(
                col()
                    .key("main")
                    .size(wide, high)
                    .shrink()
                    .ml(EDGE)
                    .mt(EDGE)
                    .radius(10.0)
                    .fill(paint.panel)
                    .child(recorder::view(state, paint, recording, (wide, high), (lights, right)))
                    .child(el().size(wide, high).absolute(0.0, 0.0).radius(10.0).border(1.0, paint.line).a11y_hidden()),
            )
            .on_paste(|state: &mut State, text, _| state.recorder(|recording| recording.paste(text)));
    }
    let side = if state.hides_side { 0.0 } else { SIDE };
    let left = if state.hides_side { EDGE } else { 0.0 };
    let (wide, high) = (width - side - left - EDGE, height - 2.0 * EDGE);
    let main = col()
        .key("main")
        .size(wide, high)
        .shrink()
        .ml(left)
        .mt(EDGE)
        .radius(10.0)
        .fill(paint.panel)
        .child(inside(state, paint, (wide, high), (if state.hides_side { lights } else { 0.0 }, right)))
        .child(el().size(wide, high).absolute(0.0, 0.0).radius(10.0).border(1.0, paint.line).a11y_hidden());
    let mut whole = whole;
    if !state.hides_side {
        whole = whole.child(sidebar(state, paint, height, lights));
    }
    let mut whole = whole.child(main);
    if state.is_choosing {
        whole = whole.child(projects(state, paint, width));
    }
    if state.lists_runs {
        whole = whole.child(runs(state, paint, height));
    }
    whole
}

fn welcome(state: &State, paint: Paint) -> El {
    let mut inside = col()
        .w(340.0)
        .gap(6.0)
        .child(label("EveryTest Studio", STRONG, paint.ink))
        .child(
            text("Open the folder of a project to see its tests, run them and watch what they do.")
                .font(BODY)
                .color(paint.soft)
                .wrap_anywhere(),
        )
        .child(el().h(10.0))
        .child(
            row()
                .gap(8.0)
                .child(button(paint, "open", "Open a folder", Some(Icon::Folder), "⌘O", true, State::ask_for_folder))
                .child(button(paint, "team", "Runs of the team", Some(Icon::List), "", false, |state, _| state.show_team())),
        );
    if !state.recent.is_empty() {
        inside = inside.child(el().h(14.0)).child(label("Opened before", SMALL, paint.faint));
    }
    for folder in &state.recent {
        let name = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let path = folder.clone();
        inside = inside.child(
            press(format!("recent-{}", folder.display()), &*name, move |state, _| state.open(path.clone()))
                .w_full()
                .h(30.0)
                .radius(6.0)
                .hover_fill(paint.chosen)
                .child(
                    row()
                        .h(30.0)
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .a11y_hidden()
                        .child(icon(Icon::Folder, paint.faint))
                        .child(label(name, BODY, paint.ink).shrink())
                        .child(label(
                            folder.parent().map_or_else(String::new, |above| above.display().to_string()),
                            SMALL,
                            paint.faint,
                        )),
                ),
        );
    }
    col().w_full().h_full().window_drag().center().child(inside)
}

/// Whose runs the window is about.
pub fn switch(paint: Paint, is_team: bool) -> El {
    let part = |key: &str, name: &str, is_on: bool, on: fn(&mut State)| {
        let part = press(key, name, move |state, _| on(state)).checked(is_on).grow(1.0).h(24.0).center().radius(5.0);
        let part = if is_on { part.fill(paint.raised).border(1.0, paint.line) } else { part };
        part.child(label(name, BODY, if is_on { paint.ink } else { paint.soft }).a11y_hidden())
    };
    row()
        .key("whose")
        .h(28.0)
        .mx(8.0)
        .mb(6.0)
        .padding(2.0)
        .shrink()
        .radius(7.0)
        .fill(paint.up)
        .child(part("mine", "Mine", !is_team, State::show_mine))
        .child(part("team", "Team", is_team, State::show_team))
}

fn runs_on(test: &Test) -> Icon {
    let on = |plugins: &[&str]| plugins.iter().any(|plugin| test.runs_on(plugin));
    match () {
        () if on(&["ios", "android"]) => Icon::Phone,
        () if on(&["terminal"]) => Icon::Terminal,
        () if on(&["chromium", "firefox", "webkit"]) => Icon::Web,
        () => Icon::Plain,
    }
}

fn sidebar(state: &State, paint: Paint, height: f32, lights: f32) -> El {
    let top = row()
        .key("side-top")
        .h(TOP)
        .w_full()
        .shrink()
        .pl(lights)
        .pr(8.0)
        .center_y()
        .justify_end()
        .window_drag()
        .child(icon_button(paint, "run-all", "Run all tests  ⇧⌘R", Icon::PlayAll, false, |state, _| state.start(&Goal::All)))
        .child(icon_button(paint, "side", "Hide the tests  ⌘B", Icon::Side, false, |state, _| state.hides_side = true));
    let find = row()
        .h(30.0)
        .mx(8.0)
        .px(8.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .shrink()
        .child(icon(Icon::Find, paint.soft))
        .child(
            text_input(&state.find, BODY.lh(20.0))
                .key("find")
                .label("Find a test")
                .single_line()
                .grow(1.0)
                .color(paint.ink)
                .placeholder("Find a test", paint.soft)
                .on_edit(|state: &mut State| &mut state.find),
        )
        .child(label(shortcut("⌘K"), SMALL, paint.faint));
    let mut list = col()
        .key("tests")
        .role("listbox")
        .label("Tests")
        .w_full()
        .px(8.0)
        .pb(8.0)
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default());
    let found = state.found();
    if found.is_empty() && !state.is_listing {
        let said = if state.tests.is_empty() { "No tests here yet" } else { "No test is called that" };
        list = list.child(row().h(30.0).px(8.0).center_y().child(label(said, BODY, paint.faint)));
    } else if state.tests.is_empty() {
        list = list.child(row().h(30.0).px(8.0).center_y().child(label("Looking for tests…", BODY, paint.faint)));
    }
    let is_searching = !state.find.text.trim().is_empty();
    for (file, tests) in found {
        let is_closed = state.closed.contains(file) && !is_searching;
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let (path, again) = (file.to_owned(), file.to_owned());
        let where_to = state.root.as_ref().map_or_else(String::new, |root| short(file, root).display().to_string());
        list = list.child(
            row()
                .key(format!("file-{}", file.display()))
                .hover_group()
                .h(28.0)
                .mt(6.0)
                .w_full()
                .shrink()
                .center_y()
                .child(
                    press(format!("fold-{}", file.display()), &*name, move |state, _| {
                        if !state.closed.remove(&path) {
                            state.closed.insert(path.clone());
                        }
                    })
                    .help(where_to)
                    .expanded(!is_closed)
                    .grow(1.0)
                    .min_w(0.0)
                    .h(28.0)
                    .radius(6.0)
                    .hover_fill(paint.up)
                    .child(
                        row()
                            .w_full()
                            .h(28.0)
                            .pl(8.0)
                            .gap(8.0)
                            .center_y()
                            .a11y_hidden()
                            .child(icon(if is_closed { Icon::Right } else { Icon::Down }, paint.faint))
                            .pr(36.0)
                            .child(label(name.clone(), BODY, paint.soft).grow(1.0).min_w(0.0)),
                    ),
                )
                .child(
                    icon(tests.first().map_or(Icon::Plain, |test| runs_on(test)), paint.faint)
                        .absolute(SIDE - 40.0, 6.0)
                        .group_opacity(1.0, 0.0),
                )
                .child(
                    icon_button(paint, &format!("run-{}", file.display()), &format!("Run {name}"), Icon::Play, false, {
                        move |state, _| state.start(&Goal::File(again.clone()))
                    })
                    .absolute(SIDE - 46.0, 0.0)
                    .group_opacity(0.0, 1.0),
                ),
        );
        if is_closed {
            continue;
        }
        for test in tests {
            list = list.child(test_row(state, paint, test));
        }
    }
    col()
        .key("sidebar")
        .w(SIDE)
        .h(height)
        .shrink()
        .child(top)
        .child(switch(paint, false))
        .child(find)
        .child(recorder::entry(paint))
        .child(el().h(4.0).shrink())
        .child(list)
        .child(footer(state, paint))
}

fn test_row(state: &State, paint: Paint, test: &Test) -> El {
    let is_chosen = state.selected.as_deref() == Some(&test.listed.id);
    let id = test.listed.id.clone();
    let above = &test.listed.titles[..test.listed.titles.len().saturating_sub(1)];
    let title = if above.is_empty() { test.title().to_owned() } else { format!("{} › {}", above.join(" › "), test.title()) };
    let right = match test.status {
        Status::New if state.opened.is_some() => label("did not run", SMALL, paint.faint),
        Status::New => el(),
        Status::Waiting => label("next", SMALL, paint.faint),
        Status::Running => label("running", SMALL, paint.soft),
        Status::Passed if test.is_flaky() => label("flaky", SMALL, paint.ink),
        Status::Passed => label(words::time(test.duration), SMALL, paint.faint),
        Status::Failed => icon(Icon::Cross, paint.red),
        Status::Aside => label("set aside", SMALL, paint.soft),
        Status::Skipped => label("skipped", SMALL, paint.faint),
        Status::Stopped => label("stopped", SMALL, paint.soft),
    };
    let said = match test.status {
        Status::Failed => format!("{title}, failed"),
        Status::Aside => format!("{title}, set aside"),
        Status::Passed if test.is_flaky() => format!("{title}, flaky"),
        Status::Passed => format!("{title}, passed"),
        Status::Stopped => format!("{title}, stopped"),
        Status::New if state.opened.is_some() => format!("{title}, did not run"),
        _ => title.clone(),
    };
    let line = press(format!("test-{}", test.listed.id), said, move |state, _| state.select(&id))
        .role("option")
        .checked(is_chosen)
        .w_full()
        .h(27.0)
        .shrink()
        .radius(6.0)
        .hover_fill(if is_chosen { paint.chosen } else { paint.up });
    let line = if is_chosen { line.fill(paint.chosen) } else { line };
    line.help(title).child(
        row()
            .h(27.0)
            .w_full()
            .pl(28.0)
            .pr(8.0)
            .gap(8.0)
            .center_y()
            .a11y_hidden()
            .child(label(test.title(), BODY, paint.ink).grow(1.0).min_w(0.0))
            .child(right.shrink()),
    )
}

fn footer(state: &State, paint: Paint) -> El {
    let mine = || state.tests.iter().filter(|test| test.listed.project == state.project);
    let count = |status| mine().filter(|test| test.status == status).count();
    let flaky = mine().filter(|test| test.is_flaky()).count();
    let counts = [
        (count(Status::Passed) - flaky, "passed", paint.soft),
        (flaky, "flaky", paint.ink),
        (count(Status::Failed), "failed", paint.red),
        (count(Status::Aside), "set aside", paint.soft),
    ];
    let counts: Vec<_> = counts.into_iter().filter(|(count, ..)| *count > 0).collect();
    let all = mine().count();
    let mut line = row().h(40.0).w_full().pl(8.0).gap(4.0).center_y().a11y_hidden();
    let said: Vec<_> = counts.iter().map(|(count, word, _)| format!("{count} {word}")).collect();
    for (at, (said, (.., ink))) in said.iter().zip(&counts).enumerate() {
        line = line.child(label(format!("{said}{}", if at + 1 < counts.len() { "," } else { "" }), BODY, *ink));
    }
    if counts.is_empty() {
        line = line.child(label(if all == 1 { "1 test".into() } else { format!("{all} tests") }, BODY, paint.faint));
    }
    let said = if said.is_empty() { "No results".to_owned() } else { said.join(", ") };
    line = line.child(el().grow(1.0));
    let took = state.took.map(words::time);
    let mut help = "Earlier runs".to_owned();
    if let Some(took) = took {
        // Beside three words there is no room for it.
        if counts.len() < 3 {
            line = line.child(label(took, SMALL, paint.faint));
        } else {
            help = format!("{help}. This one took {took}");
        }
    }
    let line = line.child(icon(if state.lists_runs { Icon::Down } else { Icon::Up }, paint.faint));
    let button = press("runs", format!("{said}. Earlier runs"), |state, _| state.toggle_runs())
        .help(help)
        .expanded(state.lists_runs)
        .h(40.0)
        .mx(8.0)
        .mb(4.0)
        .pr(6.0)
        .shrink()
        .radius(6.0)
        .hover_fill(paint.up)
        .child(line);
    if state.lists_runs { button.fill(paint.up) } else { button }
}

/// The runs there were, over the rest of the window.
fn runs(state: &State, paint: Paint, height: f32) -> El {
    let mut list = col()
        .key("runs-list")
        .role("listbox")
        .label("Earlier runs")
        .w(336.0)
        .max_h(height - 48.0 - TOP)
        .shrink()
        .padding(8.0)
        .radius(10.0)
        .fill(paint.panel)
        .border(1.0, paint.line)
        .shadow(8.0, 28.0, paint.shade)
        .scroll(ScrollSpec::default());
    let hint = |said: &str| el().padding(8.0).child(text(said.to_owned()).font(BODY).color(paint.soft).wrap_anywhere());
    let today = words::now().date();
    let mut day = String::new();
    match state.runs.as_deref() {
        None => list = list.child(hint("Looking for runs…")),
        Some([]) => list = list.child(hint("There are none yet. Runs are kept here, also those from the command line.")),
        Some(runs) => {
            for past in runs {
                let of = past.day(today);
                if of != day {
                    let above = if day.is_empty() { 4.0 } else { 12.0 };
                    list = list.child(el().pl(10.0).pt(above).pb(4.0).shrink().child(label(&*of, SMALL, paint.faint)));
                    day = of;
                }
                list = list.child(run_row(state, paint, past));
            }
        }
    }
    el().key("runs-back")
        .w_full()
        .h_full()
        .absolute(0.0, 0.0)
        .on_press(|state: &mut State| state.lists_runs = false)
        .child(col().h(height - 48.0).pl(8.0).justify_end().child(list))
}

fn run_row(state: &State, paint: Paint, past: &Past) -> El {
    let is_now = state.current.as_ref() == Some(&past.run);
    let is_shown = state.opened.as_ref().map_or(is_now, |opened| opened.past.id == past.id);
    let is_readable = !matches!(past.end, End::Unreadable(_));
    let (title, more) = past.says();
    let mark = match () {
        () if !is_readable => icon(Icon::Mark, paint.faint),
        () if past.has_failed() => icon(Icon::Cross, paint.red),
        () if past.end == End::Running => icon(Icon::Play, paint.faint),
        () => icon(Icon::Tick, paint.soft),
    };
    let time = if is_now { "now".to_owned() } else { past.time() };
    let inside = row()
        .h(48.0)
        .w_full()
        .px(10.0)
        .gap(10.0)
        .center_y()
        .a11y_hidden()
        .child(el().pb(16.0).shrink().child(mark))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(label(&*title, BODY, if is_readable { paint.ink } else { paint.soft }))
                .child(label(&*more, SMALL, paint.faint)),
        )
        .child(el().pb(16.0).shrink().child(label(&*time, SMALL, paint.faint)));
    let said = [&*title, &*more, &*time].into_iter().filter(|said| !said.is_empty()).collect::<Vec<_>>().join(", ");
    if !is_readable {
        return el().key(format!("past-{}", past.id)).role("option").label(said).w_full().shrink().child(inside);
    }
    let opens = past.clone();
    let line = press(format!("past-{}", past.id), said, move |state, _| state.open_run(opens.clone()))
        .role("option")
        .checked(is_shown)
        .w_full()
        .shrink()
        .radius(6.0)
        .hover_fill(if is_shown { paint.chosen } else { paint.up })
        .child(inside);
    if is_shown { line.fill(paint.chosen) } else { line }
}

fn toolbar(state: &State, paint: Paint, test: Option<&Test>, wide: f32, (lights, right): (f32, f32)) -> El {
    let mut bar =
        row().key("toolbar").h(TOP).w_full().shrink().pl(16.0f32.max(lights)).pr(right).gap(4.0).center_y().window_drag();
    if state.hides_side {
        bar =
            bar.child(icon_button(paint, "side", "Show the tests  ⌘B", Icon::Side, false, |state, _| state.hides_side = false));
    }
    let mut place = row().gap(8.0).center_y().grow(1.0).min_w(0.0);
    let mut least_place = 0.0;
    if let Some(test) = test {
        let file = test.listed.file.clone();
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let least = (name.chars().count() as f32 * 7.0).min(120.0);
        // The name of the file, the line after it, and the gaps.
        least_place = least + 22.0;
        place = place
            .min_w(least_place)
            .child(
                press("open-file", format!("Open {name} in your editor"), move |_, tx| {
                    let _ = tx.open_path(&file);
                })
                .help(format!("Open {name} in your editor"))
                .shrink()
                .min_w(least)
                .radius(4.0)
                .hover_fill(paint.up)
                .child(label(name, BODY, paint.soft).a11y_hidden()),
            )
            .child(label("/", BODY, paint.faint).min_w(6.0))
            .child(label(test.title(), STRONG, paint.ink).min_w(0.0));
    }
    bar = bar.child(place);
    if let Some(Opened { past, is_of_team, .. }) = &state.opened {
        let back = if *is_of_team { "Back to the team" } else { "Back to now" };
        let day = past.day(words::now().date());
        let when = if day.contains(' ') { format!("{day}, {}", past.time()) } else { format!("{day} {}", past.time()) };
        let can_run_again = state.can_run_again();
        // What the rest of the bar takes at most: its ends and gaps, the day, and the two buttons.
        let last = match () {
            () if can_run_again => 160.0,
            () if *is_of_team => 0.0,
            () => 190.0,
        };
        let side = if state.hides_side { 32.0 } else { 0.0 };
        let letters = (when.chars().count() + back.chars().count()) as f32 * 8.0;
        let taken = 16.0f32.max(lights) + right + side + least_place + letters + last + 80.0;
        let room = wide - taken;
        let mut inside = row().shrink().pr(8.0).gap(4.0).center_y().child(label(when, BODY, paint.soft));
        if let Some(branch) = past.branch.as_deref().filter(|_| room >= LEAST_BRANCH) {
            // The title of the test gets at least as much of the room as the branch, unless that is too little to read.
            let most = (room / 2.0).clamp(LEAST_BRANCH, 200.0);
            inside = inside
                .shrink_by(0.0)
                .child(label("on", BODY, paint.faint).shrink_by(0.0))
                .child(label(branch, BODY, paint.soft).max_w(most).shrink_by(0.0));
        }
        return bar
            .child(inside)
            .child(
                press("now", back, |state, _| state.leave_run())
                    .h(26.0)
                    .px(10.0)
                    .shrink_by(0.0)
                    .center()
                    .radius(6.0)
                    .hover_fill(paint.up)
                    .child(label(back, BODY, paint.soft).a11y_hidden()),
            )
            .child(el().w(6.0).shrink())
            .child(if can_run_again {
                button(paint, "run", "Run again", Some(Icon::Play), "⌘R", true, |state, _| state.start_selected()).shrink_by(0.0)
            } else if *is_of_team {
                el()
            } else {
                label("Not in the project any more", BODY, paint.faint).shrink()
            });
    }
    let many = state.tests.iter().any(|test| test.listed.project != state.project);
    if let Some(test) = test.filter(|_| many || !state.project.is_empty()) {
        let mut inside = row().h(28.0).px(8.0).gap(6.0).center_y().a11y_hidden();
        inside = inside.child(icon(runs_on(test), paint.soft)).child(label(&*state.project, BODY, paint.soft));
        bar = bar.child(if many {
            press("projects", format!("Project: {}", state.project), |state, _| state.is_choosing = !state.is_choosing)
                .expanded(state.is_choosing)
                .shrink()
                .radius(6.0)
                .hover_fill(paint.up)
                .child(inside.child(icon(Icon::Down, paint.soft)))
        } else {
            inside.shrink()
        });
    }
    let has_screen = test.is_some_and(|test| test.seen.as_ref().is_some_and(|seen| seen.areas.iter().any(Option::is_some)));
    let eye = if state.reruns { "Runs it again when you save" } else { "Run it again when you save" };
    bar = bar.child(icon_button(paint, "reruns", eye, Icon::Eye, state.reruns, |state, _| state.reruns = !state.reruns));
    if has_screen {
        bar = bar.child(icon_button(paint, "pick", "Pick something on the screen", Icon::Pick, state.picks, |state, _| {
            state.toggle_picks()
        }));
    }
    bar = bar.child(el().w(6.0).shrink());
    if state.is_running() {
        return bar.child(button(paint, "stop", "Stop", Some(Icon::Stop), "⌘.", true, |state, _| state.stop()));
    }
    let Some(test) = test else { return bar };
    let says = if test.is_kept { "Carry on" } else { "Run" };
    bar.child(button(paint, "run", says, Some(Icon::Play), "⌘R", true, |state, _| state.start_selected()))
}

/// What there is to choose from, over the rest of the window.
fn projects(state: &State, paint: Paint, width: f32) -> El {
    let mut names: Vec<&str> = Vec::new();
    for test in &state.tests {
        if !names.contains(&&*test.listed.project) {
            names.push(&test.listed.project);
        }
    }
    let mut list = col()
        .key("projects-list")
        .role("listbox")
        .w(200.0)
        .padding(4.0)
        .radius(8.0)
        .fill(paint.panel)
        .border(1.0, paint.line)
        .shadow(8.0, 28.0, paint.shade);
    for name in names {
        let project = name.to_owned();
        let shown = if name.is_empty() { "No project" } else { name };
        list = list.child(
            press(format!("project-{name}"), shown, move |state, _| state.choose_project(&project))
                .w_full()
                .h(28.0)
                .radius(5.0)
                .hover_fill(paint.up)
                .child(
                    row()
                        .h(28.0)
                        .px(8.0)
                        .center_y()
                        .a11y_hidden()
                        .child(label(shown, BODY, paint.ink).grow(1.0).min_w(0.0))
                        .child(if name == state.project { icon(Icon::Tick, paint.soft) } else { el() }),
                ),
        );
    }
    el().key("projects-back")
        .w_full()
        .h_full()
        .absolute(0.0, 0.0)
        .on_press(|state: &mut State| state.is_choosing = false)
        .child(list.absolute(width - 420.0, EDGE + TOP - 4.0))
}

fn inside(state: &State, paint: Paint, (wide, high): (f32, f32), ends: (f32, f32)) -> El {
    let test = state.selected();
    let whole = col()
        .size(wide, high)
        .child(toolbar(state, paint, test, wide, ends))
        .child(el().w_full().h(1.0).shrink().fill(paint.line));
    let below = high - TOP - 1.0;
    let ran = test.filter(|test| !test.steps.is_empty() || !test.errors.is_empty() || !test.frames.is_empty());
    let times = ran.filter(|test| !test.steps.is_empty()).map(|test| timeline::view(state, paint, test, wide));
    let middle = below - times.as_ref().map_or(0.0, |(_, height)| *height);
    let widest = (wide - 280.0).max(280.0);
    let panel_wide = state.widths[usize::from(state.panel == Panel::Code)].clamp(280.0, widest);
    let mut middle_row = row().key("middle").size(wide, middle).shrink();
    middle_row = match test {
        Some(test) if state.problem.is_none() => middle_row
            .child(stage::view(state, paint, test, wide - panel_wide, middle))
            .child(panel::view(state, paint, test, panel_wide, middle)),
        _ => middle_row.child(problem(state, paint, wide, middle)),
    };
    let whole = whole.child(middle_row);
    match times {
        Some((times, _)) => whole.child(times),
        None => whole,
    }
}

/// What keeps the tests from running at all.
fn problem(state: &State, paint: Paint, wide: f32, high: f32) -> El {
    let Some(problem) = &state.problem else {
        return el().size(wide, high);
    };
    let is_past = state.opened.is_some();
    let is_gone = state.opened.as_ref().is_some_and(|opened| !matches!(opened.past.end, End::Problem(_) | End::Running));
    let title = match () {
        () if state.tests.iter().any(|test| matches!(test.status, Status::Passed | Status::Failed | Status::Aside)) => {
            "The run failed"
        }
        () if is_gone => "This run cannot be opened",
        () => "The tests did not run",
    };
    col().size(wide, high).center().fill(paint.stage).child(
        col()
            .w(620.0f32.min(wide - 64.0))
            .max_h(high - 64.0)
            .gap(10.0)
            .child(label(title, STRONG, paint.ink))
            .child(text(problem.clone()).font(MONO.lh(18.0)).color(paint.soft).wrap_anywhere().selectable(true))
            .child(if is_past {
                el()
            } else {
                row().child(button(paint, "again", "Try again", None, "", false, |state, _| state.list()))
            })
            .scroll(ScrollSpec::default()),
    )
}
