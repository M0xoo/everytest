//! What plugins that drive apps have in common. A plugin says how to look at a screen and how to touch it; this finds
//! elements by what they say, waits until they can be used, and checks them.

mod check;
mod gesture;
mod lock;
mod matching;
mod named;
mod picture;
mod screen;

use std::{
    future::Future,
    path::{Path, PathBuf},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use everytest_plugin_sdk::{
    Action, ActionKind, END_FILM, ErrorCode, FILM, PluginError, Result, Shot, Typed, Usage, VIEW, View, phases, types_into,
};
pub use gesture::Finger;
use gesture::{Direction, SWIPES_IN, stroke};
pub use lock::Lock;
pub use named::{Named, named};
use picture::Picture;
pub use screen::{Area, Element, Point, Screen, find};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep, sleep_until, timeout_at};

/// How a platform does what every app needs.
pub trait Driver: Send + Sync {
    /// Whether it touches places, so that what moves has to come to rest first.
    const TOUCHES_PLACES: bool = true;
    /// How long a finger moves to scroll to something.
    const SCROLLS_IN: Duration = SWIPES_IN;
    fn look(&self) -> impl Future<Output = Result<Screen>> + Send;
    /// Answers once something happened after `changes`, or after `limit`.
    fn wait(&self, changes: u64, limit: Duration) -> impl Future<Output = Result<()>> + Send;
    /// Answers false when the system did not let the touch begin.
    fn touch(&self, finger: &Finger) -> impl Future<Output = Result<bool>> + Send;
    /// Answers false where two touches do the same.
    fn double_touch(&self, _: &Finger) -> impl Future<Output = Result<bool>> + Send {
        async { Ok(false) }
    }
    /// Takes what is under the finger along, where that is something else than to scroll. Answers as `touch` does.
    fn drag(&self, finger: &Finger) -> impl Future<Output = Result<bool>> + Send {
        self.touch(finger)
    }
    /// Brings an element of the last look into sight at once, or answers false where that takes swipes.
    fn show(&self, _: usize) -> impl Future<Output = Result<bool>> + Send {
        async { Ok(false) }
    }
    /// Waits until the field that has the focus takes keys. The app may move the focus in the meantime.
    fn ready_for_keys(&self) -> impl Future<Output = Result<()>> + Send {
        async { Ok(()) }
    }
    /// Types into what has the focus, as a keyboard would.
    fn type_text(&self, text: &str) -> impl Future<Output = Result<()>> + Send;
    /// Replaces what is in the field that has the focus.
    fn set_text(&self, text: &str) -> impl Future<Output = Result<()>> + Send;
    /// Presses the key that erases a letter so often, or answers false where the text is replaced instead.
    fn erase(&self, _: usize) -> impl Future<Output = Result<bool>> + Send {
        async { Ok(false) }
    }
    /// Puts the keyboard away that is on the screen, or answers false where only the app can.
    fn hide_keyboard(&self) -> impl Future<Output = Result<bool>> + Send;
    fn press(&self, key: &str) -> impl Future<Output = Result<()>> + Send;
    /// How long ago it was last touched.
    fn idle(&self) -> Duration {
        Duration::ZERO
    }
    /// The screen as a PNG.
    fn picture(&self) -> impl Future<Output = Result<Vec<u8>>> + Send;
    /// Films the screen until [`end_film`](Self::end_film). A platform that can has the [`film_actions`].
    fn film(&self, _: Shot) -> impl Future<Output = Result<()>> + Send {
        async { Err(PluginError::invalid("this platform cannot film")) }
    }
    /// What it writes films as.
    fn film_type(&self) -> &'static str {
        "mp4"
    }
    /// Writes what was filmed to `to`, or forgets it.
    fn end_film(&self, _: Option<&Path>) -> impl Future<Output = Result<()>> + Send {
        async { Err(PluginError::invalid("this platform cannot film")) }
    }
}

/// Where a film is written that `stopRecording` or [`END_FILM`] ends, if it is wanted.
pub async fn film_goes_to(action: &str, usage: &Usage, directory: &Path, film_type: &str) -> Result<Option<PathBuf>> {
    let first = usage.args.first().unwrap_or(&Value::Null);
    if action == END_FILM {
        return Ok(first.as_str().map(|path| format!("{path}.{film_type}").into()));
    }
    let path = first["path"].as_str().ok_or_else(|| PluginError::invalid("expected { path }"))?;
    let to = directory.join(format!("{path}.{film_type}"));
    if let Some(folder) = to.parent() {
        tokio::fs::create_dir_all(folder).await.map_err(PluginError::internal)?;
    }
    Ok(Some(to))
}

/// What those two answer then.
pub fn film_went_to(action: &str, to: Option<&Path>) -> Result<Value> {
    if action != END_FILM && !to.is_some_and(Path::exists) {
        return Err(PluginError::invalid("nothing is recorded; begin with startRecording()"));
    }
    Ok(to.map(Path::to_string_lossy).into())
}

/// The actions that [`answer`] knows for a platform that can film.
pub fn film_actions() -> [Action; 4] {
    [
        (FILM, "Film the screen"),
        (END_FILM, "Stop filming, and write the video if there is a path for it"),
        ("startRecording", "Film the screen until `stopRecording`; the option `video` films whole tests"),
        ("stopRecording", "Write the video to { path }, with an extension, and answer the whole path"),
    ]
    .map(|(name, about)| Action { name: name.into(), description: about.into(), kind: ActionKind::Act })
}

