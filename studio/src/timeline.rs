//! What happened when: the steps, the screen and the requests over the time of the test.

use rune::{Cursor, El, SurfaceFit, TextStyle, col, el, row, text};

use crate::{
    model::{Look, Status, Test},
    state::State,
    ui::{Paint, SMALL, label},
    words,
};

/// The width of a step that took next to no time.
const NARROW: f32 = 2.0;
const NAMES: f32 = 72.0;
const RULER: f32 = 24.0;
const STEPS: f32 = 28.0;
const SCREEN: f32 = 60.0;
const PICTURE: f32 = 50.0;
/// Of a terminal, in such a picture.
const LINES: usize = 6;
const REQUEST: f32 = 5.0;
const ROWS: usize = 6;

/// Marks are this far apart, in milliseconds.
fn stride(total: f64) -> f64 {
    let sizes = (0..8).flat_map(|power| [1.0, 2.0, 5.0].map(|size| size * 10f64.powi(power)));
    sizes.into_iter().find(|size| total / size <= 9.0).unwrap_or(total)
}

fn mark(at: f64, stride: f64) -> String {
    if stride < 200.0 && at < 1000.0 {
        return format!("{at:.0}ms");
    }
    if stride < 100.0 {
        return format!("{:.2}s", at / 1000.0);
    }
    if stride < 1000.0 { format!("{:.1}s", at / 1000.0) } else { format!("{:.0}s", at / 1000.0) }
}

/// The lanes and how high they are.
pub fn view(state: &State, paint: Paint, test: &Test, wide: f32) -> (El, f32) {
    let now = state.now(test);
    let total = now.max(10.0);
    let room = (wide - NAMES - 8.0).max(100.0);
    let place = |at: f64| (at / total) as f32 * room;
    let rows = rows(test);
    let deep = rows.iter().max().map_or(0, |row| row + 1);
    let network = if deep == 0 { 0.0 } else { (deep as f32 * REQUEST + 14.0).max(30.0) };
    let screen = if test.frames.is_empty() { 0.0 } else { SCREEN };
    let high = 1.0 + RULER + STEPS + screen + network + 6.0;

    let mut lanes = el().key("lanes").size(wide - NAMES, high - 1.0).absolute(NAMES, 1.0);
    let stride = stride(total);
    let mut at = 0.0;
    while at <= total && place(at) < room - 28.0 {
        lanes = lanes.child(label(mark(at, stride), SMALL, paint.faint).absolute(place(at), 4.0));
        at += stride;
    }
    let failed = test.failed_step().filter(|_| test.status != Status::Passed);
    let mut last = f32::MIN;
    for step in test.steps.iter().filter(|step| step.parent == 0) {
        let w = (place(step.end(now)) - place(step.start) - 1.5).max(NARROW);
        let has_failed = step.error.is_some();
        // Of a thousand short ones, most would lie on each other.
        if w <= NARROW && !has_failed && place(step.start) < last + NARROW {
            continue;
        }
        last = place(step.start);
        let said = state.plain(test, step);
        let shown = match words::locator(&step.title) {
            _ if !has_failed => said.clone(),
            locator => {
                format!("Waiting for {}", words::plain(&format!("page.{locator}.wait()"), None).trim_start_matches("Wait "))
            }
        };
        let mut bar = el()
            .key(format!("bar-{}", step.id))
            .size(w, 20.0)
            .absolute(place(step.start), RULER + 4.0)
            .center_y()
            .radius(3.0)
            .fill(if has_failed { paint.wait } else { paint.bar })
            .help(format!("{said}  {}", words::time(step.duration.unwrap_or(now - step.start))));
        if w > 44.0 {
            let ink = if has_failed { paint.red } else { paint.ink };
            bar = bar.child(label(shown, SMALL, ink).absolute(7.0, 2.0).w(w - 12.0));
        }
        lanes = lanes.child(bar);
    }
    if screen > 0.0 {
        lanes = film(state, paint, test, lanes, total, room, failed.map(|step| step.start));
    }
    for (request, row) in test.requests.iter().zip(&rows) {
        let w = (place(request.start + request.duration) - place(request.start)).max(3.0);
        lanes = lanes.child(
            el().size(w, 3.0)
                .absolute(place(request.start), RULER + STEPS + screen + 8.0 + *row as f32 * REQUEST)
                .radius(1.5)
                .fill(if request.is_bad { paint.red } else { paint.bar })
                .help(request.what.clone()),
        );
    }
    let head = place(state.at.unwrap_or(now).clamp(0.0, total));
    lanes = lanes
        .child(el().size(1.5, high - 17.0).absolute(head - 0.75, 16.0).fill(paint.yellow).a11y_hidden())
        .child(el().size(10.0, 10.0).absolute(head - 5.0, 13.0).radius(5.0).fill(paint.yellow).a11y_hidden());
    let grip = el()
        .key("playhead")
        .role("slider")
        .label("Playhead")
        .range_value(state.at.unwrap_or(now), 0.0, total)
        .size(room, high - 1.0)
        .absolute(0.0, 0.0)
        .cursor(Cursor::ResizeEw)
        .on_drag(move |state: &mut State, drag, _| {
            let at = f64::from((drag.x / room).clamp(0.0, 1.0)) * total;
            state.at = Some(at);
        });

    let name =
        |said: &str, top: f32, high: f32| row().h(high).absolute(16.0, top).center_y().child(label(said, SMALL, paint.soft));
    let line = |top: f32| el().size(wide, 1.0).absolute(0.0, top).fill(paint.line);
    let mut whole = el()
        .key("timeline")
        .size(wide, high)
        .shrink()
        .corners([0.0, 0.0, 10.0, 10.0])
        .fill(paint.panel)
        .child(line(0.0))
        .child(line(RULER));
    whole = whole.child(name("Steps", 1.0 + RULER, STEPS));
    if screen > 0.0 {
        whole = whole.child(line(RULER + STEPS)).child(name("Screen", 1.0 + RULER + STEPS, 24.0));
    }
    if network > 0.0 {
        whole = whole.child(line(RULER + STEPS + screen)).child(name("Network", 1.0 + RULER + STEPS + screen, 24.0));
    }
    (whole.child(lanes.child(grip)), high)
}

