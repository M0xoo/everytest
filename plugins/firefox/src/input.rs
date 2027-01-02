//! Mouse, keyboard and touch, as a person at the page would use them.

use std::{sync::atomic::Ordering, time::Duration};

use everytest_plugin_sdk::{PluginError, Result, Typed, phases, to_json};
use everytest_web::{
    keys::{self, Key, modifier_bits, unknown_key, wanted_modifiers},
    params::{Aim, Aimed, Button, ClickOptions, Drag, Point},
};
use serde_json::{Value, json, value::RawValue};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout_at},
};

use crate::{page::Page, tab::World};

/// What is pressed right now, and where the pointer is.
#[derive(Default)]
pub struct Held {
    pointer: Point,
    modifiers: u8,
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

/// Types over what is selected in the element that has the focus. If that shows another document, answers which.
const TYPE: &str = "(text) => {
    let element = document.activeElement;
    while (element?.shadowRoot?.activeElement) element = element.shadowRoot.activeElement;
    if (element?.contentWindow) return element.contentWindow;
    document.execCommand(text ? 'insertText' : 'delete', false, text);
}";

/// What one device does next, while the others rest.
enum Step {
    Mouse(Value),
    Finger(Value),
    Wheel(Value),
    Key(Value),
}

fn moved(Point { x, y }: Point) -> Value {
    json!({ "type": "pointerMove", "x": x, "y": y })
}

fn number(button: Button) -> u8 {
    match button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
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

    /// Has the browser do one step after the other. The page must have the focus for that.
    async fn perform(&self, steps: Vec<Step>) -> Result<()> {
        if steps.is_empty() {
            return Ok(());
        }
        let mut devices = [
            json!({ "type": "key", "id": "keyboard", "actions": [] }),
            json!({ "type": "pointer", "id": "mouse", "parameters": { "pointerType": "mouse" }, "actions": [] }),
            json!({ "type": "pointer", "id": "finger", "parameters": { "pointerType": "touch" }, "actions": [] }),
            json!({ "type": "wheel", "id": "wheel", "actions": [] }),
        ];
        let mut used = [false; 4];
        for step in steps {
            let (device, action) = match step {
                Step::Key(action) => (0, action),
                Step::Mouse(action) => (1, action),
                Step::Finger(action) => (2, action),
                Step::Wheel(action) => (3, action),
            };
            used[device] = true;
            for (other, sent) in devices.iter_mut().enumerate() {
                let action = if other == device { action.clone() } else { json!({ "type": "pause" }) };
                sent["actions"].as_array_mut().into_iter().for_each(|actions| actions.push(action.clone()));
            }
        }
        let devices: Vec<_> = devices.into_iter().zip(used).filter_map(|(device, is_used)| is_used.then_some(device)).collect();
        self.tab.bidi.focus(&self.tab.root).await?;
        self.send("input.performActions", json!({ "actions": devices })).await.map(drop)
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
                let asked = to_json(&json!({ "inFrame": frame != self.tab.root }))?;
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
        self.held().pointer = point;
        let button = number(options.button);
        let (before, mut steps) = self.hold_modifiers(modifiers)?;
        steps.push(Step::Mouse(moved(point)));
        for _ in 0..options.click_count {
            steps.push(Step::Mouse(json!({ "type": "pointerDown", "button": button })));
            if options.delay > 0 {
                steps.push(Step::Mouse(json!({ "type": "pause", "duration": options.delay })));
            }
            steps.push(Step::Mouse(json!({ "type": "pointerUp", "button": button })));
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
        self.held().pointer = point;
        let (before, mut steps) = self.hold_modifiers(modifiers)?;
        steps.push(Step::Mouse(moved(point)));
        steps.extend(self.hold_modifiers(before)?.1);
        self.perform(steps).await
    }

    pub async fn move_to(&self, point: Point, steps: u32) -> Result<()> {
        let from = std::mem::replace(&mut self.held().pointer, point);
        let between = |step: u32| {
            let part = f64::from(step) / f64::from(steps.max(1));
            Point { x: from.x + (point.x - from.x) * part, y: from.y + (point.y - from.y) * part }
        };
        self.perform((1..=steps.max(1)).map(|step| Step::Mouse(moved(between(step)))).collect()).await
    }

    pub async fn mouse_down(&self, button: Button) -> Result<()> {
        self.perform(vec![Step::Mouse(json!({ "type": "pointerDown", "button": number(button) }))]).await
    }

    pub async fn mouse_up(&self, button: Button, deadline: Instant) -> Result<()> {
        self.held().is_ahead = true;
        self.perform(vec![Step::Mouse(json!({ "type": "pointerUp", "button": number(button) }))]).await?;
        self.settle(&self.tab.root, deadline).await
    }

    pub async fn tap(&self, target: &RawValue, aim: &Aim, deadline: Instant) -> Result<()> {
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: true, press: false, after_script: false };
        let (point, _) = self.aim(&aimed, deadline).await?;
        if aim.trial { Ok(()) } else { self.tap_at(point, deadline).await }
    }

    pub async fn tap_at(&self, point: Point, deadline: Instant) -> Result<()> {
        let press = |kind: &str| Step::Finger(json!({ "type": kind, "button": 0 }));
        let done = async {
            self.perform(vec![Step::Finger(moved(point)), press("pointerDown"), press("pointerUp")]).await?;
            self.settle(&self.tab.root, deadline).await
        };
        self.unless_closed(done.await).map(drop)
    }

    pub async fn wheel(&self, x: f64, y: f64) -> Result<()> {
        let Point { x: left, y: top } = self.held().pointer;
        let turned = json!({
            "type": "scroll", "x": left.round() as i64, "y": top.round() as i64,
            "deltaX": x.round() as i64, "deltaY": y.round() as i64,
        });
        self.perform(vec![Step::Wheel(turned)]).await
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
        let before = self.held().modifiers;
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
        let mut frame = self.root();
        loop {
            let given = vec![json!({ "type": "string", "value": text })];
            let answer = self.start(World::Injected, &frame, TYPE, given, false, deadline).await?;
            match answer.as_ref().and_then(|answer| answer["value"]["context"].as_str()) {
                Some(inner) => inner.clone_into(&mut frame),
                None => return Ok(()),
            }
        }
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
            // The page has worked through the keys once it answers, and what they started is known.
            self.run(World::Injected, &self.tab.root, "() => 'null'", Vec::new(), deadline).await?;
            self.settle(&self.tab.root, deadline).await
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
        self.settle(&self.tab.root, deadline).await
    }

    fn down(&self, name: &str) -> Result<Step> {
        let mut held = self.held();
        let key = keys::lookup(name, held.modifiers & keys::SHIFT != 0).ok_or_else(|| unknown_key(name))?;
        held.modifiers |= keys::modifier_bit(&key.key).unwrap_or(0);
        held.has_typed |= key.text.is_some() && held.modifiers & !keys::SHIFT == 0;
        Ok(Step::Key(json!({ "type": "keyDown", "value": value_of(&key).ok_or_else(|| unknown_key(name))? })))
    }

    fn up(&self, name: &str) -> Result<Step> {
        let mut held = self.held();
        let key = keys::lookup(name, held.modifiers & keys::SHIFT != 0).ok_or_else(|| unknown_key(name))?;
        held.modifiers &= !keys::modifier_bit(&key.key).unwrap_or(0);
        Ok(Step::Key(json!({ "type": "keyUp", "value": value_of(&key).ok_or_else(|| unknown_key(name))? })))
    }
}

