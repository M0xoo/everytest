//! Mouse, keyboard and touch, as a person at the page would use them.

use std::{sync::atomic::Ordering, time::Duration};

use everytest_plugin_sdk::{PluginError, Result, Typed, phases, to_json};
use everytest_web::{
    keys::{self, Key, modifier_bits, unknown_key, wanted_modifiers},
    params::{Aim, Aimed, Button, ClickOptions, Drag, Point},
};
use serde_json::{json, value::RawValue};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout_at},
};

use crate::{
    host::{Ask, KeyValue, Pointer},
    page::Page,
    tab::{ROOT, World},
};

/// What is pressed right now, and where the pointer is.
#[derive(Default)]
pub struct Held {
    pointer: Point,
    modifiers: u8,
    /// The modifiers once all steps that were made up are done.
    planned: u8,
    /// The mouse buttons, as GTK has them in the state of an event.
    buttons: u32,
    /// The caret was moved since the page was last known to have drawn.
    is_ahead: bool,
    /// What the test waited for appeared since then.
    pub is_fresh: bool,
    /// Something was typed since the page was last known to have drawn.
    has_typed: bool,
}

/// How long a page may take to draw before keys go on without it.
const FRAME_TIMEOUT: Duration = Duration::from_secs(1);
/// How long it may also take to load the fonts of what it shows.
const FONTS_TIMEOUT: Duration = Duration::from_millis(1500);
/// How long to wait before looking again whether something still covers a frame.
const PAUSE: Duration = Duration::from_millis(20);
/// How far input that the test did not wait for is ahead of what comes after it.
const HEAD_START: Duration = Duration::from_millis(100);

/// Puts a text where the caret is, in the place of what is selected.
const INSERT: &str = "(text) => { document.execCommand(text ? 'insertText' : 'delete', false, text); }";

/// Whether the page handled the last touch itself.
const HANDLED: &str = "() => globalThis.__everytest_handled === true";

/// What happens next.
enum Step {
    Move(Point),
    /// Whether it goes down, and whether it begins a click of its own, whatever came before it.
    Button(Button, bool, bool),
    Key(Key, bool),
    Wheel(f64, f64),
    Rest(Duration),
}

fn number(button: Button) -> u32 {
    match button {
        Button::Left => 1,
        Button::Middle => 2,
        Button::Right => 3,
    }
}

impl Page {
    /// Lets input go first that began before and that the test did not wait for. Ours is over when the answer is dropped.
    pub async fn take_turn(&self) -> watch::Sender<()> {
        let (ours, is_over) = watch::channel(());
        let before = self.last_input.lock().unwrap().replace((Instant::now(), is_over));
        if let Some((began, mut is_over)) = before {
            let _ = timeout_at(began + HEAD_START, is_over.changed()).await;
        }
        ours
    }

    /// Does one step after the other. WebKit has one on its way at a time, so each is over before the next begins.
    async fn perform(&self, steps: Vec<Step>) -> Result<()> {
        let page = self.number;
        for step in steps {
            let (Point { x, y }, state) = {
                let held = self.held();
                (held.pointer, held.buttons | state_of(held.modifiers))
            };
            let ask = match step {
                Step::Move(to) => {
                    self.held().pointer = to;
                    Ask::Pointer { page, does: Pointer::Move, x: to.x, y: to.y, button: 0, state, is_new: false }
                }
                Step::Button(button, is_down, is_new) => {
                    let bit = 1 << (7 + number(button));
                    let does = if is_down { Pointer::Press } else { Pointer::Release };
                    {
                        let mut held = self.held();
                        held.buttons = if is_down { held.buttons | bit } else { held.buttons & !bit };
                    }
                    Ask::Pointer { page, does, x, y, button: number(button), state, is_new }
                }
                Step::Key(key, is_down) => {
                    let bit = keys::modifier_bit(&key.key).unwrap_or(0);
                    let state = {
                        let mut held = self.held();
                        held.modifiers = if is_down { held.modifiers | bit } else { held.modifiers & !bit };
                        // WebKit adds the key that goes down, and takes the one that comes up as still held.
                        if is_down { state } else { held.buttons | state_of(held.modifiers) }
                    };
                    Ask::Key { page, is_down, value: value_of(&key), code: place_of(&key.code), state }
                }
                Step::Wheel(delta_x, delta_y) => Ask::Wheel { page, x, y, delta_x, delta_y, state },
                Step::Rest(time) => {
                    sleep(time).await;
                    continue;
                }
            };
            self.ask(ask).await?;
            self.catch_up_with_page().await?;
        }
        Ok(())
    }

