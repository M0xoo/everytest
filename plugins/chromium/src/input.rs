//! Mouse and keyboard, as a person at the page would use them.

use std::{collections::BTreeSet, future::pending, sync::OnceLock, time::Duration};

use everytest_plugin_sdk::{Json, PluginError, Result, Typed, to_json, types_into};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};
use tokio::time::{Instant, sleep};

use crate::{
    cdp::{Pending, SESSION_GONE},
    keys::{self, Key},
    page::Page,
    trace,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

impl Button {
    /// Its place in the DOM's `MouseEvent.buttons`.
    fn bit(self) -> u8 {
        match self {
            Self::Left => 1,
            Self::Right => 2,
            Self::Middle => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// What is pressed right now, and where the pointer is.
#[derive(Default)]
pub struct Held {
    pointer: Point,
    buttons: BTreeSet<Button>,
    /// By their codes.
    keys: BTreeSet<String>,
    modifiers: u8,
    /// What a drag and drop that is under way carries.
    drag: Option<Json>,
    /// The caret was moved since the page was last known to have drawn.
    is_ahead: bool,
    /// What the test waited for appeared since then.
    pub is_fresh: bool,
    /// Text was typed since then.
    has_typed: bool,
}

/// How long a page may take to draw before keys go on without it.
const FRAME_TIMEOUT: Duration = Duration::from_millis(100);
/// How long it may also take to load the fonts of what it shows.
const FONTS_TIMEOUT: Duration = Duration::from_millis(600);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClickOptions {
    button: Button,
    click_count: u32,
    /// Milliseconds between pressing and releasing.
    delay: u64,
    modifiers: Vec<String>,
}

impl Default for ClickOptions {
    fn default() -> Self {
        Self { button: Button::Left, click_count: 1, delay: 0, modifiers: Vec::new() }
    }
}

/// How long to wait before looking again whether something still covers a frame.
const PAUSE: Duration = Duration::from_millis(20);

/// Where to point at an element, and what to check before.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Aim {
    /// Relative to the element's corner; its centre when missing.
    position: Option<Point>,
    /// Skips every check but that the element is visible.
    force: bool,
    /// Does all the checks and moves the pointer there, without clicking.
    trial: bool,
}

#[derive(Debug, Deserialize)]
pub struct Drag<'a> {
    #[serde(borrow)]
    target: &'a RawValue,
    #[serde(borrow)]
    to: &'a RawValue,
    #[serde(default)]
    from_position: Option<Point>,
    #[serde(default)]
    to_position: Option<Point>,
    #[serde(default)]
    force: bool,
    #[serde(default)]
    trial: bool,
    #[serde(default = "one")]
    steps: u32,
}

pub fn one() -> u32 {
    1
}

#[derive(Serialize)]
struct Aimed<'a> {
    target: &'a RawValue,
    position: Option<Point>,
    force: bool,
    enabled: bool,
    press: bool,
}

impl Page {
    // --- mouse ---

    /// Clicks once the element can take it. The page checks where the press landed: if something
    /// moved in between, it swallows the click and we aim again.
    pub async fn click(&self, target: &RawValue, aim: &Aim, options: &ClickOptions, deadline: Instant) -> Result<()> {
        let modifiers = wanted_modifiers(&options.modifiers)?;
        let press = !aim.force && !aim.trial;
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: true, press };
        loop {
            let (point, frame) = self.aim(&aimed, deadline).await?;
            if aim.trial {
                return self.move_with(point, modifiers, deadline).await;
            }
            self.before_input(Some(point), Some(target)).await;
            let has_landed = async {
                self.click_at(point, options, modifiers).await?;
                let asked = to_json(&json!({ "inFrame": frame != self.root() }))?;
                // When the document is gone, the click landed and navigated.
                let has_landed = !press || self.inject_in(&frame, "landed", &asked, deadline).await?.unwrap_or(true);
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
            Err(error) if self.tab.state.borrow().closed || error.message.contains(SESSION_GONE) => Ok(None),
            outcome => outcome.map(Some),
        }
    }

    /// Waits until an element can be pointed at. Answers where it is in the window, and its frame.
    async fn aim(&self, aimed: &Aimed<'_>, deadline: Instant) -> Result<(Point, String)> {
        loop {
            let argument = |target: &RawValue| to_json(&Aimed { target, ..*aimed }).unwrap_or_else(|_| RawValue::NULL.to_owned());
            let (point, frame) = self.inject_at(aimed.target, "aim", argument, deadline).await?;
            match self.outwards(&frame, point, aimed.force).await? {
                Ok(point) => return Ok((point, frame)),
                Err(reason) if Instant::now() >= deadline => return Err(PluginError::timeout(reason)),
                Err(_) => sleep(PAUSE).await,
            }
        }
    }

    async fn click_at(&self, point: Point, options: &ClickOptions, modifiers: Option<u8>) -> Result<()> {
        self.held().pointer = point;
        let (before, mut sent) = self.hold_modifiers(modifiers)?;
        sent.push(self.mouse("mouseMoved", None, 0));
        for count in 1..=options.click_count {
            sent.push(self.mouse("mousePressed", Some(options.button), count));
            if options.delay > 0 {
                sleep(Duration::from_millis(options.delay)).await;
            }
            sent.push(self.mouse("mouseReleased", Some(options.button), count));
        }
        sent.extend(self.hold_modifiers(before)?.1);
        for reply in sent {
            reply.await?;
        }
        Ok(())
    }

    pub async fn hover(&self, target: &RawValue, aim: &Aim, modifiers: &[String], deadline: Instant) -> Result<()> {
        let modifiers = wanted_modifiers(modifiers)?;
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: false, press: false };
        let (point, _) = self.aim(&aimed, deadline).await?;
        self.before_input(Some(point), Some(target)).await;
        self.move_with(point, modifiers, deadline).await
    }

    async fn move_with(&self, point: Point, modifiers: Option<u8>, deadline: Instant) -> Result<()> {
        let (before, pressed) = self.hold_modifiers(modifiers)?;
        self.move_once(point, deadline).await?;
        for reply in pressed.into_iter().chain(self.hold_modifiers(before)?.1) {
            reply.await?;
        }
        Ok(())
    }

    pub async fn move_to(&self, point: Point, steps: u32, deadline: Instant) -> Result<()> {
        let from = self.held().pointer;
        for step in 1..=steps.max(1) {
            let part = f64::from(step) / f64::from(steps.max(1));
            let between = |from: f64, to: f64| from + (to - from) * part;
            self.move_once(Point { x: between(from.x, point.x), y: between(from.y, point.y) }, deadline).await?;
        }
        Ok(())
    }

    /// Moving with the left button down can start a drag and drop. The system would take that over, so we ask
    /// the browser to hand it to us, and move what is dragged ourselves.
    async fn move_once(&self, point: Point, deadline: Instant) -> Result<()> {
        let (dragging, pressed) = {
            let mut held = self.held();
            held.pointer = point;
            (held.drag.is_some(), held.buttons.contains(&Button::Left))
        };
        if dragging {
            return self.drag_event("dragOver").await;
        }
        if !pressed {
            return self.mouse("mouseMoved", None, 0).await.map(drop);
        }
        self.send("Input.setInterceptDrags", json!({ "enabled": true })).await?;
        self.tab.state.send_modify(|state| state.drag = None);
        self.inject::<()>("watch_drag", &(), deadline).await?;
        self.mouse("mouseMoved", Some(Button::Left), 0).await?;
        let started = self.inject::<bool>("drag_started", &(), deadline).await?;
        if started {
            self.wait(deadline, || "the browser did not hand over what is dragged".into(), |s| s.drag.is_some()).await?;
            let data = self.tab.state.borrow().drag.clone();
            self.held().drag = data;
            self.drag_event("dragEnter").await?;
        }
        self.send("Input.setInterceptDrags", json!({ "enabled": false })).await.map(drop)
    }

    pub async fn mouse_down(&self, button: Button, count: u32) -> Result<()> {
        if self.held().drag.is_some() {
            return Ok(());
        }
        let sent = self.mouse("mousePressed", Some(button), count);
        self.held().buttons.insert(button);
        sent.await.map(drop)
    }

    pub async fn mouse_up(&self, button: Button, count: u32, deadline: Instant) -> Result<()> {
        self.held().buttons.remove(&button);
        if self.held().drag.is_some() {
            let dropped = self.drag_event("drop").await;
            self.held().drag = None;
            dropped?;
        } else {
            self.mouse("mouseReleased", Some(button), count).await?;
        }
        self.settle(&self.root(), deadline).await
    }

    pub async fn tap(&self, target: &RawValue, aim: &Aim, deadline: Instant) -> Result<()> {
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: true, press: false };
        let (point, _) = self.aim(&aimed, deadline).await?;
        self.before_input(Some(point), Some(target)).await;
        if aim.trial { Ok(()) } else { self.tap_at(point, deadline).await }
    }

    pub async fn tap_at(&self, point: Point, deadline: Instant) -> Result<()> {
        let modifiers = self.held().modifiers;
        let touch = |kind: &str, points: &[Point]| {
            self.send("Input.dispatchTouchEvent", json!({ "type": kind, "touchPoints": points, "modifiers": modifiers }))
        };
        let (start, end) = (touch("touchStart", &[point]), touch("touchEnd", &[]));
        let done = async {
            start.await?;
            end.await?;
            self.settle(&self.root(), deadline).await
        };
        self.unless_closed(done.await).map(drop)
    }

    pub async fn wheel(&self, x: f64, y: f64) -> Result<()> {
        let (Point { x: left, y: top }, modifiers) = {
            let held = self.held();
            (held.pointer, held.modifiers)
        };
        let turned = json!({ "type": "mouseWheel", "x": left, "y": top, "deltaX": x, "deltaY": y, "modifiers": modifiers });
        self.send("Input.dispatchMouseEvent", turned).await.map(drop)
    }

    pub async fn drag(&self, drag: &Drag<'_>, deadline: Instant) -> Result<()> {
        let aimed = |target, position| Aimed { target, position, force: drag.force, enabled: false, press: false };
        let (start, _) = self.aim(&aimed(drag.target, drag.from_position), deadline).await?;
        self.before_input(Some(start), Some(drag.target)).await;
        if !drag.trial {
            self.move_once(start, deadline).await?;
            self.mouse_down(Button::Left, 1).await?;
        }
        let end = self.aim(&aimed(drag.to, drag.to_position), deadline).await;
        if drag.trial {
            return end.map(drop);
        }
        let moved = match end {
            Ok((end, _)) => self.move_to(end, drag.steps, deadline).await,
            Err(error) => Err(error),
        };
        let released = self.mouse_up(Button::Left, 1, deadline).await;
        moved.and(released)
    }

    /// Presses and releases modifier keys until exactly the wanted ones are down, if any are wanted.
    /// Answers which ones were down before.
    fn hold_modifiers(&self, wanted: Option<u8>) -> Result<(Option<u8>, Vec<Pending>)> {
        let Some(wanted) = wanted else { return Ok((None, Vec::new())) };
        let before = self.held().modifiers;
        let mut sent = Vec::new();
        for name in ["Alt", "Control", "Meta", "Shift"] {
            let bit = keys::modifier_bit(name).unwrap_or(0);
            match (wanted & bit != 0, before & bit != 0) {
                (true, false) => sent.push(self.key_down(name)?),
                (false, true) => sent.push(self.key_up(name)?),
                _ => {}
            }
        }
        Ok((Some(before), sent))
    }

    /// Sends a mouse event at the pointer.
    fn mouse(&self, kind: &str, button: Option<Button>, count: u32) -> Pending {
        let event = {
            let mut held = self.held();
            held.is_ahead |= kind == "mouseReleased";
            let mut buttons = held.buttons.iter().fold(0, |bits, button| bits | button.bit());
            if kind == "mousePressed" {
                buttons |= button.map_or(0, Button::bit);
            }
            json!({
                "type": kind, "x": held.pointer.x, "y": held.pointer.y, "clickCount": count,
                "button": button.map_or(json!("none"), |button| json!(button)), "buttons": buttons,
                "modifiers": held.modifiers,
            })
        };
        self.send("Input.dispatchMouseEvent", event)
    }

    async fn drag_event(&self, kind: &str) -> Result<()> {
        let event = {
            let held = self.held();
            json!({ "type": kind, "x": held.pointer.x, "y": held.pointer.y, "data": held.drag, "modifiers": held.modifiers })
        };
        self.send("Input.dispatchDragEvent", event).await.map(drop)
    }

    // --- keyboard ---

    pub async fn fill(&self, target: &RawValue, text: &str, deadline: Instant) -> Result<Typed> {
        let known = OnceLock::new();
        self.typing(target, text, &known, self.fill_in(target, text, deadline, &known)).await
    }

    /// Does `work`, which types `text` into `target`, and says what kind of field that is if it takes long or fails.
    pub async fn typing<T>(
        &self,
        target: &RawValue,
        text: &str,
        known: &OnceLock<bool>,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        /// Nearly every field has its text by then, and nobody has to ask.
        const LONG: Duration = Duration::from_millis(200);
        let tell = || async {
            let is_secret = match known.get() {
                Some(is_secret) => Some(*is_secret),
                None => {
                    let asked = self.inject_at(target, "hides_text", RawValue::to_owned, Instant::now() + LONG).await;
                    asked.ok().and_then(|(is_secret, _): (Option<bool>, _)| is_secret)
                }
            };
            is_secret.map(|is_secret| types_into(text, is_secret)).is_some()
        };
        let watch = async {
            loop {
                sleep(LONG).await;
                if tell().await {
                    return pending().await;
                }
            }
        };
        let outcome = tokio::select! {
            biased;
            outcome = work => outcome,
            outcome = watch => outcome,
        };
        if outcome.is_err() {
            tell().await;
        }
        outcome
    }

    async fn fill_in(&self, target: &RawValue, text: &str, deadline: Instant, known: &OnceLock<bool>) -> Result<Typed> {
        if trace::is_on() {
            self.focus(target, deadline).await?;
            self.before_input(None, Some(target)).await;
        }
        // Between selecting and typing, the page could set a value that the text then follows.
        self.catch_up().await;
        // Inputs such as dates take a value directly; text is typed over the selection.
        let ((is_typed, is_secret), _): ((bool, bool), _) =
            self.inject_at(target, "prepare_fill", |target| json!({ "target": target, "text": text }), deadline).await?;
        let _ = known.set(is_secret);
        if is_typed {
            if text.is_empty() {
                // It is selected already, and the page must not change that now.
                self.held().has_typed = false;
                self.press("Delete", deadline).await?;
            } else {
                self.held().has_typed = true;
                self.send("Input.insertText", json!({ "text": text })).await?;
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

    /// Editors put the caret behind what was typed once they have drawn it, so a key that types nothing itself comes after that.
    pub async fn catch_up_for(&self, key: &str, modifiers: u8) {
        let types = keys::lookup(key, false).is_some_and(|key| key.text.is_some());
        {
            let mut held = self.held();
            let is_command = !types || (held.modifiers | modifiers) & !keys::SHIFT != 0;
            held.is_fresh |= held.has_typed && is_command && keys::modifier_bit(key).is_none();
        }
        self.catch_up().await;
    }

    /// Waits until what the test saw appear is drawn. Pages often change once more then.
    pub async fn let_draw(&self) {
        if std::mem::take(&mut self.held().is_fresh) {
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

    pub async fn insert_text(&self, text: &str) -> Result<()> {
        self.catch_up().await;
        self.held().has_typed = true;
        self.send("Input.insertText", json!({ "text": text })).await.map(drop)
    }

    pub async fn press(&self, chord: &str, deadline: Instant) -> Result<()> {
        let (modifiers, last) = keys::split_chord(chord);
        let bits = modifier_bits(&modifiers)?;
        keys::lookup(last, false).ok_or_else(|| unknown_key(last))?;
        self.catch_up_for(last, bits).await;

        let mut sent = Vec::new();
        for modifier in &modifiers {
            sent.push(self.key_down(modifier)?);
        }
        sent.push(self.key_down(last)?);
        sent.push(self.key_up(last)?);
        for modifier in modifiers.iter().rev() {
            sent.push(self.key_up(modifier)?);
        }
        let done = async {
            for reply in sent {
                reply.await?;
            }
            self.settle(&self.root(), deadline).await
        };
        self.unless_closed(done.await).map(drop)
    }

    pub fn key_down(&self, name: &str) -> Result<Pending> {
        let mut held = self.held();
        let mut key = keys::lookup(name, held.modifiers & keys::SHIFT != 0).ok_or_else(|| unknown_key(name))?;
        held.modifiers |= keys::modifier_bit(&key.key).unwrap_or(0);
        let repeats = !held.keys.insert(key.code.clone()) && !key.code.is_empty();
        let modifiers = held.modifiers;
        drop(held);

        if modifiers & !keys::SHIFT != 0 {
            key.text = None;
        }
        self.held().has_typed |= key.text.is_some();
        let commands = if cfg!(target_os = "macos") { keys::mac_commands(modifiers, &key.code) } else { &[] };
        let kind = if key.text.is_some() { "keyDown" } else { "rawKeyDown" };
        Ok(self.key_event(kind, modifiers, &key, repeats, commands))
    }

    pub fn key_up(&self, name: &str) -> Result<Pending> {
        let mut held = self.held();
        let mut key = keys::lookup(name, held.modifiers & keys::SHIFT != 0).ok_or_else(|| unknown_key(name))?;
        held.modifiers &= !keys::modifier_bit(&key.key).unwrap_or(0);
        held.keys.remove(&key.code);
        let modifiers = held.modifiers;
        drop(held);
        key.text = None;
        Ok(self.key_event("keyUp", modifiers, &key, false, &[]))
    }

    fn key_event(&self, kind: &str, modifiers: u8, key: &Key, repeats: bool, commands: &[&str]) -> Pending {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct KeyEvent<'a> {
            r#type: &'a str,
            modifiers: u8,
            auto_repeat: bool,
            #[serde(flatten)]
            key: &'a Key,
            #[serde(skip_serializing_if = "<[_]>::is_empty")]
            commands: &'a [&'a str],
        }
        self.send("Input.dispatchKeyEvent", KeyEvent { r#type: kind, modifiers, auto_repeat: repeats, key, commands })
    }

    /// Lets go of everything and takes the pointer off the page.
    pub fn release_input(&self) -> Vec<Pending> {
        let held = std::mem::take(&mut *self.held());
        let away = json!({ "type": "mouseMoved", "x": -1, "y": -1 });
        let mut sent = Vec::new();
        for button in held.buttons {
            let release = json!({ "type": "mouseReleased", "x": -1, "y": -1, "button": button, "clickCount": 1 });
            sent.push(self.send("Input.dispatchMouseEvent", release));
        }
        if held.pointer != Point::default() {
            sent.push(self.send("Input.dispatchMouseEvent", away));
        }
        sent
    }
}

fn unknown_key(name: &str) -> PluginError {
    PluginError::invalid(format!("unknown key `{name}`"))
}

/// The modifiers an action asks for. One that names none leaves the held ones alone.
fn wanted_modifiers(names: &[String]) -> Result<Option<u8>> {
    let bits = modifier_bits(names)?;
    Ok((!names.is_empty()).then_some(bits))
}

fn modifier_bits(names: &[impl AsRef<str>]) -> Result<u8> {
    names.iter().try_fold(0, |bits, name| {
        let name = name.as_ref();
        keys::modifier_bit(name).map(|bit| bits | bit).ok_or_else(|| PluginError::invalid(format!("unknown modifier `{name}`")))
    })
}