/// Whether the key puts the caret elsewhere in a text or selects some of it, without changing it.
fn moves_caret(modifiers: u8, code: &str) -> bool {
    let is_mac = cfg!(target_os = "macos");
    let command = if is_mac { keys::META } else { keys::CONTROL };
    code.starts_with("Arrow")
        || matches!(code, "Home" | "End" | "PageUp" | "PageDown")
        || modifiers & command != 0 && code == "KeyA"
        // The lines of a text, as in Emacs.
        || is_mac && modifiers & keys::CONTROL != 0 && matches!(code, "KeyA" | "KeyB" | "KeyE" | "KeyF" | "KeyN" | "KeyP")
}

/// The character that stands for a key: its own, or one that WebDriver sets aside for it.
fn value_of(key: &Key) -> Option<String> {
    const NAMED: &[(&str, u32)] = &[
        ("Backspace", 0xE003),
        ("Tab", 0xE004),
        ("Enter", 0xE006),
        ("Shift", 0xE008),
        ("Control", 0xE009),
        ("Alt", 0xE00A),
        ("Escape", 0xE00C),
        ("PageUp", 0xE00E),
        ("PageDown", 0xE00F),
        ("End", 0xE010),
        ("Home", 0xE011),
        ("ArrowLeft", 0xE012),
        ("ArrowUp", 0xE013),
        ("ArrowRight", 0xE014),
        ("ArrowDown", 0xE015),
        ("Insert", 0xE016),
        ("Delete", 0xE017),
        ("Meta", 0xE03D),
    ];
    if key.key.chars().count() == 1 {
        return Some(key.key.clone());
    }
    let named = NAMED.iter().find(|(name, _)| *name == key.key).map(|(_, code)| *code);
    let function =
        || key.key.strip_prefix('F')?.parse().ok().filter(|number| (1..=12).contains(number)).map(|number: u32| 0xE030 + number);
    named.or_else(function).and_then(char::from_u32).map(String::from)
}
