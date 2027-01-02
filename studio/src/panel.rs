//! The steps of a test in plain words, or the code they stand in.

use std::{collections::HashMap, ops::Range};

use rune::{Cursor, El, GrowthSpec, ScrollSpec, Span, col, el, rich, row, text};

use crate::{
    blocks,
    code::Part,
    model::{Status, Step, Test},
    state::{Panel, State},
    ui::{BODY, Icon, MONO, Paint, SMALL, STRONG, button, icon, label, press, shortcut},
    words,
};

const TABS: f32 = 36.0;
/// How high a step with a locator is.
const ROW: f32 = 48.0;

pub fn view(state: &State, paint: Paint, test: &Test, wide: f32, high: f32) -> El {
    let which = usize::from(state.panel == Panel::Code);
    let tab = |key: &str, name: &str, panel: Panel| {
        let is_on = state.panel == panel;
        press(key, name, move |state, tx| {
            state.panel = panel;
            if panel == Panel::Code {
                tx.scroll_into_view("code-here");
            }
        })
        .role("tab")
        .checked(is_on)
        .h(24.0)
        .px(8.0)
        .center()
        .radius(5.0)
        .hover_fill(paint.up)
        .child(label(name, BODY, if is_on { paint.ink } else { paint.faint }).a11y_hidden())
    };
    let tabs = row()
        .role("tablist")
        .h(TABS)
        .w_full()
        .shrink()
        .px(10.0)
        .gap(2.0)
        .center_y()
        .child(tab("tab-steps", "Steps", Panel::Steps).help(shortcut("⌘E")))
        .child(tab("tab-code", "Code", Panel::Code).help(shortcut("⌘E")))
        .child(tab("tab-output", "Output", Panel::Output));
    let (name, inside) = match state.panel {
        Panel::Steps => ("steps", steps(state, paint, test, wide - 1.0)),
        Panel::Code => ("code", code(state, paint, test, wide - 1.0)),
        Panel::Output => ("output", output(state, paint)),
    };
    let edge = el().key("panel-edge").size(9.0, high).absolute(-4.0, 0.0).cursor(Cursor::ResizeEw).on_drag(
        move |state: &mut State, drag, _| {
            if matches!(drag.phase, rune::Phase::Down) {
                drag.data = wide;
            }
            state.widths[which] = drag.data - drag.dx;
        },
    );
    row()
        .key("panel")
        .size(wide, high)
        .shrink()
        .child(el().size(1.0, high).shrink().fill(paint.line))
        .child(
            col().size(wide - 1.0, high).child(tabs).child(inside.key(name).grow(1.0).min_h(0.0).scroll(ScrollSpec::default())),
        )
        .child(edge)
}

/// The line that says what went wrong, and what can be done about it.
fn advice(state: &State, paint: Paint, test: &Test) -> El {
    let fix = state.fix(test);
    let mut presses = row().gap(6.0).center_y();
    if let Some(fix) = &fix {
        let mut name = fix.name.clone();
        if name.chars().count() > 24 {
            name = name.chars().take(23).chain(['…']).collect();
        }
        presses =
            presses.child(button(paint, "use", &format!("Use “{name}”"), None, "⏎", false, |state, _| state.use_fix()));
    }
    let copied = state.copied == Some("agent");
    let says = if copied { "Copied" } else { "Copy for agent" };
    presses.child(
        press("copy-agent", "Copy for agent", State::copy_for_agent).h(26.0).px(8.0).radius(6.0).hover_fill(paint.up).child(
            row()
                .h(26.0)
                .gap(6.0)
                .center_y()
                .a11y_hidden()
                .child(icon(if copied { Icon::Tick } else { Icon::Copy }, paint.soft))
                .child(label(says, BODY, paint.soft)),
        ),
    )
}

fn sentence(state: &State, test: &Test) -> String {
    let closest = test.seen.as_ref().and_then(|seen| seen.similar.first()).filter(|_| state.picked.is_none());
    let message = test.errors.first().map_or("", |error| &error.message);
    match test.failed_step() {
        Some(step) => {
            let message = test.errors.first().map(|error| &*error.message).filter(|all| all.contains(&step.title));
            words::failure(&step.title, message.or(step.error.as_deref()).unwrap_or_default(), closest.map(String::as_str))
        }
        None => message.lines().take(6).collect::<Vec<_>>().join("\n"),
    }
}

