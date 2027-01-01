//! A display of X11 that nobody sees, with all that belongs to one: whoever places the windows, a mouse, a keyboard and a
//! clipboard.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

use everytest_app_sdk::{Area, Point};
use everytest_plugin_sdk::{PluginError, Result};
use tokio::sync::watch;
use x11rb::{
    COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE,
    connection::Connection,
    errors::ReplyError,
    protocol::{Event, xproto::*, xtest::ConnectionExt as _},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::{
    display::{Button, SIZE, Window},
    keys::SHIFT,
};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        COPIED,
        INCR,
        TARGETS,
        UTF8_STRING,
        TEXT: b"text/plain;charset=utf-8",
        WM_DELETE_WINDOW,
        WM_PROTOCOLS,
        WM_STATE,
        WM_TAKE_FOCUS,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_SUPPORTED,
        _NET_SUPPORTING_WM_CHECK,
        _NET_WM_NAME,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WM_STATE_MODAL,
    }
}

/// How far each window is from the one before.
const STEP: i16 = 24;
const ANSWERS_WITHIN: Duration = Duration::from_secs(2);
/// More of a text than this is not read, in units of four bytes.
const LONGEST_TEXT: u32 = 1 << 20;

pub struct X11 {
    connection: RustConnection,
    root: Drawable,
    /// Owns the clipboard for tests.
    own: u32,
    atoms: Atoms,
    changes: Arc<watch::Sender<u64>>,
    state: Mutex<State>,
    copied: Condvar,
}

#[derive(Default)]
struct State {
    /// Those of the app, the frontmost last.
    windows: Vec<u32>,
    placed: i16,
    /// What a test put on the clipboard, for as long as nobody else puts something there.
    clipboard: Option<String>,
    /// What came for whoever asked for the clipboard.
    answer: Option<Option<String>>,
    keyboard: Keyboard,
    clicked: Option<(Instant, Point)>,
}

#[derive(Default)]
struct Keyboard {
    /// The key of each symbol, and whether that takes the shift key.
    keys: HashMap<u32, (u8, bool)>,
    /// Keys that write nothing yet, or that have not been used for the longest time.
    spare: VecDeque<(u8, Option<u32>)>,
    per_key: u8,
}

fn failed(error: impl Into<ReplyError>) -> PluginError {
    PluginError::internal(format!("the display does not answer: {}", error.into()))
}

/// Something an app did itself may have made this impossible in the meantime, such as closing the window.
fn may_fail<T, E>(_: std::result::Result<T, E>) {}

impl X11 {
    pub fn connect(name: &str, changes: Arc<watch::Sender<u64>>) -> Result<Arc<Self>> {
        let (connection, screen) =
            x11rb::connect(Some(name)).map_err(|error| PluginError::internal(format!("cannot use the display: {error}")))?;
        let root = connection.setup().roots[screen].root;
        let own = connection.generate_id().map_err(PluginError::internal)?;
        let atoms = Atoms::new(&connection).map_err(failed)?.reply().map_err(failed)?;
        let this = Self { connection, root, own, atoms, changes, state: Mutex::default(), copied: Condvar::new() };
        this.manage()?;
        this.state.lock().unwrap().keyboard = this.keyboard()?;
        let this = Arc::new(this);
        let listener = Arc::clone(&this);
        thread::spawn(move || {
            while let Ok(event) = listener.connection.wait_for_event() {
                listener.hear(event);
                may_fail(listener.connection.flush());
            }
            listener.changes.send_modify(|changes| *changes += 1);
        });
        Ok(this)
    }