    // --- mouse ---

    /// Clicks once the element can take it. The page checks where the press landed: if something
    /// moved in between, it swallows the click and we aim again.
    pub async fn click(&self, target: &RawValue, aim: &Aim, options: &ClickOptions, deadline: Instant) -> Result<()> {
        let modifiers = wanted_modifiers(&options.modifiers)?;
        let press = !aim.force && !aim.trial;
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: true, press, after_script: false };
        loop {
            let (point, frame) = self.aim(&aimed, deadline).await?;
            if aim.trial {
                return self.move_with(point, modifiers).await;
            }
            let has_landed = async {
                self.click_at(point, options, modifiers).await?;
                let asked = to_json(&json!({ "inFrame": frame != ROOT }))?;
                // When the document is gone, the click landed and navigated.
                let has_landed: Option<bool> = self.inject_in(&frame, "landed", &asked, deadline).await?;
                let has_landed = !press || has_landed.unwrap_or(true);
                if has_landed {
                    self.settle(&frame, deadline).await?;
                }
                Ok(has_landed)
            };
            if self.unless_closed(has_landed.await)?.unwrap_or(true) {
                return Ok(());
            }
        }
    }

    /// The outcome of input that may have closed the page, which is then all there is to say about it.
    fn unless_closed<T>(&self, outcome: Result<T>) -> Result<Option<T>> {
        match outcome {
            Err(_) if self.tab.state.borrow().is_closed => Ok(None),
            outcome => outcome.map(Some),
        }
    }

    /// Waits until an element can be pointed at. Answers where it is in the window, and its frame.
    async fn aim(&self, aimed: &Aimed<'_>, deadline: Instant) -> Result<(Point, String)> {
        let aimed = &Aimed { after_script: self.has_run_script.swap(false, Ordering::Relaxed), ..*aimed };
        loop {
            let argument = |target: &RawValue| to_json(&Aimed { target, ..*aimed }).unwrap_or_else(|_| RawValue::NULL.to_owned());
            let (point, frame) = self.inject_at(aimed.target, "aim", argument, deadline).await?;
            match self.outwards(&frame, point, aimed.force).await? {
                Ok(point) => return Ok((point, frame)),
                Err(reason) if Instant::now() >= deadline => return Err(PluginError::timeout(reason)),
                Err(_) => phases::spend(phases::COVERED, sleep(PAUSE)).await,
            }
        }
    }

    async fn click_at(&self, point: Point, options: &ClickOptions, modifiers: Option<u8>) -> Result<()> {
        let (before, mut steps) = self.hold_modifiers(modifiers)?;
        steps.push(Step::Move(point));
        for count in 0..options.click_count {
            steps.push(Step::Button(options.button, true, count == 0));
            if options.delay > 0 {
                steps.push(Step::Rest(Duration::from_millis(options.delay)));
            }
            steps.push(Step::Button(options.button, false, false));
        }
        steps.extend(self.hold_modifiers(before)?.1);
        self.held().is_ahead = true;
        self.perform(steps).await
    }

    pub async fn hover(&self, target: &RawValue, aim: &Aim, modifiers: &[String], deadline: Instant) -> Result<()> {
        let modifiers = wanted_modifiers(modifiers)?;
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: false, press: false, after_script: false };
        let (point, _) = self.aim(&aimed, deadline).await?;
        self.move_with(point, modifiers).await
    }

    async fn move_with(&self, point: Point, modifiers: Option<u8>) -> Result<()> {
        let (before, mut steps) = self.hold_modifiers(modifiers)?;
        steps.push(Step::Move(point));
        steps.extend(self.hold_modifiers(before)?.1);
        self.perform(steps).await
    }

    pub async fn move_to(&self, point: Point, steps: u32) -> Result<()> {
        let from = self.held().pointer;
        let between = |step: u32| {
            let part = f64::from(step) / f64::from(steps.max(1));
            Point { x: from.x + (point.x - from.x) * part, y: from.y + (point.y - from.y) * part }
        };
        self.perform((1..=steps.max(1)).map(|step| Step::Move(between(step))).collect()).await
    }

    pub async fn mouse_down(&self, button: Button) -> Result<()> {
        self.perform(vec![Step::Button(button, true, false)]).await
    }

    pub async fn mouse_up(&self, button: Button, deadline: Instant) -> Result<()> {
        self.held().is_ahead = true;
        self.perform(vec![Step::Button(button, false, false)]).await?;
        self.settle(ROOT, deadline).await
    }

    pub async fn tap(&self, target: &RawValue, aim: &Aim, deadline: Instant) -> Result<()> {
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: true, press: false, after_script: false };
        let (point, frame) = self.aim(&aimed, deadline).await?;
        if aim.trial { Ok(()) } else { self.tap_in(&frame, point, deadline).await }
    }

    pub async fn tap_at(&self, point: Point, deadline: Instant) -> Result<()> {
        self.tap_in(ROOT, point, deadline).await
    }

    async fn tap_in(&self, frame: &str, point: Point, deadline: Instant) -> Result<()> {
        let done = async {
            self.ask(Ask::Touch { page: self.number, x: point.x, y: point.y }).await?;
            self.catch_up_with_page().await?;
            let is_handled = self.start(World::Injected, frame, HANDLED, Vec::new(), false, deadline).await?;
            // GTK makes a click only of what comes from a real screen.
            if is_handled.is_some_and(|answer| answer["value"] == false) {
                self.click_at(point, &ClickOptions::default(), None).await?;
            }
            self.settle(frame, deadline).await
        };
        self.unless_closed(done.await).map(drop)
    }

    pub async fn wheel(&self, x: f64, y: f64) -> Result<()> {
        self.perform(vec![Step::Wheel(x, y)]).await?;
        // It scrolls with the next picture.
        self.inject("drawn", &(), Instant::now() + FRAME_TIMEOUT).await
    }

    pub async fn drag(&self, drag: &Drag<'_>, deadline: Instant) -> Result<()> {
        let aimed =
            |target, position| Aimed { target, position, force: drag.force, enabled: false, press: false, after_script: false };
        let (start, _) = self.aim(&aimed(drag.target, drag.from_position), deadline).await?;
        if !drag.trial {
            self.move_to(start, 1).await?;
            self.mouse_down(Button::Left).await?;
        }
        let end = self.aim(&aimed(drag.to, drag.to_position), deadline).await;
        if drag.trial {
            return end.map(drop);
        }
        let moved = match end {
            Ok((end, _)) => self.move_to(end, drag.steps).await,
            Err(error) => Err(error),
        };
        let released = self.mouse_up(Button::Left, deadline).await;
        moved.and(released)
    }

    /// Presses and releases modifier keys until exactly the wanted ones are down, if any are wanted.
    /// Answers which ones were down before.
    fn hold_modifiers(&self, wanted: Option<u8>) -> Result<(Option<u8>, Vec<Step>)> {
        let Some(wanted) = wanted else { return Ok((None, Vec::new())) };
        let before = self.held().planned;
        let mut steps = Vec::new();
        for name in ["Alt", "Control", "Meta", "Shift"] {
            let bit = keys::modifier_bit(name).unwrap_or(0);
            match (wanted & bit != 0, before & bit != 0) {
                (true, false) => steps.push(self.down(name)?),
                (false, true) => steps.push(self.up(name)?),
                _ => {}
            }
        }
        Ok((Some(before), steps))
    }

    // --- keyboard ---

    pub async fn fill(&self, target: &RawValue, text: &str, deadline: Instant) -> Result<Typed> {
        // Between selecting and typing, the page could set a value that the text then follows.
        self.catch_up().await;
        // Inputs such as dates take a value directly; text is typed over the selection.
        let ((is_typed, is_secret), _): ((bool, bool), _) =
            self.inject_at(target, "prepare_fill", |target| json!({ "target": target, "text": text }), deadline).await?;
        if is_typed {
            if text.is_empty() {
                // It is selected already, and the page must not change that now.
                self.held().has_typed = false;
                self.press("Delete", deadline).await?;
            } else {
                self.insert_text(text, deadline).await?;
            }
        }
        Ok(Typed { is_secret })
    }

    /// Whether typing goes where a password goes, or into a frame, which may have such a place.
    pub async fn types_secret(&self, deadline: Instant) -> Result<Typed> {
        let is_secret: Option<bool> = self.inject("types_secret", &(), deadline).await?;
        Ok(Typed { is_secret: is_secret.unwrap_or(true) })
    }

    /// A page hears that its caret moved when it draws next, which no person could type ahead of.
    pub async fn catch_up(&self) {
        let is_ahead = std::mem::take(&mut self.held().is_ahead);
        if is_ahead {
            self.held().is_fresh = true;
        }
        self.let_draw().await;
    }

    /// Editors put the caret behind what was typed once they have drawn it, so a key that moves the caret comes after that.
    async fn catch_up_for(&self, key: &str, modifiers: u8) {
        {
            let mut held = self.held();
            let moves_caret = keys::lookup(key, false).is_some_and(|key| moves_caret(held.modifiers | modifiers, &key.code));
            held.is_fresh |= held.has_typed && moves_caret;
        }
        self.catch_up().await;
    }

    /// Waits until what the test saw appear is drawn. Pages often change once more then.
    pub async fn let_draw(&self) {
        let is_fresh = std::mem::take(&mut self.held().is_fresh);
        if is_fresh {
            self.held().has_typed = false;
            let _: Result<()> = self.inject("drawn", &(), Instant::now() + FRAME_TIMEOUT).await;
        }
    }

    /// Waits until a script that measures the page sees what a person would.
    pub async fn load_fonts(&self) {
        let is_fresh = std::mem::take(&mut self.held().is_fresh);
        let argument = json!({ "isFresh": is_fresh });
        let _: Result<()> = self.inject("fonts_loaded", &argument, Instant::now() + FONTS_TIMEOUT).await;
    }

    pub async fn focus(&self, target: &RawValue, deadline: Instant) -> Result<()> {
        self.let_draw().await;
        let (moves_caret, _): (bool, _) = self.inject_at(target, "focus", RawValue::to_owned, deadline).await?;
        self.held().is_ahead |= moves_caret;
        Ok(())
    }

    pub async fn select_text(&self, target: &RawValue, deadline: Instant) -> Result<()> {
        self.let_draw().await;
        let ((), _) = self.inject_at(target, "select_text", RawValue::to_owned, deadline).await?;
        self.held().is_ahead = true;
        Ok(())
    }

    pub async fn insert_text(&self, text: &str, deadline: Instant) -> Result<()> {
        self.catch_up().await;
        self.held().has_typed = !text.is_empty();
        let frame = self.focused_frame().await?;
        let arguments = vec![json!({ "value": text })];
        self.start(World::Injected, &frame, INSERT, arguments, false, deadline).await.map(drop)
    }

    pub async fn press(&self, chord: &str, deadline: Instant) -> Result<()> {
        let (modifiers, last) = keys::split_chord(chord);
        let bits = modifier_bits(&modifiers)?;
        keys::lookup(last, false).ok_or_else(|| unknown_key(last))?;
        self.catch_up_for(last, bits).await;
        let mut steps = Vec::new();
        for modifier in &modifiers {
            steps.push(self.down(modifier)?);
        }
        steps.push(self.down(last)?);
        steps.push(self.up(last)?);
        for modifier in modifiers.iter().rev() {
            steps.push(self.up(modifier)?);
        }
        let done = async {
            self.perform(steps).await?;
            self.settle(ROOT, deadline).await
        };
        self.unless_closed(done.await).map(drop)
    }

    pub async fn key(&self, name: &str, is_down: bool, deadline: Instant) -> Result<()> {
        if is_down {
            self.catch_up_for(name, 0).await;
        } else {
            self.catch_up().await;
        }
        let step = if is_down { self.down(name)? } else { self.up(name)? };
        self.perform(vec![step]).await?;
        self.settle(ROOT, deadline).await
    }

    fn down(&self, name: &str) -> Result<Step> {
        let mut held = self.held();
        let key = keys::lookup(name, held.planned & keys::SHIFT != 0).ok_or_else(|| unknown_key(name))?;
        held.planned |= keys::modifier_bit(&key.key).unwrap_or(0);
        held.has_typed |= key.text.is_some() && held.planned & !keys::SHIFT == 0;
        Ok(Step::Key(key, true))
    }

    fn up(&self, name: &str) -> Result<Step> {
        let mut held = self.held();
        let key = keys::lookup(name, held.planned & keys::SHIFT != 0).ok_or_else(|| unknown_key(name))?;
        held.planned &= !keys::modifier_bit(&key.key).unwrap_or(0);
        Ok(Step::Key(key, false))
    }
}