const ACTIONS: &[(ActionKind, &str, &str)] = &[
    (ActionKind::Act, "tap", "Tap what was selected, once it can be; { position: { x, y } }"),
    (ActionKind::Act, "click", "The same as tap"),
    (ActionKind::Act, "doubleTap", "Tap it twice"),
    (ActionKind::Act, "longPress", "Hold a finger on it; { duration } in milliseconds"),
    (
        ActionKind::Act,
        "swipe",
        "Move a finger `up`, `down`, `left` or `right` over it, or over the screen; { distance } from 0 to 1",
    ),
    (
        ActionKind::Act,
        "drag",
        "Move a finger from one place to another; { from: { x, y }, to: { x, y }, duration }, as parts of the screen from 0 to 1",
    ),
    (
        ActionKind::Act,
        "tapAt",
        "Tap a place; { x, y, held } as parts of the screen, or of what was selected, or { pixels: true } to count those",
    ),
    (ActionKind::Act, "eraseText", "Remove so many characters from the end of the field that has the focus"),
    (ActionKind::Act, "hideKeyboard", "Put the keyboard away"),
    (ActionKind::Act, "waitUntilStill", "Wait until nothing has moved for { still } milliseconds, for { limit } at most"),
    (ActionKind::Act, "scrollIntoView", "Scroll until it can be seen; { direction: 'down' | 'up' | 'left' | 'right' }"),
    (ActionKind::Act, "fill", "Replace the text of a field"),
    (ActionKind::Act, "clear", "Empty a field"),
    (ActionKind::Act, "type", "Type a text into what has the focus, or into what was selected"),
    (ActionKind::Act, "press", "Press a key such as `Enter` or `Back`"),
    (ActionKind::Act, "screenshot", "A PNG of the screen, or of what was selected, in base64; { path } to write it there"),
    (ActionKind::Read, "textContent", "The text of what was selected, or of the whole screen"),
    (ActionKind::Read, "area", "Where it is: { left, top, right, bottom } as parts of the screen"),
    (ActionKind::Read, "likeness", "How many percent of the screen, or of what was selected, look like the PNG at { path }"),
    (ActionKind::Read, "count", "How many elements match"),
    (ActionKind::Read, "isVisible", "Whether it can be seen right now"),
    (ActionKind::Read, VIEW, "What there is to see"),
    (ActionKind::Read, "outline", "What is on the screen, one element per line"),
    (ActionKind::Select, "getByText", "By the words on it: a part of them in any case, a regular expression, or { exact: true }"),
    (ActionKind::Select, "getByRole", "By its role; { name, exact, checked, selected, disabled }"),
    (ActionKind::Select, "getByLabel", "By its label for accessibility"),
    (ActionKind::Select, "getByPlaceholder", "By the hint of an empty field"),
    (ActionKind::Select, "getByTestId", "By its identifier"),
    (
        ActionKind::Select,
        "matching",
        "The first one that is like { text, id, enabled, below, childOf, index, … }, all as in Maestro",
    ),
    (ActionKind::Select, "filter", "Of the matches, those with { hasText, hasNotText }"),
    (ActionKind::Select, "first", "The first match"),
    (ActionKind::Select, "last", "The last match"),
    (ActionKind::Select, "nth", "The match at a position; negative ones count from the end"),
    (ActionKind::Expect, "toBeVisible", "It can be seen"),
    (ActionKind::Expect, "toBeHidden", "It is not there or cannot be seen"),
    (ActionKind::Expect, "toHaveCount", "So many elements match"),
    (ActionKind::Expect, "toHaveText", "Its text is this, or fits a regular expression"),
    (ActionKind::Expect, "toContainText", "This is a part of its text"),
    (ActionKind::Expect, "toHaveValue", "The field holds this"),
    (ActionKind::Expect, "toBeEnabled", "It can be used"),
    (ActionKind::Expect, "toBeDisabled", "It cannot be used"),
    (ActionKind::Expect, "toBeChecked", "It is checked or switched on"),
    (ActionKind::Expect, "toBeSelected", "It is selected"),
    (ActionKind::Expect, "toBeFocused", "It has the focus"),
];

/// The actions that [`answer`] knows for every platform.
pub fn actions() -> Vec<Action> {
    let action = |(kind, name, about): &(ActionKind, &str, &str)| Action {
        name: (*name).into(),
        description: (*about).into(),
        kind: *kind,
    };
    ACTIONS.iter().map(action).collect()
}

/// What a look came to: the outcome, or why it is not there yet.
pub type Outcome<T> = std::result::Result<T, String>;

/// Events can get lost, and some changes come without one.
const LONGEST_WAIT: Duration = Duration::from_millis(250);
/// Something that has not moved for this long can be hit.
const SCROLLS_WITHIN: Duration = Duration::from_secs(1);
const STILL_FOR: Duration = Duration::from_millis(20);
const KEYBOARD_GOES_WITHIN: Duration = Duration::from_secs(1);
/// A whole screen on which nothing has changed for this long is done with its animations.
const STANDS_FOR: Duration = Duration::from_millis(200);

/// Looks whenever something changes, until `seen` is content.
pub async fn until<T>(driver: &impl Driver, end: Instant, seen: impl Fn(&Screen) -> Result<Outcome<T>>) -> Result<T> {
    let mut last = "the screen did not answer".to_owned();
    // What is waited for, and since when.
    let mut waiting: Option<(&str, Instant)> = None;
    loop {
        let looked = Instant::now();
        let Ok(screen) = timeout_at(end + Duration::from_secs(1), driver.look()).await else {
            return Err(PluginError::timeout(last));
        };
        let screen = screen?;
        match seen(&screen)? {
            Ok(outcome) => {
                if let Some((kind, since)) = waiting {
                    phases::note(kind, None, since, looked - since);
                    phases::note(phases::NOTICE, None, looked, looked.elapsed());
                }
                return Ok(outcome);
            }
            Err(reason) => {
                let kind = hindrance(&reason);
                if waiting.is_none_or(|(before, _)| before != kind) {
                    if let Some((before, since)) = waiting {
                        phases::note(before, None, since, looked - since);
                    }
                    waiting = Some((kind, looked));
                }
                last = reason;
            }
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            if let Some((kind, since)) = waiting {
                phases::note(phases::LIMIT, Some(kind.to_owned()), since, since.elapsed());
            }
            return Err(PluginError::timeout(last));
        }
        driver.wait(screen.changes, left.min(LONGEST_WAIT)).await?;
    }
}