    /// Says that windows are placed here, which apps wait for.
    fn manage(&self) -> Result<()> {
        let Self { connection, root, own, atoms, .. } = self;
        let wanted = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        let on_root = ChangeWindowAttributesAux::new().event_mask(wanted);
        connection.change_window_attributes(*root, &on_root).map_err(failed)?.check().map_err(failed)?;
        let plain = CreateWindowAux::new().override_redirect(1);
        connection
            .create_window(COPY_DEPTH_FROM_PARENT, *own, *root, -1, -1, 1, 1, 0, WindowClass::INPUT_OUTPUT, 0, &plain)
            .map_err(failed)?;
        for window in [*root, *own] {
            connection
                .change_property32(PropMode::REPLACE, window, atoms._NET_SUPPORTING_WM_CHECK, AtomEnum::WINDOW, &[*own])
                .map_err(failed)?;
        }
        let known = [
            atoms._NET_ACTIVE_WINDOW,
            atoms._NET_CLIENT_LIST,
            atoms._NET_SUPPORTING_WM_CHECK,
            atoms._NET_WM_NAME,
            atoms._NET_WM_STATE,
            atoms._NET_WM_STATE_FULLSCREEN,
            atoms._NET_WM_STATE_MAXIMIZED_HORZ,
            atoms._NET_WM_STATE_MAXIMIZED_VERT,
            atoms._NET_WM_STATE_MODAL,
        ];
        connection
            .change_property8(PropMode::REPLACE, *own, atoms._NET_WM_NAME, atoms.UTF8_STRING, b"everytest")
            .map_err(failed)?;
        connection.change_property32(PropMode::REPLACE, *root, atoms._NET_SUPPORTED, AtomEnum::ATOM, &known).map_err(failed)?;
        connection.sync().map_err(failed)
    }

    // --- windows ---

    fn hear(&self, event: Event) {
        match event {
            Event::MapRequest(event) => self.place(event.window),
            Event::ConfigureRequest(event) => {
                may_fail(self.connection.configure_window(event.window, &ConfigureWindowAux::from_configure_request(&event)));
            }
            Event::UnmapNotify(event) => self.forget(event.window),
            Event::DestroyNotify(event) => self.forget(event.window),
            Event::ClientMessage(event) if event.type_ == self.atoms._NET_ACTIVE_WINDOW => self.raise(event.window),
            Event::ClientMessage(event) if event.type_ == self.atoms._NET_WM_STATE => {
                let [action, first, second, ..] = event.data.as_data32();
                self.fill(event.window, action, &[first, second]);
            }
            Event::SelectionClear(_) => self.state.lock().unwrap().clipboard = None,
            Event::SelectionRequest(event) => self.hand_over(&event),
            Event::SelectionNotify(event) if event.requestor == self.own => {
                self.state.lock().unwrap().answer = Some((event.property != NONE).then(|| self.take_copied()).flatten());
                self.copied.notify_all();
            }
            Event::MapNotify(_) | Event::ConfigureNotify(_) => {}
            _ => return,
        }
        self.changes.send_modify(|changes| *changes += 1);
    }

    fn values(&self, window: u32, property: Atom, kind: Atom) -> Vec<u32> {
        let asked = self.connection.get_property(false, window, property, kind, 0, 64).ok().and_then(|asked| asked.reply().ok());
        asked.and_then(|answer| Some(answer.value32()?.collect())).unwrap_or_default()
    }

    fn area(&self, window: u32) -> Option<Area> {
        let place = self.connection.get_geometry(window).ok()?.reply().ok()?;
        let (left, top) = (f64::from(place.x), f64::from(place.y));
        Some(Area { left, top, right: left + f64::from(place.width), bottom: top + f64::from(place.height) })
    }

    /// Shows a new window: over the one it belongs to, or a bit apart from the last one.
    fn place(&self, window: u32) {
        let (atoms, connection) = (&self.atoms, &self.connection);
        let owner = self.values(window, AtomEnum::WM_TRANSIENT_FOR.into(), AtomEnum::WINDOW.into()).first().copied();
        let area = self.area(window).unwrap_or_default();
        if area.left == 0.0 && area.top == 0.0 {
            let owner = owner.filter(|owner| *owner != self.root).and_then(|owner| self.area(owner));
            let (x, y) = if let Some(owner) = owner {
                let (from, size) = (owner.middle(), area.middle());
                #[expect(clippy::cast_possible_truncation, reason = "it is a place on a small screen")]
                (from.x.max(size.x) as i32 - size.x as i32, from.y.max(size.y) as i32 - size.y as i32)
            } else {
                let placed = &mut self.state.lock().unwrap().placed;
                let at = i32::from(*placed);
                *placed = (*placed + STEP) % (STEP * 8);
                (at, at)
            };
            may_fail(connection.configure_window(window, &ConfigureWindowAux::new().x(x).y(y)));
        }
        const NORMAL: u32 = 1;
        may_fail(connection.change_property32(PropMode::REPLACE, window, atoms.WM_STATE, atoms.WM_STATE, &[NORMAL, NONE]));
        let wanted = self.values(window, atoms._NET_WM_STATE, AtomEnum::ATOM.into());
        if self.fills(&wanted) {
            self.fill(window, 1, &wanted);
        }
        may_fail(connection.map_window(window));
        self.state.lock().unwrap().windows.push(window);
        self.raise(window);
    }

