//! Mouse and keyboard, as a person at the page would use them.

use std::{
    collections::BTreeSet,
    future::pending,
    sync::{OnceLock, atomic::Ordering},
    time::Duration,
};

use everytest_plugin_sdk::{Json, PluginError, Result, Typed, phases, to_json, types_into};
use everytest_web::{
    keys::{self, Key, modifier_bits, unknown_key, wanted_modifiers},
    params::{Aim, Aimed, Button, ClickOptions, Drag, Point},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};
use tokio::{
    sync::watch,
    time::{Instant, sleep, timeout_at},
};

use crate::{
    cdp::{Pending, SESSION_GONE},
    keys::{mac_commands, moves_caret},
    page::Page,
    trace,
};

/// Where an element can be pointed at, and whether a canvas is there.
#[derive(Deserialize)]
struct Spot {
    #[serde(flatten)]
    point: Point,
    on_canvas: bool,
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
const FRAME_TIMEOUT: Duration = Duration::from_secs(1);
/// How long it may also take to load the fonts of what it shows.
const FONTS_TIMEOUT: Duration = Duration::from_millis(1500);

/// How far input that the test did not wait for is ahead of what comes after it.
const HEAD_START: Duration = Duration::from_millis(100);

/// How long to wait before looking again whether something still covers a frame.
const PAUSE: Duration = Duration::from_millis(20);
/// How long frames have to say whether a password is typed there.
const FRAMES_ANSWER: Duration = Duration::from_millis(500);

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

    // --- mouse ---

