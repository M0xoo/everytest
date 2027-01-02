//! What happened when: the steps, the screen and the requests over the time of the test.

use rune::{Cursor, El, SurfaceFit, TextStyle, col, el, row, text};

use crate::{
    model::{Frame, Look, Status, Test},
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
/// The most room for the time before the first step.
const START: f32 = 92.0;

/// Which time is at which place.
#[derive(Clone, Copy)]
struct Scale {
    /// Before it nothing happened, such as while a phone starts.
    first: f64,
    start: f32,
    total: f64,
    room: f32,
}

impl Scale {
    fn new(first: f64, now: f64, room: f32) -> Self {
        let total = now.max(first + 10.0);
        Self { first, start: START.min((first / total) as f32 * room), total, room }
    }

    fn is_cut(&self) -> bool {
        self.start == START
    }

    fn place(&self, at: f64) -> f32 {
        if at < self.first {
            return (at / self.first) as f32 * self.start;
        }
        self.start + ((at - self.first) / (self.total - self.first)) as f32 * (self.room - self.start)
    }

    fn time(&self, place: f32) -> f64 {
        if place < self.start {
            return f64::from(place / self.start) * self.first;
        }
        self.first + f64::from((place - self.start) / (self.room - self.start)) * (self.total - self.first)
    }
}

fn first(test: &Test) -> f64 {
    let steps = test.steps.iter().map(|step| step.start);
    let others = test.frames.iter().map(|frame| frame.at).chain(test.requests.iter().map(|request| request.start));
    steps.chain(others).reduce(f64::min).unwrap_or(0.0).max(0.0)
}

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
    let room = (wide - NAMES - 8.0).max(100.0);
    let scale = Scale::new(first(test), now, room);
    let (total, place) = (scale.total, |at: f64| scale.place(at));
    let rows = rows(test);
    let deep = rows.iter().max().map_or(0, |row| row + 1);
    let network = if deep == 0 { 0.0 } else { (deep as f32 * REQUEST + 14.0).max(30.0) };
    let screen = if test.frames.is_empty() { 0.0 } else { SCREEN };
    let high = 1.0 + RULER + STEPS + screen + network + 6.0;

    let mut lanes = el().key("lanes").size(wide - NAMES, high - 1.0).absolute(NAMES, 1.0);
    let zero = if scale.is_cut() { scale.first } else { 0.0 };
    let stride = stride(total - zero);
    let mut at = 0.0;
    while zero + at <= total && place(zero + at) < room - 28.0 {
        lanes = lanes.child(label(mark(at, stride), SMALL, paint.faint).absolute(place(zero + at), 4.0));
        at += stride;
    }
    if scale.is_cut() {
        let said = format!("Start {}", words::time(scale.first));
        lanes = lanes.child(label(said, SMALL, paint.faint).absolute(0.0, RULER + 6.0).w(START - 8.0));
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
        lanes = film(state, paint, test, lanes, scale, failed.map(|step| step.start));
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
            state.at = Some(scale.time(drag.x.clamp(0.0, room)));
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

fn film(state: &State, paint: Paint, test: &Test, lanes: El, scale: Scale, failed: Option<f64>) -> El {
    let widest = |look: &Look| match look {
        Look::Picture { size, .. } => (PICTURE * size[0] / size[1]).clamp(20.0, 96.0),
        Look::Text(_) => 84.0,
    };
    let wide = test.frames.iter().map(|frame| widest(&frame.look)).fold(20.0, f32::max);
    let room = scale.room;
    let count = ((room / (wide + 1.0)) as usize).max(1);
    let wide = room / count as f32 - 1.0;
    let mut lanes = lanes;
    for at in 0..count {
        let left = at as f32 * (wide + 1.0);
        let time = scale.time(left + wide / 2.0);
        // What comes at the very end is in the last one.
        let until = if at + 1 == count { scale.total } else { scale.time(left + wide) };
        let Some(frame) = frame_of(test, time, until) else { continue };
        let mut shown = el()
            .key(format!("film-{at}"))
            .size(wide, PICTURE)
            .absolute(left, RULER + STEPS + 5.0)
            .radius(2.0)
            .fill(paint.stage)
            .a11y_hidden();
        match &frame.look {
            Look::Text(said) => {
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

/// What the screen shows at `time`, or at `until` if there is nothing to see before, as until a program prints.
fn frame_of(test: &Test, time: f64, until: f64) -> Option<&Frame> {
    let has_something = |frame: &&Frame| !matches!(&frame.look, Look::Text(said) if said.trim().is_empty());
    [time, until].into_iter().find_map(|at| Some(&test.frames[test.frame_at(at)?]).filter(has_something))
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
    use serde_json::json;

    use super::*;

    #[test]
    fn a_program_that_prints_at_the_very_end_is_seen() {
        let listed =
            json!({ "id": "a", "project": "", "file": "a.spec.ts", "line": 1, "titles": ["a"], "plugins": [], "round": 0 });
        let mut test = Test::new(serde_json::from_value(listed).unwrap());
        let frame = |at: f64, said: &str| Frame { at, look: Look::Text(said.into()) };
        test.frames = vec![frame(5.0, "\n\n"), frame(70.0, "Order placed")];
        assert!(frame_of(&test, 30.0, 35.0).is_none());
        assert_eq!(frame_of(&test, 67.0, 74.0).unwrap().at, 70.0);
        assert_eq!(frame_of(&test, 72.0, 74.0).unwrap().at, 70.0);
    }

    #[test]
    fn marks_are_round_and_not_too_many() {
        assert_eq!((stride(118.0), stride(3259.0), stride(61_000.0)), (20.0, 500.0, 10_000.0));
        assert_eq!((mark(40.0, 20.0), mark(500.0, 500.0), mark(2000.0, 1000.0)), ("40ms".into(), "0.5s".into(), "2s".into()));
    }

    #[test]
    fn a_long_start_leaves_the_room_to_the_steps() {
        let phone = Scale::new(520_000.0, 530_000.0, 1092.0);
        assert_eq!((phone.place(0.0), phone.place(520_000.0), phone.place(525_000.0)), (0.0, START, 592.0));
        assert_eq!((phone.time(46.0), phone.time(592.0), phone.time(1092.0)), (260_000.0, 525_000.0, 530_000.0));
        let page = Scale::new(80.0, 1000.0, 1000.0);
        assert!(!page.is_cut() && (page.place(80.0) - 80.0).abs() < 0.01 && (page.place(500.0) - 500.0).abs() < 0.01);
        assert_eq!(Scale::new(0.0, 0.0, 1000.0).place(5.0), 500.0);
    }

    #[test]
    fn a_small_picture_of_a_terminal_shows_its_last_lines() {
        assert_eq!(last_words("\n  \n", 10), None);
        assert_eq!(last_words("Overwrite? yes\nWrote\n\n", 10).as_deref(), Some("Overwrite?\nWrote"));
        assert_eq!(last_words("1\n2\n3\n4\n5\n6\n7", 10).as_deref(), Some("2\n3\n4\n5\n6\n7"));
    }
}