/// What all tests of the run printed. It does not say which of them did.
fn output(state: &State, paint: Paint) -> El {
    // Drawing more takes too long.
    const MOST: usize = 2000;
    let lines = state.output.lines().count();
    let mut inside = col().w_full().padding(16.0).gap(8.0);
    if lines == 0 {
        return inside.child(label("Nothing was printed", BODY, paint.faint));
    }
    if lines > MOST {
        inside = inside.child(label(format!("The last {MOST} lines"), SMALL, paint.faint));
    }
    let last = state.output.lines().skip(lines.saturating_sub(MOST)).collect::<Vec<_>>().join("\n");
    inside.child(text(last).font(MONO.lh(18.0)).color(paint.ink).w_full().wrap_anywhere().selectable(true))
}

/// What the steps alone do not say about how the test ended.
fn note(state: &State, test: &Test) -> Option<String> {
    Some(match test.status {
        Status::Passed if test.failures == 1 => "It failed once before it passed".to_owned(),
        Status::Passed if test.is_flaky() => format!("It failed {} times before it passed", test.failures),
        Status::Passed if !test.errors.is_empty() => "It failed, as the test says it should".to_owned(),
        Status::Passed if test.steps.is_empty() => "This test has no steps".to_owned(),
        Status::Aside => format!("Set aside {}", test.aside.as_deref().unwrap_or_default()),
        Status::Stopped => "The run was stopped here".to_owned(),
        Status::New if state.opened.is_some() => "It did not run".to_owned(),
        _ => return None,
    })
}

/// The failures that no step tells of, without the one that `sentence` says.
fn others<'a>(test: &'a Test, failed: Option<&Step>) -> impl Iterator<Item = &'a str> {
    let is_told = |message: &str| {
        let of_step = test.steps.iter().filter_map(|step| step.error.as_deref()).any(|error| message.contains(error));
        of_step || failed.is_some_and(|step| message.contains(&step.title))
    };
    let rest: Vec<_> = test.errors.iter().map(|error| &*error.message).filter(|message| !is_told(message)).collect();
    rest.into_iter().skip(usize::from(failed.is_none()))
}

fn steps(state: &State, paint: Paint, test: &Test, wide: f32) -> El {
    let here = state.at.and_then(|at| test.step_at(at - 0.01)).map(|step| step.id);
    let failed = test.failed_step().map(|step| step.id);
    // A test can have thousands, and all is drawn anew for every picture.
    let rows = col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(
        test.steps.len(),
        ROW,
        |state: &State, at| {
            let step = state.selected().and_then(|test| test.steps.get(at));
            step.map_or_else(|| format!("gone-{at}"), |step| format!("row-{}", step.id)).into()
        },
        move |state, at| {
            let Some((test, step)) = state.selected().and_then(|test| Some((test, test.steps.get(at)?))) else { return el() };
            if Some(step.id) == failed && test.status.is_bad() {
                failure(state, paint, test, step)
            } else {
                step_row(state, paint, test, step, state.now(test), here == Some(step.id))
            }
        },
    );
    let mut list = col().w_full().pb(12.0).child(rows);
    if failed.is_none() && test.status.is_bad() {
        list = list.child(
            col()
                .w_full()
                .pl(16.0)
                .pr(14.0)
                .py(12.0)
                .gap(12.0)
                .fill(paint.red_back)
                .child(text(sentence(state, test)).font(BODY).color(paint.ink).wrap_anywhere().selectable(true))
                .child(advice(state, paint, test)),
        );
    }
    if test.status.is_bad() {
        for (at, message) in others(test, test.failed_step()).enumerate() {
            let said = message.lines().take(6).collect::<Vec<_>>().join("\n");
            list = list.child(
                row()
                    .key(format!("other-{at}"))
                    .w_full()
                    .pl(16.0)
                    .pr(14.0)
                    .py(6.0)
                    .gap(8.0)
                    .items_start()
                    .child(el().pt(1.0).shrink().child(icon(Icon::Cross, paint.red)))
                    .child(
                        text(said).font(BODY.lh(18.0)).color(paint.soft).grow(1.0).min_w(0.0).wrap_anywhere().selectable(true),
                    ),
            );
        }
    }
    if let Some(note) = note(state, test) {
        list = list.child(text(note).key("note").font(BODY).color(paint.soft).w_full().pl(40.0).pr(14.0).py(8.0).wrap_anywhere());
    }
    if matches!(test.status, Status::Failed | Status::Aside | Status::New | Status::Stopped) {
        for (at, line) in left_over(state, test).into_iter().enumerate() {
            list = list.child(row().key(format!("later-{at}")).h(32.0).pl(40.0).pr(14.0).w_full().center_y().child(label(
                words::plain(&line, None),
                BODY,
                paint.faint,
            )));
        }
    }
    match blocks::about(state, paint, wide) {
        Some(said) => list.child(el().h(12.0).shrink()).child(said),
        None => list,
    }
}