/// Puts requests that overlap into different rows.
fn rows(test: &Test) -> Vec<usize> {
    let mut ends = [f64::MIN; ROWS];
    let place = |request: &crate::model::Request| {
        let free = ends.iter().position(|end| *end <= request.start).unwrap_or(ROWS - 1);
        ends[free] = ends[free].max(request.start + request.duration);
        free
    };
    test.requests.iter().map(place).collect()
}

fn film(state: &State, paint: Paint, test: &Test, lanes: El, total: f64, room: f32, failed: Option<f64>) -> El {
    let widest = |look: &Look| match look {
        Look::Picture { size, .. } => (PICTURE * size[0] / size[1]).clamp(20.0, 96.0),
        Look::Text(_) => 84.0,
    };
    let wide = test.frames.iter().map(|frame| widest(&frame.look)).fold(20.0, f32::max);
    let count = ((room / (wide + 1.0)) as usize).max(1);
    let wide = room / count as f32 - 1.0;
    let mut lanes = lanes;
    for at in 0..count {
        let left = at as f32 * (wide + 1.0);
        let time = f64::from((left + wide / 2.0) / room) * total;
        let until = f64::from((left + wide) / room) * total;
        let Some(frame) = test.frame_at(time).or_else(|| test.frame_at(until)).map(|at| &test.frames[at]) else {
            continue;
        };
        let mut shown = el()
            .key(format!("film-{at}"))
            .size(wide, PICTURE)
            .absolute(left, RULER + STEPS + 5.0)
            .radius(2.0)
            .fill(paint.stage)
            .a11y_hidden();
        match &frame.look {
            Look::Text(said) => {
                // Before a program prints there is nothing to see.
                let Some(said) = last_words(said, ((wide - 8.0) / 3.4) as usize) else { continue };
                shown = shown.border(1.0, paint.line).child(
                    col()
                        .size(wide, PICTURE)
                        .padding(4.0)
                        .child(text(said).font(TextStyle::new(5.5, 400.0).mono().lh(7.0)).color(paint.soft).max_lines(LINES)),
                );
            }
            look => {
                if let Some(image) = state.small(look) {
                    shown = shown.pixels_fit(image.pixels(), SurfaceFit::Fill);
                }
                // Over the picture, as a white page has no edge of its own.
                shown = shown.child(el().size(wide, PICTURE).absolute(0.0, 0.0).radius(2.0).border(1.0, paint.line));
            }
        }
        if failed.is_some_and(|failed| time > failed) {
            shown = shown.opacity(0.5);
        }
        lanes = lanes.child(shown);
    }
    lanes
}

/// The end of what a terminal shows, as much as fits into a small picture of it.
fn last_words(said: &str, columns: usize) -> Option<String> {
    let lines: Vec<_> = said.trim_end().lines().collect();
    let last = &lines[lines.len().saturating_sub(LINES)..];
    let fitting = last.iter().map(|line| line.chars().take(columns).collect::<String>());
    (!lines.is_empty()).then(|| fitting.collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_round_and_not_too_many() {
        assert_eq!((stride(118.0), stride(3259.0), stride(61_000.0)), (20.0, 500.0, 10_000.0));
        assert_eq!((mark(40.0, 20.0), mark(500.0, 500.0), mark(2000.0, 1000.0)), ("40ms".into(), "0.5s".into(), "2s".into()));
    }

    #[test]
    fn a_small_picture_of_a_terminal_shows_its_last_lines() {
        assert_eq!(last_words("\n  \n", 10), None);
        assert_eq!(last_words("Overwrite? yes\nWrote\n\n", 10).as_deref(), Some("Overwrite?\nWrote"));
        assert_eq!(last_words("1\n2\n3\n4\n5\n6\n7", 10).as_deref(), Some("2\n3\n4\n5\n6\n7"));
    }
}