/// Many pages put the keyboard away as soon as they are dragged.
async fn drag_keyboard_away(driver: &impl Driver) -> Result<()> {
    for (across, down) in [(0.0, -0.03), (-0.03, 0.0)] {
        let screen = driver.look().await?;
        let Some(whole) = screen.whole().filter(|_| screen.keyboard.is_some()) else { return Ok(()) };
        let line = gesture::line(whole.at(0.5, 0.5), whole.at(0.5 + across, 0.5 + down), Duration::from_millis(50));
        driver.touch(&line).await?;
        let end = Instant::now() + KEYBOARD_GOES_WITHIN;
        while driver.look().await?.keyboard.is_some() {
            if Instant::now() >= end {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    }
    if driver.look().await?.keyboard.is_none() {
        return Ok(());
    }
    Err(PluginError::invalid("the keyboard stays, as only the app can put it away; tap what does that"))
}

const NOTHING: &str = "nothing on the screen matches";
const DISABLED: &str = " is disabled";
const COVERED: &str = " is covered by another window";

fn nothing() -> String {
    NOTHING.to_owned()
}

/// The kind of phase that a wait for this reason is.
fn hindrance(reason: &str) -> &'static str {
    if reason == NOTHING {
        phases::FIND
    } else if reason.ends_with(DISABLED) {
        phases::ENABLED
    } else if reason.ends_with(COVERED) {
        phases::COVERED
    } else {
        phases::CONDITION
    }
}

/// The one element that is meant. Those out of sight only count if there is no other.
fn only_one(screen: &Screen, usage: &Usage) -> Result<Outcome<usize>> {
    let found = find(screen, &usage.target)?;
    let visible: Vec<_> = found.iter().copied().filter(|element| screen.elements[*element].is_visible).collect();
    let found = if visible.is_empty() { found } else { visible };
    if found.len() > 1 {
        let shown: Vec<_> = found.iter().take(5).map(|element| format!("  {}", screen.describe(*element))).collect();
        let hint = "choose with first(), last() or nth()";
        return Err(PluginError::invalid(format!("{} elements match; {hint}:\n{}", found.len(), shown.join("\n"))));
    }
    Ok(found.first().copied().ok_or_else(nothing))
}

enum Found {
    At(Point, usize),
    OutOfSight(Option<Screen>),
    UnderKeyboard,
}

/// Where to put a finger on what was selected, once that works.
async fn reach<D: Driver>(driver: &D, usage: &Usage, end: Instant) -> Result<Finger> {
    let position = usage.args.iter().find_map(|options| {
        let position = options.get("position")?;
        Some(Point { x: position["x"].as_f64()?, y: position["y"].as_f64()? })
    });
    let mut before = None;
    let mut seen: Option<Screen> = None;
    let mut has_scrolled = false;
    loop {
        let find = |screen: &Screen| {
            let index = match only_one(screen, usage)? {
                Ok(index) => index,
                Err(reason) => return Ok(Err(reason)),
            };
            let element = &screen.elements[index];
            if !element.is_enabled {
                return Ok(Err(format!("{}{DISABLED}", screen.describe(index))));
            }
            let point = match position {
                Some(Point { x, y }) => Point { x: element.area.left + x, y: element.area.top + y },
                None => element.area.middle(),
            };
            if !element.is_visible || element.area.is_empty() {
                return Ok(Ok(Found::OutOfSight(keep::<D>(screen))));
            }
            Ok(match screen.covering(index, point) {
                None => Ok(Found::At(point, index)),
                window if window == screen.keyboard => Ok(Found::UnderKeyboard),
                _ => Err(format!("{}{COVERED}", screen.describe(index))),
            })
        };
        let found = match seen.take().map(|screen| find(&screen)).transpose()? {
            Some(Ok(found)) => found,
            _ => until(driver, end, find).await?,
        };
        match found {
            // Web pages glide to where they scroll, and what is clicked would have moved on by then.
            Found::At(point, element)
                if before.replace(point) == Some(point) || !(D::TOUCHES_PLACES || position.is_some() || has_scrolled) =>
            {
                return Ok(Finger { on: position.is_none().then_some(element), ..Finger::tap(point) });
            }
            Found::At(..) => phases::spend(phases::NOTICE, sleep(STILL_FOR)).await,
            Found::OutOfSight(screen) => {
                has_scrolled = true;
                seen = scroll_to(driver, usage, None, end, screen).await?;
            }
            Found::UnderKeyboard => {
                if !driver.hide_keyboard().await? {
                    scroll_to(driver, usage, None, end, None).await?;
                    continue;
                }
                let is_gone = |screen: &Screen| match screen.keyboard {
                    None => Ok(Ok(())),
                    Some(_) => Ok(Err("the keyboard stays".to_owned())),
                };
                until(driver, end, is_gone).await?;
            }
        }
    }
}

/// Touches as soon as the system lets it, which it may not do while an app starts.
async fn touch(driver: &impl Driver, finger: &Finger, end: Instant) -> Result<()> {
    while !driver.touch(finger).await? {
        refused(end).await?;
    }
    Ok(())
}

/// Taps what was selected, wherever it is by the time the system lets it.
async fn tap(driver: &impl Driver, usage: &Usage, held: Duration, end: Instant) -> Result<Finger> {
    loop {
        let finger = Finger { held, ..reach(driver, usage, end).await? };
        if driver.touch(&finger).await? {
            return Ok(finger);
        }
        refused(end).await?;
    }
}

async fn refused(end: Instant) -> Result<()> {
    if Instant::now() >= end {
        return Err(PluginError::timeout("the system refuses the touch"));
    }
    phases::spend(phases::LOAD, sleep(STILL_FOR)).await;
    Ok(())
}

/// Where scrolling is over at once, what was seen last is still what there is to see.
fn keep<D: Driver>(screen: &Screen) -> Option<Screen> {
    (!D::TOUCHES_PLACES).then(|| screen.clone())
}

/// Swipes until what was selected can be seen, or nothing moves any more. `seen` is what there is to see, and so is the answer, if known.
async fn scroll_to<D: Driver>(
    driver: &D,
    usage: &Usage,
    direction: Option<Direction>,
    end: Instant,
    mut seen: Option<Screen>,
) -> Result<Option<Screen>> {
    let is_in_sight = |screen: &Screen, element: usize| {
        let Element { is_visible, area, .. } = &screen.elements[element];
        let front = screen.covering(element, area.middle());
        *is_visible && !area.is_empty() && (front.is_none() || front != screen.keyboard)
    };
    let mut in_vain = 0;
    let mut is_new = true;
    loop {
        let screen = match seen.take() {
            Some(screen) => screen,
            None => driver.look().await?,
        };
        let found = find(&screen, &usage.target)?;
        if found.iter().any(|element| is_in_sight(&screen, *element)) {
            return Ok(keep::<D>(&screen));
        }
        let soon = end.min(Instant::now() + SCROLLS_WITHIN);
        if std::mem::take(&mut is_new)
            && let Some(element) = found.first()
            && driver.show(*element).await?
        {
            // The app may still be at it when something has changed: a swipe on top of it would go too far.
            let shown = |now: &Screen| {
                let is_shown = find(now, &usage.target)?.iter().any(|element| is_in_sight(now, *element));
                Ok(if is_shown { Ok(keep::<D>(now)) } else { Err("it is not in sight yet".to_owned()) })
            };
            match until(driver, soon, shown).await {
                Ok(now) => return Ok(now),
                Err(PluginError { code: ErrorCode::Timeout, .. }) => continue,
                Err(error) => return Err(error),
            }
        }
        let is_scroller = |index: &usize| screen.elements[*index].is_scrollable && screen.elements[*index].is_visible;
        let around = found.first().and_then(|element| screen.around(*element).find(is_scroller));
        let size = |index: &usize| {
            let area = screen.elements[*index].area;
            (area.right - area.left) * (area.bottom - area.top)
        };
        let largest = || (0..screen.elements.len()).filter(is_scroller).max_by(|a, b| size(a).total_cmp(&size(b)));
        let Some(scroller) = around.or_else(largest) else {
            // An app that just opened a screen may not have drawn it yet.
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(PluginError::timeout(format!("{}, and nothing there scrolls", nothing())));
            }
            driver.wait(screen.changes, left.min(LONGEST_WAIT)).await?;
            continue;
        };
        let area = screen.above_keyboard(screen.elements[scroller].area);
        let towards = found.first().map(|element| Direction::towards(&area, &screen.elements[*element].area));
        // What is further down comes up when the finger moves up.
        let finger = direction.or(towards).unwrap_or(Direction::Down).opposite();
        touch(driver, &stroke(&area, finger, if D::TOUCHES_PLACES { 0.6 } else { 0.9 }, D::SCROLLS_IN), end).await?;
        // An app that is busy moves later, and one swipe can be lost to a keyboard that just came up.
        let soon = end.min(Instant::now() + SCROLLS_WITHIN);
        let moved = until(driver, soon, |now| {
            let is_same = now.elements == screen.elements && now.above_keyboard(area) == area;
            Ok(if is_same { Err("nothing moved".to_owned()) } else { Ok(now.clone()) })
        });
        match moved.await {
            Ok(now) => (in_vain, seen) = (0, Some(now)),
            Err(PluginError { code: ErrorCode::Timeout, .. }) => in_vain += 1,
            Err(error) => return Err(error),
        }
        if in_vain == 2 || Instant::now() >= end {
            return Err(PluginError::timeout(format!("{}, and there is no more to scroll", nothing())));
        }
    }
}