/// The steps that the test did not get to, as far as its code tells.
fn left_over(state: &State, test: &Test) -> Vec<String> {
    let Some(source) = state.sources.get(&test.listed.file) else { return Vec::new() };
    let last = test.steps.iter().filter_map(|step| step.line).max().unwrap_or(test.listed.line) as usize;
    let indent = |line: &str| line.len() - line.trim_start().len();
    let first = source.text.lines().nth(test.listed.line.saturating_sub(1) as usize).map_or(0, indent);
    let own = source.text.lines().skip(last).take_while(|line| line.trim().is_empty() || indent(line) > first);
    own.filter_map(|line| Some(line.trim().strip_prefix("await ")?.trim_end_matches(';').to_owned()))
        .filter(|line| !words::chain(line).is_empty())
        .collect()
}

fn step_row(state: &State, paint: Paint, test: &Test, step: &Step, now: f64, is_here: bool) -> El {
    let said = state.plain(test, step);
    let mark = match (step.duration, &step.error) {
        (None, _) => el().size(16.0, 16.0).center().child(el().size(6.0, 6.0).radius(3.0).fill(paint.soft)),
        (_, Some(_)) => icon(Icon::Cross, paint.red),
        _ => icon(Icon::Tick, paint.faint),
    };
    let took = step.duration.or((test.status == Status::Running).then_some(now - step.start));
    let locator = words::locator(&step.title);
    let mut words = col().grow(1.0).min_w(0.0).child(label(&*said, BODY.lh(18.0), paint.ink));
    if locator != said {
        words = words.child(label(locator, MONO.lh(18.0), paint.faint));
    }
    let is_told_inside = || test.steps.iter().any(|other| other.parent == step.id && other.error.is_some());
    if let Some(error) = step.error.as_deref().filter(|_| !is_told_inside()) {
        words = words.child(
            text(words::failure(&step.title, error, None))
                .font(BODY.lh(18.0))
                .color(paint.soft)
                .w_full()
                .max_lines(6)
                .wrap_anywhere(),
        );
    }
    let end = test.after(step, now);
    let line = press(format!("step-{}", step.id), said, move |state, _| state.at = Some(end)).w_full().hover_fill(paint.up);
    let line = if is_here { line.fill(paint.up) } else { line };
    line.child(
        row()
            .w_full()
            .pl(16.0 + test.depth(step) as f32 * 16.0)
            .pr(14.0)
            .py(6.0)
            .gap(8.0)
            .items_start()
            .a11y_hidden()
            .child(el().pt(1.0).shrink().child(mark))
            .child(words)
            .child(label(took.map_or_else(String::new, words::time), SMALL.lh(18.0), paint.faint).shrink()),
    )
}

fn failure(state: &State, paint: Paint, test: &Test, step: &Step) -> El {
    let mut inside = col()
        .grow(1.0)
        .min_w(0.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(label(state.plain(test, step), STRONG.lh(18.0), paint.ink).grow(1.0).min_w(0.0))
                .child(label(words::time(step.duration.unwrap_or_default()), SMALL.lh(18.0), paint.red).shrink()),
        )
        .child(
            text(sentence(state, test)).font(BODY.lh(18.0)).color(paint.soft).w_full().mt(2.0).wrap_anywhere().selectable(true),
        );
    match state.fix(test) {
        Some(fix) => {
            let old = text(fix.old.clone()).font(MONO.lh(20.0)).color(paint.faint).wrap_anywhere().strike(0, fix.old.len(), None);
            let new = coloured(paint, &fix.new, &crate::code::colour(&fix.new).pop().unwrap_or_default(), 1.0, None);
            inside = inside.child(el().key("gap").h(8.0)).child(old.key("old")).child(new.key("new"));
        }
        None => {
            inside = inside.child(
                text(words::locator(&step.title).to_owned())
                    .font(MONO.lh(18.0))
                    .color(paint.faint)
                    .w_full()
                    .mt(6.0)
                    .wrap_anywhere(),
            );
        }
    }
    for (at, error) in test.page_errors.iter().enumerate() {
        inside = inside.child(
            text(format!("The page: {error}"))
                .font(SMALL)
                .color(paint.soft)
                .w_full()
                .mt(6.0)
                .max_lines(3)
                .wrap_anywhere()
                .key(format!("page-{at}")),
        );
    }
    row()
        .key("failure")
        .w_full()
        .pl(16.0)
        .pr(14.0)
        .py(10.0)
        .my(4.0)
        .gap(8.0)
        .items_start()
        .fill(paint.red_back)
        .child(el().pt(1.0).shrink().child(icon(Icon::Cross, paint.red)))
        .child(inside.child(el().key("room").h(12.0)).child(advice(state, paint, test).key("advice")))
}