    fn fills(&self, states: &[u32]) -> bool {
        states.contains(&self.atoms._NET_WM_STATE_FULLSCREEN) || states.contains(&self.atoms._NET_WM_STATE_MAXIMIZED_VERT)
    }

    /// Lets a window take the whole screen, or gives it back the half of it.
    fn fill(&self, window: u32, action: u32, about: &[u32]) {
        const REMOVE: u32 = 0;
        const TOGGLE: u32 = 2;
        let mut states = self.values(window, self.atoms._NET_WM_STATE, AtomEnum::ATOM.into());
        let has_all = about.iter().all(|state| *state == NONE || states.contains(state));
        let is_wanted = action != REMOVE && !(action == TOGGLE && has_all);
        let was_full = self.fills(&states);
        states.retain(|state| !about.contains(state));
        if is_wanted {
            states.extend(about.iter().filter(|state| **state != NONE));
        }
        let kind = AtomEnum::ATOM;
        may_fail(self.connection.change_property32(PropMode::REPLACE, window, self.atoms._NET_WM_STATE, kind, &states));
        let (width, height) = (u32::from(SIZE.0), u32::from(SIZE.1));
        let place = match (was_full, self.fills(&states)) {
            (_, true) => ConfigureWindowAux::new().x(0).y(0).width(width).height(height),
            (true, false) => ConfigureWindowAux::new().width(width / 2).height(height / 2),
            _ => return,
        };
        may_fail(self.connection.configure_window(window, &place));
    }

    fn forget(&self, window: u32) {
        let (was_front, next) = {
            let windows = &mut self.state.lock().unwrap().windows;
            let was_front = windows.last() == Some(&window);
            windows.retain(|other| *other != window);
            (was_front, windows.last().copied())
        };
        if let Some(next) = next.filter(|_| was_front) {
            self.raise(next);
        }
    }