/// Whether the key puts the caret elsewhere in a text or selects some of it, without changing it.
fn moves_caret(modifiers: u8, code: &str) -> bool {
    code.starts_with("Arrow")
        || matches!(code, "Home" | "End" | "PageUp" | "PageDown")
        || modifiers & keys::CONTROL != 0 && code == "KeyA"
}

/// The modifiers, as GTK has them in the state of an event.
fn state_of(modifiers: u8) -> u32 {
    let bits = [("Shift", 1 << 0), ("Control", 1 << 2), ("Alt", 1 << 3), ("Meta", 1 << 28)];
    let is_held = |name: &str| keys::modifier_bit(name).is_some_and(|bit| modifiers & bit != 0);
    bits.iter().filter(|(name, _)| is_held(name)).map(|(_, bit)| bit).sum()
}

/// What GTK calls a key.
fn value_of(key: &Key) -> KeyValue {
    let mut characters = key.key.chars();
    if let (Some(character), None) = (characters.next(), characters.next()) {
        return KeyValue::Character(character);
    }
    let name = match &*key.key {
        "Backspace" => "BackSpace",
        "Enter" => "Return",
        "Shift" => "Shift_L",
        "Control" => "Control_L",
        "Alt" => "Alt_L",
        "Meta" => "Meta_L",
        "PageUp" => "Page_Up",
        "PageDown" => "Page_Down",
        name => name.strip_prefix("Arrow").unwrap_or(name),
    };
    KeyValue::Named(name.to_owned())
}