/// A line of code; `wrong` is the part of it to underline.
pub fn coloured(paint: Paint, code: &str, parts: &[(usize, usize, Part)], opacity: f32, wrong: Option<Range<usize>>) -> El {
    let mut spans: Vec<_> = parts
        .iter()
        .map(|(start, end, part)| {
            Span::new(*start, *end).color(match part {
                Part::Word => paint.word,
                Part::Text => paint.text,
                Part::Call => paint.call,
                Part::Remark => paint.faint,
            })
        })
        .collect();
    spans.extend(wrong.map(|wrong| Span { underline: Some(paint.red), ..Span::new(wrong.start, wrong.end) }));
    let line = rich(if code.is_empty() { " ".to_owned() } else { code.to_owned() }, spans).font(MONO.lh(20.0)).color(paint.ink);
    line.opacity(opacity)
}

fn code(state: &State, paint: Paint, test: &Test, wide: f32) -> El {
    let Some(source) = state.sources.get(&test.listed.file) else {
        return col().padding(16.0).child(label(
            if state.opened.is_some() { "The code of this run was not kept" } else { "The file cannot be read" },
            BODY,
            paint.faint,
        ));
    };
    let now = state.now(test);
    let mut took: HashMap<u32, (f64, f64)> = HashMap::new();
    for step in test.steps.iter().filter(|step| step.parent == 0) {
        let Some(line) = step.line else { continue };
        let line = took.entry(line).or_insert((0.0, 0.0));
        *line = (line.0 + step.duration.unwrap_or(now - step.start), test.after(step, now));
    }
    let failed = test.failed_step().filter(|_| test.status.is_bad());
    let stopped = failed.and_then(|step| step.line).or(test.errors.first().and_then(|error| test.line_of(error)));
    let here = state.at.and_then(|at| test.step_at(at - 0.01)).and_then(|step| step.line);
    let last = test.steps.iter().filter_map(|step| step.line).max();
    let later = left_over(state, test).len();
    let wrong = state.fix(test).and_then(|fix| {
        let from = source.text[..fix.at.start].rfind('\n').map_or(0, |end| end + 1);
        let line = source.text[..from].lines().count() as u32 + 1;
        (Some(line) == stopped).then(|| fix.at.start - from..fix.at.end - from)
    });
    let mut list = col().w_full().py(8.0);
    let mut passed_by = 0;
    for (at, line) in source.text.lines().enumerate() {
        let number = at as u32 + 1;
        let has_failed = stopped == Some(number) && test.status.is_bad();
        let is_later =
            stopped.is_some_and(|stopped| number > stopped) && last.is_some_and(|last| number > last) && passed_by < later;
        if is_later && line.trim().starts_with("await ") {
            passed_by += 1;
        }
        let time = took.get(&number).copied();
        let mut shown = row()
            .w_full()
            .min_h(22.0)
            .items_start()
            .py(1.0)
            .child(el().w(48.0).shrink().pr(14.0).child(row().w_full().justify_end().child(label(
                number.to_string(),
                MONO.lh(20.0),
                paint.faint,
            ))))
            .child(
                coloured(
                    paint,
                    line,
                    &source.colours[at],
                    if is_later { 0.8 } else { 1.0 },
                    wrong.clone().filter(|_| has_failed),
                )
                .w((wide - 48.0 - 66.0).max(60.0))
                .shrink()
                .wrap_anywhere(),
            )
            .child(row().w(66.0).shrink().pr(14.0).justify_end().child(label(
                time.map_or_else(String::new, |(took, _)| words::time(took)),
                SMALL.lh(20.0),
                if has_failed { paint.red } else { paint.faint },
            )));
        if has_failed {
            shown = shown.fill(paint.red_back);
        } else if here == Some(number) {
            shown = shown.fill(paint.up);
        }
        let key = if number == stopped.unwrap_or(test.listed.line) { "code-here".to_owned() } else { format!("line-{number}") };
        shown = match time {
            Some((_, end)) => shown
                .key(key)
                .role("button")
                .label(line.trim())
                .hover_fill(paint.up)
                .on_press(move |state: &mut State| state.at = Some(end)),
            None => shown.key(key),
        };
        list = list.child(shown);
        if has_failed {
            list = list.child(
                col()
                    .key("code-failure")
                    .w_full()
                    .pl(48.0)
                    .pr(14.0)
                    .pt(8.0)
                    .pb(12.0)
                    .gap(8.0)
                    .child(text(sentence(state, test)).font(BODY.lh(18.0)).color(paint.ink).wrap_anywhere().selectable(true))
                    .child(advice(state, paint, test)),
            );
        }
    }
    list
}