    /// Clicks once the element can take it. The page checks where the press landed: if something
    /// moved in between, it swallows the click and we aim again.
    pub async fn click(&self, target: &RawValue, aim: &Aim, options: &ClickOptions, deadline: Instant) -> Result<()> {
        let modifiers = wanted_modifiers(&options.modifiers)?;
        let press = !aim.force && !aim.trial;
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: true, press, after_script: false };
        loop {
            let (Spot { point, on_canvas }, frame) = self.aim(&aimed, deadline).await?;
            if aim.trial {
                return self.move_with(point, modifiers, deadline).await;
            }
            self.before_input(Some(point), Some(target)).await;
            let has_landed = async {
                self.click_at(point, options, modifiers, on_canvas.then_some((&*frame, deadline))).await?;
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
    async fn aim(&self, aimed: &Aimed<'_>, deadline: Instant) -> Result<(Spot, String)> {
        let aimed = &Aimed { after_script: self.has_run_script.swap(false, Ordering::Relaxed), ..*aimed };
        loop {
            let argument = |target: &RawValue| to_json(&Aimed { target, ..*aimed }).unwrap_or_else(|_| RawValue::NULL.to_owned());
            let (spot, frame): (Spot, _) = self.inject_at(aimed.target, "aim", argument, deadline).await?;
            match self.outwards(&frame, spot.point, aimed.force).await? {
                Ok(point) => return Ok((Spot { point, ..spot }, frame)),
                Err(reason) if Instant::now() >= deadline => return Err(PluginError::timeout(reason)),
                Err(_) => phases::spend(phases::COVERED, sleep(PAUSE)).await,
            }
        }
    }

    /// A canvas that is `drawn_in` a frame is drawn once more between the move and the press: what it shows, and where,
    /// is only known to the page, which goes by its last picture.
    async fn click_at(
        &self,
        point: Point,
        options: &ClickOptions,
        modifiers: Option<u8>,
        drawn_in: Option<(&str, Instant)>,
    ) -> Result<()> {
        self.held().pointer = point;
        let (before, mut sent) = self.hold_modifiers(modifiers)?;
        sent.push(self.mouse("mouseMoved", None, 0));
        if let Some((frame, deadline)) = drawn_in {
            reacted(sent.drain(..)).await?;
            self.inject_in::<()>(frame, "drawn", RawValue::NULL, deadline).await?;
        }
        for count in 1..=options.click_count {
            sent.push(self.mouse("mousePressed", Some(options.button), count));
            if options.delay > 0 {
                sleep(Duration::from_millis(options.delay)).await;
            }
            sent.push(self.mouse("mouseReleased", Some(options.button), count));
        }
        sent.extend(self.hold_modifiers(before)?.1);
        reacted(sent).await
    }

    pub async fn hover(&self, target: &RawValue, aim: &Aim, modifiers: &[String], deadline: Instant) -> Result<()> {
        let modifiers = wanted_modifiers(modifiers)?;
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: false, press: false, after_script: false };
        let (Spot { point, .. }, _) = self.aim(&aimed, deadline).await?;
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
        let aimed = Aimed { target, position: aim.position, force: aim.force, enabled: true, press: false, after_script: false };
        let (Spot { point, .. }, _) = self.aim(&aimed, deadline).await?;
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
            reacted([start, end]).await?;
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
        reacted([self.send("Input.dispatchMouseEvent", turned)]).await
    }

    pub async fn drag(&self, drag: &Drag<'_>, deadline: Instant) -> Result<()> {
        let aimed =
            |target, position| Aimed { target, position, force: drag.force, enabled: false, press: false, after_script: false };
        let (Spot { point: start, .. }, _) = self.aim(&aimed(drag.target, drag.from_position), deadline).await?;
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
            Ok((Spot { point: end, .. }, _)) => self.move_to(end, drag.steps, deadline).await,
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
                reacted([self.send("Input.insertText", json!({ "text": text }))]).await?;
            }
        }
        Ok(Typed { is_secret })
    }

    /// Whether typing goes where a password goes, or into a frame that has the focus in such a place or does not say.
    pub async fn types_secret(&self, deadline: Instant) -> Result<Typed> {
        if let Some(is_secret) = self.inject("types_secret", &(), deadline).await? {
            return Ok(Typed { is_secret });
        }
        let frames: Vec<String> = self.tab.state.borrow().frames.keys().cloned().collect();
        let (nothing, deadline) = (to_json(&())?, deadline.min(Instant::now() + FRAMES_ANSWER));
        for frame in frames {
            let answer = self.inject_in::<Option<bool>>(&frame, "types_secret", &nothing, deadline).await;
            if !matches!(answer, Ok(Some(None | Some(false)))) {
                return Ok(Typed { is_secret: true });
            }
        }
        Ok(Typed { is_secret: false })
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
    pub async fn catch_up_for(&self, key: &str, modifiers: u8) {
        {
            let mut held = self.held();
            let moves_caret = keys::lookup(key, false).is_some_and(|key| moves_caret(held.modifiers | modifiers, &key.code));
            held.is_fresh |= held.has_typed && moves_caret;
        }
        self.catch_up().await;
    }

    /// Waits until what the test saw appear is drawn. Pages often change once more then.
    pub async fn let_draw(&self) {
        if std::mem::take(&mut self.held().is_fresh) {
            self.held().has_typed = false;
            let began = Instant::now();
            let _: Result<()> = self.inject("drawn", &(), began + FRAME_TIMEOUT).await;
            phases::note(phases::NOTICE, Some("drawing".to_owned()), began, began.elapsed());
        }
    }

    /// Waits until a script that measures the page sees what a person would.
    pub async fn load_fonts(&self) {
        let is_fresh = std::mem::take(&mut self.held().is_fresh);
        let argument = json!({ "isFresh": is_fresh });
        let began = Instant::now();
        let _: Result<()> = self.inject("fonts_loaded", &argument, began + FONTS_TIMEOUT).await;
        phases::note(phases::NOTICE, Some("fonts".to_owned()), began, began.elapsed());
    }

    pub async fn focus(&self, target: &RawValue, deadline: Instant) -> Result<()> {
        self.catch_up().await;
        let (moves_caret, _): (bool, _) = self.inject_at(target, "focus", RawValue::to_owned, deadline).await?;
        self.held().is_ahead |= moves_caret;
        Ok(())
    }

    pub async fn select_text(&self, target: &RawValue, deadline: Instant) -> Result<()> {
        self.catch_up().await;
        let ((), _) = self.inject_at(target, "select_text", RawValue::to_owned, deadline).await?;
        self.held().is_ahead = true;
        Ok(())
    }

    pub async fn insert_text(&self, text: &str) -> Result<()> {
        self.catch_up().await;
        self.held().has_typed = true;
        reacted([self.send("Input.insertText", json!({ "text": text }))]).await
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
            reacted(sent).await?;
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
        let commands = if cfg!(target_os = "macos") { mac_commands(modifiers, &key.code) } else { &[] };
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

/// The browser answers an input once the page has reacted.
async fn reacted(sent: impl IntoIterator<Item = Pending>) -> Result<()> {
    let replies = async {
        for reply in sent {
            reply.await?;
        }
        Ok(())
    };
    phases::spend(phases::HANDLE, replies).await
}