fn place(told: &Value) -> Result<(f64, f64)> {
    let side = |name: &str| told[name].as_f64().ok_or_else(|| PluginError::invalid("a place needs { x, y }"));
    Ok((side("x")?, side("y")?))
}

/// What there is to see when a test fails.
pub async fn view(driver: &impl Driver, title: &str) -> Result<View> {
    let screen = driver.look().await?;
    let app = if screen.title.is_empty() { String::new() } else { format!(": {}", screen.title) };
    let (lines, areas) = screen.lines().into_iter().unzip();
    let end = |side: fn(&Area) -> f64| screen.windows.iter().map(side).fold(0.0, f64::max);
    let size = [end(|window| window.right), end(|window| window.bottom)];
    Ok(View { title: format!("{title}{app}"), lines, areas, size: Some(size).filter(|[width, _]| *width > 0.0) })
}

/// Answers an action that [`actions`] lists.
pub async fn answer(driver: &impl Driver, action: &str, usage: &Usage, directory: &std::path::Path) -> Result<Value> {
    let is_act = ACTIONS.iter().any(|(kind, name, _)| *name == action && *kind == ActionKind::Act);
    let whole = match action {
        "screenshot" | FILM | END_FILM => phases::EVIDENCE,
        _ if is_act => phases::INPUT,
        _ => phases::ENGINE,
    };
    phases::spend(whole, perform(driver, action, usage, directory)).await
}