/// Where a key is on the keyboard, as X numbers the places.
fn place_of(code: &str) -> u16 {
    const ROWS: &[(u16, &[&str])] = &[
        (9, &["Escape", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9", "Digit0"]),
        (20, &["Minus", "Equal", "Backspace", "Tab"]),
        (24, &["KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP", "BracketLeft", "BracketRight"]),
        (36, &["Enter", "ControlLeft"]),
        (38, &["KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK", "KeyL", "Semicolon", "Quote", "Backquote"]),
        (50, &["ShiftLeft", "Backslash"]),
        (52, &["KeyZ", "KeyX", "KeyC", "KeyV", "KeyB", "KeyN", "KeyM", "Comma", "Period", "Slash"]),
        (64, &["AltLeft", "Space"]),
        (67, &["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10"]),
        (95, &["F11", "F12"]),
        (110, &["Home", "ArrowUp", "PageUp", "ArrowLeft"]),
        (114, &["ArrowRight", "End", "ArrowDown", "PageDown", "Insert", "Delete"]),
        (133, &["MetaLeft"]),
    ];
    let place = |(first, row): &(u16, &[&str])| (*first..).zip(*row).find(|(_, name)| **name == code).map(|(place, _)| place);
    ROWS.iter().find_map(place).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_places_of_a_keyboard() {
        for (code, place) in [("Digit0", 19), ("KeyP", 33), ("Backquote", 49), ("Slash", 61), ("F12", 96), ("Delete", 119)] {
            assert_eq!(place_of(code), place, "{code}");
        }
    }

    #[test]
    fn modifiers_have_the_bits_of_gtk() {
        assert_eq!(state_of(keys::SHIFT | keys::CONTROL), 5);
        assert_eq!(state_of(0), 0);
    }
}
