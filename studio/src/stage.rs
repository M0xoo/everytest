//! The screen as it was where the playhead stands.

use everytest_protocol::event::Seen;
use rune::{Cursor, El, ScrollSpec, SurfaceFit, col, el, text};

use crate::{
    model::{Look, Status, Test},
    recorder,
    state::State,
    ui::{BODY, MONO, Paint, SMALL, label},
    words,
};

pub fn view(state: &State, paint: Paint, test: &Test, wide: f32, high: f32) -> El {
    let stage = col().key("stage").size(wide, high).shrink().center().fill(paint.stage);
    let last = test.frames.len().checked_sub(1);
    // An earlier run may have the screen of its end only, which is not how it looked before.
    let first = last.filter(|_| state.opened.is_none()).map(|_| 0);
    let Some(at) = state.at.map_or(last, |at| test.frame_at(at).or(first)) else {
        let said = match test.status {
            Status::New if state.opened.is_some() => "It did not run",
            Status::New => "Run it to see what it does",
            Status::Waiting | Status::Running => "Starting…",
            Status::Stopped => "The run was stopped here",
            Status::Skipped => "It was skipped",
            Status::Passed | Status::Failed | Status::Aside if state.opened.is_some() && !test.steps.is_empty() => {
                "No picture of it was kept"
            }
            Status::Passed | Status::Failed | Status::Aside => "It shows nothing on a screen",
        };
        return stage.child(label(said, BODY, paint.faint));
    };
    let is_last = at + 1 == test.frames.len();
    match &test.frames[at].look {
        Look::Text(said) => stage.child(terminal(paint, said, wide, high)),
        look @ Look::Picture { size, .. } => {
            let (room_wide, room_high) = ((wide - 64.0).max(40.0), (high - 64.0).max(40.0));
            // Not larger than it was, as far as is known.
            let css = test.seen.as_ref().and_then(|seen| seen.size).map_or(size[0], |size| size[0] as f32);
            let scale = (room_wide / size[0]).min(room_high / size[1]).min(css / size[0]);
            let (w, h) = (size[0] * scale, size[1] * scale);
            let radius = if size[1] > size[0] * 1.5 { 26.0f32.min(w * 0.08) } else { 8.0 };
            let mut screen = el().key("screen").size(w, h).shrink().radius(radius).shadow(16.0, 48.0, paint.shade);
            let picture = |image: &rune::Image| {
                el().size(w, h).absolute(0.0, 0.0).radius(radius).pixels_fit(image.pixels(), SurfaceFit::Fit)
            };
            if let Some(small) = state.small(look) {
                screen = screen.child(picture(&small).a11y_hidden());
            }
            if let Some(large) = state.large(look) {
                screen = screen.child(picture(&large).role("img").label("The screen"));
            }
            screen = screen.child(el().size(w, h).absolute(0.0, 0.0).radius(radius).border(1.0, paint.line).a11y_hidden());
            if let Some(seen) = test.seen.as_ref().filter(|_| is_last) {
                screen = match &state.recording {
                    Some(recording) => recorder::marks(paint, recording, seen, screen, w, wide - 24.0),
                    None => marks(state, paint, test, seen, screen, w, wide - 24.0),
                };
            }
            stage.child(screen)
        }
    }
}

fn terminal(paint: Paint, said: &str, wide: f32, high: f32) -> El {
    let lines = said.lines().count().max(1);
    let widest = said.lines().map(|line| line.chars().count()).max().unwrap_or_default();
    let w = (widest as f32 * 7.3 + 40.0).clamp(360.0, 760.0).min((wide - 48.0).max(40.0));
    let h = (lines as f32 * 18.0 + 36.0).clamp(160.0, 480.0).min((high - 48.0).max(40.0));
    col()
        .key("screen")
        .role("group")
        .label("The terminal")
        .size(w, h)
        .shrink()
        .padding(18.0)
        .radius(10.0)
        .fill(paint.panel)
        .border(1.0, paint.line)
        .shadow(16.0, 48.0, paint.shade)
        .child(text(said.to_owned()).font(MONO.lh(18.0)).color(paint.ink).selectable(true))
        .scroll(ScrollSpec::default())
}

/// The box around the element that matters, and what it is called.
fn marks(state: &State, paint: Paint, test: &Test, seen: &Seen, screen: El, w: f32, room: f32) -> El {
    let Some(size) = seen.size else { return screen };
    let scale = w / size[0] as f32;
    let suggested = state.suggested(test);
    let (area, name) = match (state.pointed.filter(|_| state.picks), &suggested) {
        (Some(at), _) => {
            (seen.areas.get(at).copied().flatten(), seen.lines.get(at).map_or_else(String::new, |line| line.trim().to_owned()))
        }
        (None, Some((Some(at), line))) if !state.picks => (seen.areas.get(*at).copied().flatten(), line.trim().to_owned()),
        (None, Some((None, line))) if !state.picks => (seen.similar_areas.first().copied().flatten(), line.trim().to_owned()),
        _ => (None, String::new()),
    };
    let mut screen = screen;
    if state.picks {
        let to_seen = move |x: f32, y: f32| (f64::from(x / scale), f64::from(y / scale));
        let seen_areas = seen.clone();
        screen = screen.child(
            el().key("picking")
                .label("Pick something on the screen")
                .size(w, size[1] as f32 * scale)
                .absolute(0.0, 0.0)
                .cursor(Cursor::Pointer)
                .on_pointer_move_local(move |state: &mut State, event, _| {
                    let (x, y) = to_seen(event.x, event.y);
                    state.pointed = words::at_point(&seen_areas, x, y);
                })
                .on_press(State::pick),
        );
    }
    let Some(area) = area else { return screen };
    let [left, top, wide, high] = area.map(|side| side as f32 * scale);
    let name = match state.copied {
        Some("locator") if !state.picks => format!("{}  copied", words::locate(&name, state.picked, seen).unwrap_or_default()),
        _ => name,
    };
    // The name goes above the element, or below where there is no room above.
    let tag_top = if top > 36.0 { top - 32.0 } else { top + high + 8.0 };
    let tag_wide = (name.chars().count() as f32 * 7.4 + 20.0).min(room);
    // It may be wider than the screen it belongs to.
    let spare = (w - tag_wide).min(0.0) / 2.0;
    let tag_left = (left + wide / 2.0 - tag_wide / 2.0).clamp(spare, (w - tag_wide).max(spare));
    screen
        .child(
            el().key("mark")
                .size(wide + 6.0, high + 6.0)
                .absolute(left - 3.0, top - 3.0)
                .radius(5.0)
                .border(1.5, paint.yellow)
                .fill(paint.yellow.alpha(0.16))
                .a11y_hidden(),
        )
        .child(
            el().key("mark-name")
                .size(tag_wide, 24.0)
                .absolute(tag_left, tag_top)
                .center()
                .radius(6.0)
                .fill(paint.up)
                .shadow(4.0, 14.0, paint.shade)
                .child(label(name, SMALL.mono(), paint.ink)),
        )
}