    pub fn raise(&self, window: u32) {
        let (atoms, connection) = (&self.atoms, &self.connection);
        {
            let windows = &mut self.state.lock().unwrap().windows;
            if !windows.contains(&window) {
                return;
            }
            windows.retain(|other| *other != window);
            windows.push(window);
            let kind = AtomEnum::WINDOW;
            may_fail(connection.change_property32(PropMode::REPLACE, self.root, atoms._NET_CLIENT_LIST, kind, windows));
            may_fail(connection.change_property32(PropMode::REPLACE, self.root, atoms._NET_ACTIVE_WINDOW, kind, &[window]));
        }
        may_fail(connection.configure_window(window, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE)));
        may_fail(connection.set_input_focus(InputFocus::PARENT, window, CURRENT_TIME));
        self.tell(window, atoms.WM_TAKE_FOCUS);
        may_fail(connection.flush());
    }

    /// Tells a window something that it said it wants to know.
    fn tell(&self, window: u32, what: Atom) -> bool {
        let atoms = &self.atoms;
        let takes = self.values(window, atoms.WM_PROTOCOLS, AtomEnum::ATOM.into()).contains(&what);
        if takes {
            let message = ClientMessageEvent::new(32, window, atoms.WM_PROTOCOLS, [what, CURRENT_TIME, 0, 0, 0]);
            may_fail(self.connection.send_event(false, window, EventMask::NO_EVENT, message));
        }
        takes
    }

    pub fn close(&self, window: u32) {
        if !self.tell(window, self.atoms.WM_DELETE_WINDOW) {
            may_fail(self.connection.kill_client(window));
        }
        may_fail(self.connection.flush());
    }

    /// The frontmost first. Menus and the like are in front of all others.
    pub fn windows(&self) -> Vec<Window> {
        let managed: HashSet<_> = self.state.lock().unwrap().windows.iter().copied().collect();
        let tree = self.connection.query_tree(self.root).ok().and_then(|asked| asked.reply().ok());
        let children = tree.map(|tree| tree.children).unwrap_or_default();
        let window = |id: u32| {
            let is_popup = !managed.contains(&id);
            if is_popup && self.connection.get_window_attributes(id).ok()?.reply().ok()?.map_state != MapState::VIEWABLE {
                return None;
            }
            let title = self.connection.get_property(false, id, self.atoms._NET_WM_NAME, self.atoms.UTF8_STRING, 0, 1024);
            let title = title.ok()?.reply().ok()?.value;
            let area = self.area(id)?;
            let is_modal =
                self.values(id, self.atoms._NET_WM_STATE, AtomEnum::ATOM.into()).contains(&self.atoms._NET_WM_STATE_MODAL);
            Some(Window { id: id.into(), title: String::from_utf8_lossy(&title).into_owned(), area, is_popup, is_modal })
        };
        children.into_iter().rev().filter(|id| *id != self.own).filter_map(window).collect()
    }

    // --- mouse ---

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<()> {
        self.connection.xtest_fake_input(kind, detail, CURRENT_TIME, self.root, x, y, 0).map_err(failed)?;
        Ok(())
    }

    #[expect(clippy::cast_possible_truncation, reason = "it is a place on a small screen")]
    pub fn point_at(&self, point: Point) -> Result<()> {
        self.fake(MOTION_NOTIFY_EVENT, 0, point.x as i16, point.y as i16)?;
        self.connection.flush().map_err(failed)
    }

    /// Keeps what comes from counting as one with the click before it.
    pub fn part_from_last_click(&self, point: Point) {
        const DOUBLE_CLICK: Duration = Duration::from_millis(400);
        const NEAR: f64 = 8.0;
        let is_near = |other: &Point| (point.x - other.x).abs() < NEAR && (point.y - other.y).abs() < NEAR;
        let last = self.state.lock().unwrap().clicked.replace((Instant::now(), point));
        if let Some((at, _)) = last.filter(|(_, last)| is_near(last)) {
            let left = DOUBLE_CLICK.saturating_sub(at.elapsed());
            thread::sleep(left);
            self.state.lock().unwrap().clicked = Some((Instant::now(), point));
        }
    }

    pub fn button(&self, button: Button, is_down: bool) -> Result<()> {
        let number = match button {
            Button::Left => 1,
            Button::Right => 3,
        };
        self.fake(if is_down { BUTTON_PRESS_EVENT } else { BUTTON_RELEASE_EVENT }, number, 0, 0)?;
        self.connection.flush().map_err(failed)
    }

    /// Turns the wheel by so many steps, to the right and down.
    pub fn wheel(&self, across: i32, down: i32) -> Result<()> {
        let turns = [(down, 4, 5), (across, 6, 7)];
        for (steps, back, forth) in turns {
            for _ in 0..steps.abs() {
                let button = if steps < 0 { back } else { forth };
                self.fake(BUTTON_PRESS_EVENT, button, 0, 0)?;
                self.fake(BUTTON_RELEASE_EVENT, button, 0, 0)?;
            }
        }
        self.connection.flush().map_err(failed)
    }

    // --- keyboard ---

    fn keyboard(&self) -> Result<Keyboard> {
        let setup = self.connection.setup();
        let (first, count) = (setup.min_keycode, setup.max_keycode - setup.min_keycode + 1);
        let map = self.connection.get_keyboard_mapping(first, count).map_err(failed)?.reply().map_err(failed)?;
        let mut keyboard = Keyboard { per_key: map.keysyms_per_keycode, ..Keyboard::default() };
        for (code, symbols) in (first..=setup.max_keycode).zip(map.keysyms.chunks(map.keysyms_per_keycode.into())) {
            if symbols.iter().all(|symbol| *symbol == NONE) {
                keyboard.spare.push_back((code, None));
            }
            for (symbol, is_shifted) in symbols.iter().take(2).zip([false, true]).filter(|(symbol, _)| **symbol != NONE) {
                keyboard.keys.entry(*symbol).or_insert((code, is_shifted));
            }
        }
        Ok(keyboard)
    }

    /// The key that writes this. What no key writes is given to one that has nothing to do.
    fn key_of(&self, symbol: u32) -> Result<(u8, bool)> {
        let Keyboard { keys, spare, per_key } = &mut self.state.lock().unwrap().keyboard;
        if let Some(key) = keys.get(&symbol) {
            return Ok(*key);
        }
        let (code, before) = spare.pop_front().ok_or_else(|| PluginError::internal("no key is free"))?;
        if let Some(before) = before {
            keys.remove(&before);
            // Apps look up what a key writes only once they hear of it, and may still have to for the last time.
            thread::sleep(Duration::from_millis(20));
        }
        self.connection.change_keyboard_mapping(1, code, *per_key, &vec![symbol; (*per_key).into()]).map_err(failed)?;
        keys.insert(symbol, (code, false));
        spare.push_back((code, Some(symbol)));
        Ok((code, false))
    }

    pub fn press(&self, symbol: u32, held: &[u32]) -> Result<()> {
        let (code, is_shifted) = self.key_of(symbol)?;
        let shift = Some(SHIFT).filter(|shift| is_shifted && !held.contains(shift));
        let held: Vec<_> = held.iter().copied().chain(shift).map(|key| Ok(self.key_of(key)?.0)).collect::<Result<_>>()?;
        for held in &held {
            self.fake(KEY_PRESS_EVENT, *held, 0, 0)?;
        }
        self.fake(KEY_PRESS_EVENT, code, 0, 0)?;
        self.fake(KEY_RELEASE_EVENT, code, 0, 0)?;
        for held in held.iter().rev() {
            self.fake(KEY_RELEASE_EVENT, *held, 0, 0)?;
        }
        self.connection.flush().map_err(failed)
    }

    // --- clipboard ---

    pub fn set_clipboard(&self, text: String) -> Result<()> {
        self.state.lock().unwrap().clipboard = Some(text);
        self.connection.set_selection_owner(self.own, self.atoms.CLIPBOARD, CURRENT_TIME).map_err(failed)?;
        self.connection.sync().map_err(failed)
    }

    pub fn clipboard(&self) -> Result<String> {
        let mut state = self.state.lock().unwrap();
        if let Some(text) = &state.clipboard {
            return Ok(text.clone());
        }
        state.answer = None;
        let Atoms { CLIPBOARD, UTF8_STRING, COPIED, .. } = self.atoms;
        self.connection.convert_selection(self.own, CLIPBOARD, UTF8_STRING, COPIED, CURRENT_TIME).map_err(failed)?;
        self.connection.flush().map_err(failed)?;
        let waits = |state: &mut State| state.answer.is_none();
        let (mut state, _) = self.copied.wait_timeout_while(state, ANSWERS_WITHIN, waits).unwrap();
        let answer = state.answer.take().ok_or_else(|| PluginError::invalid("the app does not hand over what it copied"))?;
        Ok(answer.unwrap_or_default())
    }

    fn take_copied(&self) -> Option<String> {
        let copied = self.connection.get_property(true, self.own, self.atoms.COPIED, AtomEnum::ANY, 0, LONGEST_TEXT);
        let copied = copied.ok()?.reply().ok()?;
        (copied.type_ != self.atoms.INCR).then(|| String::from_utf8_lossy(&copied.value).into_owned())
    }

    /// Gives what a test copied to an app that pastes it.
    fn hand_over(&self, wanted: &SelectionRequestEvent) {
        let Atoms { TARGETS, UTF8_STRING, TEXT, .. } = self.atoms;
        let property = if wanted.property == NONE { wanted.target } else { wanted.property };
        let text = self.state.lock().unwrap().clipboard.clone();
        let is_given = match text {
            Some(_) if wanted.target == TARGETS => {
                let kinds = [TARGETS, UTF8_STRING, TEXT, AtomEnum::STRING.into()];
                self.connection.change_property32(PropMode::REPLACE, wanted.requestor, property, AtomEnum::ATOM, &kinds).is_ok()
            }
            Some(text) if [UTF8_STRING, TEXT, AtomEnum::STRING.into()].contains(&wanted.target) => self
                .connection
                .change_property8(PropMode::REPLACE, wanted.requestor, property, wanted.target, text.as_bytes())
                .is_ok(),
            _ => false,
        };
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: wanted.time,
            requestor: wanted.requestor,
            selection: wanted.selection,
            target: wanted.target,
            property: if is_given { property } else { NONE },
        };
        may_fail(self.connection.send_event(false, wanted.requestor, EventMask::NO_EVENT, answer));
    }

    // --- picture ---

    /// The colors of the screen, four bytes each, blue first.
    pub fn picture(&self) -> Result<Vec<u8>> {
        let (format, (width, height)) = (ImageFormat::Z_PIXMAP, SIZE);
        let asked = self.connection.get_image(format, self.root, 0, 0, width, height, u32::MAX).map_err(failed)?;
        Ok(asked.reply().map_err(failed)?.data)
    }
}