async fn perform<D: Driver>(driver: &D, action: &str, usage: &Usage, directory: &std::path::Path) -> Result<Value> {
    let first = usage.args.first().unwrap_or(&Value::Null);
    // What was there in the meantime counts as well.
    let since_touch = usage.args.last().is_some_and(|options| options["sinceTouch"] == true);
    let gone_by = if since_touch { driver.idle() } else { Duration::ZERO };
    let end = Instant::now() + Duration::from_millis(usage.timeout).saturating_sub(gone_by);
    let text = || first.as_str().ok_or_else(|| PluginError::invalid("expected a text"));
    let has_target = !usage.target.is_empty();
    match action {
        "tap" | "click" => drop(tap(driver, usage, Duration::ZERO, end).await?),
        "doubleTap" => {
            let mut finger = reach(driver, usage, end).await?;
            if !driver.double_touch(&finger).await? {
                if !driver.touch(&finger).await? {
                    refused(end).await?;
                    finger = tap(driver, usage, Duration::ZERO, end).await?;
                }
                touch(driver, &finger, end).await?;
            }
        }
        "longPress" => {
            let duration = Duration::from_millis(first["duration"].as_u64().unwrap_or(600));
            tap(driver, usage, duration, end).await?;
        }
        "tapAt" => {
            let (x, y) = place(first)?;
            let area = || {
                until(driver, end, |screen| {
                    if has_target {
                        return Ok(only_one(screen, usage)?.map(|element| screen.elements[element].area));
                    }
                    Ok(screen.whole().ok_or_else(nothing))
                })
            };
            let mut seen = area().await?;
            while has_target && Instant::now() < end {
                sleep(STILL_FOR).await;
                let now = area().await?;
                if std::mem::replace(&mut seen, now) == now {
                    break;
                }
            }
            let point = match first["pixels"] == true {
                true => Point { x: seen.left + x, y: seen.top + y },
                false => seen.at(x, y),
            };
            let after = |name: &str| Duration::from_millis(first[name].as_u64().unwrap_or_default());
            let finger = Finger { held: after("held"), ..Finger::tap(point) };
            let mut next = Instant::now();
            // What is there may be something else after the first.
            for _ in 0..first["times"].as_u64().unwrap_or(1) {
                sleep_until(next).await;
                let begun = Instant::now();
                touch(driver, &finger, end).await?;
                next = (begun + after("apart")).max(Instant::now() + after("rest"));
            }
        }
        "drag" => {
            let (from, to) = (place(&first["from"])?, place(&first["to"])?);
            let duration = Duration::from_millis(first["duration"].as_u64().unwrap_or(400));
            let whole = until(driver, end, |screen| Ok(screen.whole().ok_or_else(nothing))).await?;
            let start =
                match has_target {
                    true => {
                        until(driver, end, |screen| {
                            Ok(only_one(screen, usage)?.map(|element| screen.elements[element].area.middle()))
                        })
                        .await?
                    }
                    false => whole.at(from.0, from.1),
                };
            // One that starts on an element only keeps to its direction.
            let goal = whole.at(to.0, to.1);
            let goal = match has_target {
                true if from.0 == to.0 => Point { x: start.x, ..goal },
                true => Point { y: start.y, ..goal },
                false => goal,
            };
            let line = gesture::line(start, goal, duration);
            while !driver.drag(&line).await? {
                refused(end).await?;
            }
        }
        "eraseText" => {
            let count = first.as_u64().and_then(|count| usize::try_from(count).ok()).unwrap_or(usize::MAX);
            driver.ready_for_keys().await?;
            let screen = driver.look().await?;
            let text = &screen.focused().ok_or_else(|| PluginError::invalid("nothing has the focus"))?.text;
            let length = text.chars().count();
            if !driver.erase(if count == usize::MAX { length } else { count }).await? {
                driver.set_text(&text.chars().take(length.saturating_sub(count)).collect::<String>()).await?;
            }
        }
        "hideKeyboard" => {
            if !driver.hide_keyboard().await? {
                drag_keyboard_away(driver).await?;
            }
        }
        "waitUntilStill" => {
            let limit = Instant::now() + Duration::from_millis(first["limit"].as_u64().unwrap_or(15_000));
            let still = first["still"].as_u64().map_or(STANDS_FOR, Duration::from_millis);
            let mut before = driver.look().await?;
            let mut since = Instant::now();
            while since.elapsed() < still && Instant::now() < limit {
                // Something that changes ends this early.
                driver.wait(before.changes, still.saturating_sub(since.elapsed())).await?;
                let now = driver.look().await?;
                if now.elements != before.elements {
                    since = Instant::now();
                }
                before = now;
            }
        }
        "swipe" => {
            let direction = Direction::parse(text()?)?;
            let distance = usage.args.get(1).and_then(|options| options["distance"].as_f64()).unwrap_or(0.6);
            let area = |screen: &Screen| -> Result<Outcome<Area>> {
                if has_target {
                    return Ok(only_one(screen, usage)?.map(|element| screen.elements[element].area));
                }
                if D::TOUCHES_PLACES {
                    return Ok(screen.whole().map(|area| screen.above_keyboard(area)).ok_or_else(nothing));
                }
                Ok(screen
                    .elements
                    .iter()
                    .find(|element| element.window + 1 == screen.windows.len() || element.window == 0)
                    .map(|element| element.area)
                    .ok_or_else(nothing))
            };
            let stroke = stroke(&until(driver, end, area).await?, direction, distance.clamp(0.0, 1.0), SWIPES_IN);
            touch(driver, &stroke, end).await?;
        }
        "scrollIntoView" => {
            let direction = first["direction"].as_str().map(Direction::parse).transpose()?;
            scroll_to(driver, usage, direction, end, None).await?;
        }
        "fill" | "clear" | "type" => {
            let text = if action == "clear" { "" } else { text()? };
            let is_secret = if has_target {
                focus(driver, usage, end, action == "type", Some(text)).await?
            } else {
                if action == "type" {
                    driver.ready_for_keys().await?;
                }
                let screen = driver.look().await?;
                let mut focused = screen.elements.iter().filter(|element| element.is_focused).peekable();
                // Nobody knows about a field that cannot be seen.
                let is_secret = focused.peek().is_none() || focused.any(|element| element.is_secret);
                types_into(text, is_secret);
                is_secret
            };
            if action == "type" {
                driver.type_text(text).await?
            } else {
                driver.set_text(text).await?
            }
            if action != "clear" {
                return Ok(json!(Typed { is_secret }));
            }
        }
        "press" => {
            if has_target {
                focus(driver, usage, end, true, None).await?;
            }
            driver.press(text()?).await?;
        }
        "screenshot" => {
            let picture = picture(driver, usage, end).await?;
            if let Some(path) = first["path"].as_str() {
                let path = directory.join(PathBuf::from(path));
                if let Some(folder) = path.parent() {
                    tokio::fs::create_dir_all(folder).await.map_err(PluginError::internal)?;
                }
                tokio::fs::write(&path, &picture).await.map_err(PluginError::internal)?;
            }
            return Ok(STANDARD.encode(picture).into());
        }
        "likeness" => {
            let path = directory.join(first["path"].as_str().ok_or_else(|| PluginError::invalid("expected { path }"))?);
            let before = tokio::fs::read(&path).await;
            let before = before.map_err(|error| PluginError::invalid(format!("cannot read {}: {error}", path.display())))?;
            let (before, now) = (Picture::read(&before)?, Picture::read(&picture(driver, usage, end).await?)?);
            if (before.width, before.height) != (now.width, now.height) {
                let size = |picture: &Picture| format!("{}x{}", picture.width, picture.height);
                return Err(PluginError::invalid(format!("the picture is {}, and this is {}", size(&before), size(&now))));
            }
            return Ok(now.likeness(&before).into());
        }
        FILM | "startRecording" => driver.film(serde_json::from_value(first.clone()).unwrap_or_default()).await?,
        "stopRecording" | END_FILM => {
            let to = film_goes_to(action, usage, directory, driver.film_type()).await?;
            driver.end_film(to.as_deref()).await?;
            return film_went_to(action, to.as_deref());
        }
        "textContent" if has_target => {
            let said = |screen: &Screen| Ok(only_one(screen, usage)?.map(|element| screen.text_of(element)));
            return Ok(until(driver, end, said).await?.into());
        }
        "textContent" => {
            let screen = driver.look().await?;
            let texts = screen.elements.iter().filter(|element| element.is_visible).map(Element::shown);
            return Ok(texts.filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n").into());
        }
        "area" => {
            let area = |screen: &Screen| {
                Ok(only_one(screen, usage)?.and_then(|element| {
                    let (whole, element) = (screen.whole().ok_or_else(nothing)?, &screen.elements[element]);
                    let area = element.whole.unwrap_or(element.area);
                    let across = |x: f64| (x - whole.left) / (whole.right - whole.left);
                    let down = |y: f64| (y - whole.top) / (whole.bottom - whole.top);
                    Ok(json!({
                        "left": across(area.left), "top": down(area.top), "right": across(area.right), "bottom": down(area.bottom),
                    }))
                }))
            };
            return until(driver, end, area).await;
        }
        "count" => return Ok(find(&driver.look().await?, &usage.target)?.len().into()),
        "isVisible" => {
            let screen = driver.look().await?;
            return Ok(find(&screen, &usage.target)?.iter().any(|element| screen.elements[*element].is_visible).into());
        }
        "outline" => return Ok(driver.look().await?.outline().join("\n").into()),
        "toBeHidden" if first["for"].is_u64() && !usage.not => {
            let quiet = Duration::from_millis(first["for"].as_u64().unwrap_or_default());
            let is_there = |screen: &Screen| -> Result<bool> {
                Ok(find(screen, &usage.target)?.iter().any(|element| screen.elements[*element].is_visible))
            };
            loop {
                let hidden = |screen: &Screen| Ok(if is_there(screen)? { Err("it can be seen".to_owned()) } else { Ok(()) });
                until(driver, end, hidden).await?;
                // It may only just be about to come.
                let soon = Instant::now() + quiet.saturating_sub(driver.idle());
                let comes = |screen: &Screen| Ok(if is_there(screen)? { Ok(()) } else { Err(nothing()) });
                match until(driver, soon, comes).await {
                    Err(PluginError { code: ErrorCode::Timeout, .. }) => break,
                    outcome => outcome?,
                }
            }
        }
        matcher => {
            let check = check::matcher(matcher, usage)?;
            until(driver, end, |screen| {
                let check::Seen { pass, expected, received } = check(screen)?;
                let not = if usage.not { "not " } else { "" };
                Ok(if pass == usage.not { Err(format!("Expected: {not}{expected}\nReceived: {received}")) } else { Ok(()) })
            })
            .await?;
        }
    }
    Ok(Value::Null)
}

/// A PNG of the screen, or of what was selected.
async fn picture(driver: &impl Driver, usage: &Usage, end: Instant) -> Result<Vec<u8>> {
    if usage.target.is_empty() {
        return driver.picture().await;
    }
    let areas = |screen: &Screen| {
        Ok(only_one(screen, usage)?.and_then(|element| Ok((screen.elements[element].area, screen.whole().ok_or_else(nothing)?))))
    };
    let (area, whole) = until(driver, end, areas).await?;
    Picture::read(&driver.picture().await?)?.part(&area, &whole)?.write()
}

/// Gives the focus to the selected field, which still has it once it is ready for keys if there are to be any. Answers
/// whether that field hides what is typed, and says so about `text` as soon as the field is there.
async fn focus(driver: &impl Driver, usage: &Usage, end: Instant, for_keys: bool, text: Option<&str>) -> Result<bool> {
    let focused_in = |screen: &Screen, element: usize| {
        let mut focused = screen.elements.iter().enumerate().filter(|(_, inner)| inner.is_focused);
        let is_in = |inner| inner == element || screen.around(inner).any(|outer| outer == element);
        focused.find(|(inner, _)| is_in(*inner)).map(|(_, field)| field.is_secret)
    };
    let mut is_ready = !for_keys;
    let mut is_told = false;
    let mut tell = |screen: &Screen, element: usize| {
        let Some(text) = text.filter(|_| !is_told) else { return };
        let field = &screen.elements[element];
        // Of one that only has the field in it, the focus says which that is.
        let known = focused_in(screen, element).or_else(|| (field.is_editable || field.is_secret).then_some(field.is_secret));
        if let Some(is_secret) = known {
            is_told = true;
            types_into(text, is_secret);
        }
    };
    loop {
        let screen = driver.look().await?;
        if let Ok(element) = only_one(&screen, usage)? {
            tell(&screen, element);
        }
        if let Some(is_secret) = only_one(&screen, usage)?.ok().and_then(|element| focused_in(&screen, element)) {
            if is_ready {
                return Ok(is_secret);
            }
            driver.ready_for_keys().await?;
            is_ready = true;
            continue;
        }
        // Apps take it away while the keyboard opens, and the keys would go elsewhere.
        if is_ready && for_keys && Instant::now() >= end {
            return Err(PluginError::timeout("the app takes the focus away from it".to_owned()));
        }
        is_ready = !for_keys;
        tap(driver, usage, Duration::ZERO, end).await?;
        // What moved right then was missed.
        let soon = end.min(Instant::now() + Duration::from_secs(1));
        let focused = until(driver, soon, |screen| {
            Ok(only_one(screen, usage)?.and_then(|element| {
                focused_in(screen, element).ok_or_else(|| format!("{} did not get the focus", screen.describe(element)))
            }))
        });
        match focused.await {
            Err(PluginError { code: ErrorCode::Timeout, .. }) if Instant::now() < end => {}
            Ok(_) if for_keys => {}
            outcome => return outcome,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use everytest_plugin_sdk::Selected;

    use super::*;

    /// A field that loses the focus as often as `steals` says while the keyboard opens.
    #[derive(Default)]
    struct App {
        is_focused: Mutex<bool>,
        steals: Mutex<usize>,
        typed: Mutex<String>,
        /// How many looks find an empty screen first.
        blank: Mutex<usize>,
        /// How many touches the system refuses first.
        refuses: Mutex<usize>,
        touches: Mutex<usize>,
    }

    impl Driver for App {
        async fn look(&self) -> Result<Screen> {
            let mut blank = self.blank.lock().unwrap();
            if *blank > 0 {
                *blank -= 1;
                return Ok(Screen::default());
            }
            let area = Area { left: 0.0, top: 0.0, right: 100.0, bottom: 20.0 };
            let field = Element {
                role: "textbox".into(),
                area,
                is_visible: true,
                is_enabled: true,
                is_editable: true,
                is_focused: *self.is_focused.lock().unwrap(),
                ..Element::default()
            };
            Ok(Screen { windows: vec![area], elements: vec![field], ..Screen::default() })
        }

        async fn wait(&self, _: u64, _: Duration) -> Result<()> {
            sleep(Duration::from_millis(1)).await;
            Ok(())
        }

        async fn touch(&self, _: &Finger) -> Result<bool> {
            let mut refuses = self.refuses.lock().unwrap();
            if *refuses > 0 {
                *refuses -= 1;
                return Ok(false);
            }
            *self.touches.lock().unwrap() += 1;
            *self.is_focused.lock().unwrap() = true;
            Ok(true)
        }

        async fn ready_for_keys(&self) -> Result<()> {
            let mut steals = self.steals.lock().unwrap();
            if *steals > 0 {
                *steals -= 1;
                *self.is_focused.lock().unwrap() = false;
            }
            Ok(())
        }

        async fn type_text(&self, text: &str) -> Result<()> {
            assert!(*self.is_focused.lock().unwrap(), "the keys go elsewhere");
            self.typed.lock().unwrap().push_str(text);
            Ok(())
        }

        async fn set_text(&self, _: &str) -> Result<()> {
            unreachable!()
        }

        async fn hide_keyboard(&self) -> Result<bool> {
            unreachable!()
        }

        async fn press(&self, _: &str) -> Result<()> {
            unreachable!()
        }

        async fn picture(&self) -> Result<Vec<u8>> {
            unreachable!()
        }
    }

    async fn types(steals: usize, timeout: u64) -> (Result<Value>, String) {
        let app = App { is_focused: Mutex::new(true), steals: Mutex::new(steals), ..App::default() };
        let target = vec![Selected { name: "getByRole".into(), args: vec![json!("textbox")] }];
        let usage = Usage { target, args: vec![json!(" x")], not: false, timeout, ..Usage::default() };
        let answer = answer(&app, "type", &usage, std::path::Path::new(".")).await;
        let typed = app.typed.lock().unwrap().clone();
        (answer, typed)
    }

    #[tokio::test]
    async fn types_into_the_field_even_if_the_app_takes_the_focus_away() {
        let (answer, typed) = types(2, 5000).await;
        answer.unwrap();
        assert_eq!(typed, " x");
    }

    #[tokio::test]
    async fn a_field_nobody_can_see_may_be_for_a_password() {
        for (blank, is_secret) in [(0, false), (usize::MAX, true)] {
            let app = App { is_focused: Mutex::new(true), blank: Mutex::new(blank), ..App::default() };
            let usage = Usage { target: Vec::new(), args: vec![json!("x")], not: false, timeout: 5000, ..Usage::default() };
            let typed = answer(&app, "type", &usage, std::path::Path::new(".")).await.unwrap();
            assert_eq!(typed["is_secret"], is_secret);
        }
    }

    #[tokio::test]
    async fn gives_up_when_the_app_keeps_the_focus() {
        let (answer, typed) = types(usize::MAX, 50).await;
        assert_eq!(answer.unwrap_err().code, ErrorCode::Timeout);
        assert_eq!(typed, "");
    }

    async fn scrolls(blank: usize, timeout: u64) -> Result<Value> {
        let app = App { blank: Mutex::new(blank), ..App::default() };
        let target = vec![Selected { name: "getByRole".into(), args: vec![json!("textbox")] }];
        let usage = Usage { target, args: Vec::new(), not: false, timeout, ..Usage::default() };
        answer(&app, "scrollIntoView", &usage, std::path::Path::new(".")).await
    }

    #[tokio::test]
    async fn waits_for_a_screen_that_is_not_drawn_yet() {
        scrolls(3, 5000).await.unwrap();
        assert_eq!(scrolls(usize::MAX, 50).await.unwrap_err().code, ErrorCode::Timeout);
    }

    async fn taps(action: &str, refuses: usize, timeout: u64) -> (Result<Value>, usize) {
        let app = App { refuses: Mutex::new(refuses), ..App::default() };
        let target = vec![Selected { name: "getByRole".into(), args: vec![json!("textbox")] }];
        let usage = Usage { target, args: Vec::new(), not: false, timeout, ..Usage::default() };
        let answer = answer(&app, action, &usage, std::path::Path::new(".")).await;
        let touches = *app.touches.lock().unwrap();
        (answer, touches)
    }

    #[tokio::test]
    async fn touches_once_the_system_lets_it() {
        for (action, expected) in [("tap", 1), ("doubleTap", 2), ("longPress", 1)] {
            let (answer, touches) = taps(action, 3, 5000).await;
            answer.unwrap();
            assert_eq!(touches, expected, "{action}");
        }
    }

    #[tokio::test]
    async fn gives_up_when_the_system_never_lets_it() {
        let (answer, touches) = taps("tap", usize::MAX, 50).await;
        assert_eq!(answer.unwrap_err().code, ErrorCode::Timeout);
        assert_eq!(touches, 0);
    }

    /// A list that is longer than the screen, with a button further down. One that glides is on its way at each look.
    #[derive(Default)]
    struct List<const GLIDES: bool> {
        scrolled: Mutex<f64>,
        left: Mutex<f64>,
        looks: Mutex<usize>,
        swipes: Mutex<usize>,
    }

    impl<const GLIDES: bool> List<GLIDES> {
        fn top(&self) -> f64 {
            let mut left = self.left.lock().unwrap();
            let step = if GLIDES { left.min(20.0) } else { *left };
            *left -= step;
            let mut scrolled = self.scrolled.lock().unwrap();
            *scrolled += step;
            250.0 - *scrolled
        }
    }

    impl<const GLIDES: bool> Driver for List<GLIDES> {
        const TOUCHES_PLACES: bool = !GLIDES;
        const SCROLLS_IN: Duration = Duration::from_millis(80);

        async fn look(&self) -> Result<Screen> {
            *self.looks.lock().unwrap() += 1;
            let area = Area { left: 0.0, top: 0.0, right: 100.0, bottom: 100.0 };
            let top = self.top();
            let is_visible = (0.0..=90.0).contains(&top);
            let list = Element { role: "list".into(), area, is_visible: true, is_scrollable: true, ..Element::default() };
            let button = Element {
                role: "button".into(),
                area: Area { top, bottom: top + 10.0, ..area },
                is_visible,
                is_enabled: true,
                ..Element::default()
            };
            Ok(Screen { windows: vec![area], elements: vec![list, button], ..Screen::default() })
        }

        async fn wait(&self, _: u64, _: Duration) -> Result<()> {
            assert!(GLIDES, "it moved at once");
            Ok(())
        }

        async fn show(&self, _: usize) -> Result<bool> {
            if GLIDES {
                *self.left.lock().unwrap() += 200.0;
            }
            Ok(GLIDES)
        }

        async fn touch(&self, finger: &Finger) -> Result<bool> {
            if let [(point, _)] = &*finger.path {
                let top = self.top();
                assert!((top..top + 10.0).contains(&point.y), "it is at {top} by now, not at {}", point.y);
                return Ok(true);
            }
            assert_eq!(finger.path[20].1, Self::SCROLLS_IN);
            assert_eq!(finger.path[21], (finger.path[20].0, Self::SCROLLS_IN + Duration::from_millis(60)), "it rests");
            *self.swipes.lock().unwrap() += 1;
            *self.left.lock().unwrap() += finger.path[0].0.y - finger.path[finger.path.len() - 1].0.y;
            Ok(true)
        }

        async fn type_text(&self, _: &str) -> Result<()> {
            unreachable!()
        }

        async fn set_text(&self, _: &str) -> Result<()> {
            unreachable!()
        }

        async fn hide_keyboard(&self) -> Result<bool> {
            unreachable!()
        }

        async fn press(&self, _: &str) -> Result<()> {
            unreachable!()
        }

        async fn picture(&self) -> Result<Vec<u8>> {
            unreachable!()
        }
    }

    fn the_button() -> Usage {
        let target = vec![Selected { name: "getByRole".into(), args: vec![json!("button")] }];
        Usage { target, args: Vec::new(), not: false, timeout: 5000, ..Usage::default() }
    }

    #[tokio::test]
    async fn clicks_what_it_scrolled_to_once_that_rests() {
        let list = List::<true>::default();
        answer(&list, "click", &the_button(), std::path::Path::new(".")).await.unwrap();
        assert_eq!(*list.swipes.lock().unwrap(), 0, "it was on its way");
    }

    #[tokio::test]
    async fn looks_once_after_each_swipe() {
        let list = List::<false>::default();
        answer(&list, "scrollIntoView", &the_button(), std::path::Path::new(".")).await.unwrap();
        assert_eq!((*list.swipes.lock().unwrap(), *list.looks.lock().unwrap()), (3, 4));
    }
}
