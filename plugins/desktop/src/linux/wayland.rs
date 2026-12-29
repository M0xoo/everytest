//! A display of Wayland that nobody sees: Sway without a screen, which tells where the windows are and lets others bring a mouse
//! and a keyboard.

use std::{
    collections::HashMap,
    fmt::Write as _,
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::{fs::FileExt, net::UnixStream},
    },
    path::Path,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use everytest_app_sdk::{Area, Point};
use everytest_plugin_sdk::{PluginError, Result};
use serde::Deserialize;
use tokio::sync::watch;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
    protocol::{
        wl_buffer::WlBuffer,
        wl_callback::{self, WlCallback},
        wl_keyboard::KeyState,
        wl_output::WlOutput,
        wl_pointer, wl_registry,
        wl_seat::WlSeat,
        wl_shm,
        wl_shm_pool::WlShmPool,
    },
};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1, zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::{
    data_control::v1::client::{
        zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
        zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
        zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
        zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
    },
    screencopy::v1::client::{
        zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
        zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
    },
    virtual_pointer::v1::client::{
        zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
    },
};

use super::{
    display::{Button, SIZE, Window},
    keys::SHIFT,
};

pub const CONFIG: &str = "xwayland disable
default_border none
default_floating_border none
floating_maximum_size -1 x -1
focus_follows_mouse no
focus_on_window_activation focus
for_window [title=\".*\"] floating enable
output * resolution 1280x1024 position 0 0
";

const ANSWERS_WITHIN: Duration = Duration::from_secs(2);
const TEXT: &str = "text/plain;charset=utf-8";
/// The first of the keys that write what is on no keyboard, as Linux numbers them.
const FIRST_SPARE: u32 = 0x1A0;
/// What keys send is these many less than what Wayland calls them.
const OFFSET: u32 = 8;

/// The keys of an American keyboard, row by row: the number of the first one, and what they write without and with shift.
const ROWS: &[(u32, &str, &str)] = &[
    (2, "1234567890-=", "!@#$%^&*()_+"),
    (16, "qwertyuiop[]", "QWERTYUIOP{}"),
    (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"),
    (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
    (57, " ", " "),
];

/// The others, by what they are called there.
const OTHERS: &[(u32, u32)] = &[
    (0xFF1B, 1),
    (0xFF08, 14),
    (0xFF09, 15),
    (0xFF0D, 28),
    (0xFFE3, 29),
    (SHIFT, 42),
    (0xFFE9, 56),
    (0xFFBE, 59),
    (0xFFBF, 60),
    (0xFFC0, 61),
    (0xFFC1, 62),
    (0xFFC2, 63),
    (0xFFC3, 64),
    (0xFFC4, 65),
    (0xFFC5, 66),
    (0xFFC6, 67),
    (0xFFC7, 68),
    (0xFFC8, 87),
    (0xFFC9, 88),
    (0xFF50, 102),
    (0xFF52, 103),
    (0xFF55, 104),
    (0xFF51, 105),
    (0xFF53, 106),
    (0xFF57, 107),
    (0xFF54, 108),
    (0xFF56, 109),
    (0xFF63, 110),
    (0xFFFF, 111),
    (0xFFEB, 125),
    (0xFF67, 127),
];

/// What the shift, control, alt and super keys do, by the number of xkb.
const EFFECTS: [(u32, u32); 4] = [(SHIFT, 1), (0xFFE3, 4), (0xFFE9, 8), (0xFFEB, 64)];

/// In milliseconds. GTK 3 takes a click on an entry of a menu that opened half a second ago for the end of the one before.
const LONGER_THAN_A_CLICK: u32 = 600;

pub struct Wayland {
    connection: Connection,
    queue: QueueHandle<Heard>,
    globals: Globals,
    pointer: ZwlrVirtualPointerV1,
    keyboard: ZwpVirtualKeyboardV1,
    clipboard: ZwlrDataControlDeviceV1,
    /// Symbols that got a key of their own, in the order of those.
    given: Mutex<Vec<u32>>,
    since: Instant,
    /// By how much apps are told later times than it is.
    ahead: AtomicU32,
    sway: Mutex<UnixStream>,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// What was copied last, by the kinds it comes in.
    offer: Option<(ZwlrDataControlOfferV1, Vec<String>)>,
    offered: HashMap<u32, Vec<String>>,
    /// What a test put on the clipboard, for as long as nobody else puts something there.
    own: Option<(ZwlrDataControlSourceV1, String)>,
    frame: Option<Frame>,
    frame_is: Option<bool>,
    /// How many times the display was asked whether it has done all that came before, and up to which one it has.
    asked: u32,
    answered: u32,
}

#[derive(Clone, Copy)]
struct Frame {
    format: wl_shm::Format,
    width: u32,
    height: u32,
    stride: u32,
}

#[derive(Default)]
struct Globals {
    seat: Option<WlSeat>,
    shm: Option<wl_shm::WlShm>,
    output: Option<WlOutput>,
    pointers: Option<ZwlrVirtualPointerManagerV1>,
    keyboards: Option<ZwpVirtualKeyboardManagerV1>,
    clipboards: Option<ZwlrDataControlManagerV1>,
    pictures: Option<ZwlrScreencopyManagerV1>,
}

struct Heard {
    globals: Globals,
    shared: Arc<Shared>,
}

fn failed(error: impl std::fmt::Display) -> PluginError {
    PluginError::internal(format!("the display does not answer: {error}"))
}

fn lacks(what: &str) -> PluginError {
    PluginError::internal(format!("this Sway has no {what}"))
}

impl Wayland {
    pub fn connect(socket: &Path, sway: &Path, changes: Arc<watch::Sender<u64>>) -> Result<Arc<Self>> {
        let connection = Connection::from_socket(UnixStream::connect(socket).map_err(failed)?).map_err(failed)?;
        let mut events = connection.new_event_queue();
        let queue = events.handle();
        connection.display().get_registry(&queue, ());
        let shared = Arc::new(Shared::default());
        let mut heard = Heard { globals: Globals::default(), shared: Arc::clone(&shared) };
        events.roundtrip(&mut heard).map_err(failed)?;
        let globals = std::mem::take(&mut heard.globals);
        let seat = globals.seat.as_ref().ok_or_else(|| lacks("seat"))?;
        let pointers = globals.pointers.as_ref().ok_or_else(|| lacks("virtual pointer"))?;
        let keyboards = globals.keyboards.as_ref().ok_or_else(|| lacks("virtual keyboard"))?;
        let clipboards = globals.clipboards.as_ref().ok_or_else(|| lacks("clipboard"))?;
        let this = Self {
            pointer: pointers.create_virtual_pointer(Some(seat), &queue, ()),
            keyboard: keyboards.create_virtual_keyboard(seat, &queue, ()),
            clipboard: clipboards.get_data_device(seat, &queue, ()),
            connection,
            queue,
            globals,
            given: Mutex::default(),
            since: Instant::now(),
            ahead: AtomicU32::new(0),
            sway: Mutex::new(UnixStream::connect(sway).map_err(failed)?),
            shared,
        };
        this.set_keys(&[])?;
        events.roundtrip(&mut heard).map_err(failed)?;
        thread::spawn(move || while hear(&mut events, &mut heard).is_some() {});

        let mut listener = UnixStream::connect(sway).map_err(failed)?;
        ask_sway(&mut listener, SUBSCRIBE, r#"["window"]"#)?;
        thread::spawn(move || {
            loop {
                let is_there = read_sway(&mut listener).is_ok();
                changes.send_modify(|changes| *changes += 1);
                if !is_there {
                    return;
                }
            }
        });
        Ok(Arc::new(this))
    }

    fn time(&self) -> u32 {
        u32::try_from(self.since.elapsed().as_millis()).unwrap_or_default() + self.ahead.load(Ordering::Relaxed)
    }

    /// Keeps what comes from counting as one with the click before it.
    pub fn part_from_last_click(&self, _: Point) {
        self.ahead.fetch_add(LONGER_THAN_A_CLICK, Ordering::Relaxed);
    }

    fn flush(&self) -> Result<()> {
        self.connection.flush().map_err(failed)
    }

    // --- windows ---

    pub fn windows(&self) -> Result<Vec<Window>> {
        let tree = ask_sway(&mut self.sway.lock().unwrap(), GET_TREE, "")?;
        let tree: Tree = serde_json::from_slice(&tree).map_err(failed)?;
        let mut windows = Vec::new();
        tree.collect(&mut windows);
        // Those that float are listed from the back to the front.
        windows.reverse();
        // The one with the focus is in front of all others.
        windows.sort_by_key(|(_, has_focus)| !has_focus);
        Ok(windows.into_iter().map(|(window, _)| window).collect())
    }

    fn command(&self, command: &str) -> Result<()> {
        ask_sway(&mut self.sway.lock().unwrap(), RUN_COMMAND, command).map(drop)
    }

    pub fn raise(&self, window: u64) -> Result<()> {
        self.command(&format!("[con_id={window}] focus"))
    }

    pub fn close(&self, window: u64) -> Result<()> {
        self.command(&format!("[con_id={window}] kill"))
    }

    // --- mouse ---

    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it is a place on a small screen")]
    pub fn point_at(&self, point: Point) -> Result<()> {
        let (x, y) = (point.x.max(0.0) as u32, point.y.max(0.0) as u32);
        self.pointer.motion_absolute(self.time(), x, y, SIZE.0.into(), SIZE.1.into());
        self.pointer.frame();
        self.flush()
    }

    pub fn button(&self, button: Button, is_down: bool) -> Result<()> {
        let number = match button {
            Button::Left => 0x110,
            Button::Right => 0x111,
        };
        let state = if is_down { wl_pointer::ButtonState::Pressed } else { wl_pointer::ButtonState::Released };
        self.pointer.button(self.time(), number, state);
        self.pointer.frame();
        self.flush()
    }

    pub fn wheel(&self, across: i32, down: i32) -> Result<()> {
        const STEP: f64 = 15.0;
        for (steps, axis) in [(down, wl_pointer::Axis::VerticalScroll), (across, wl_pointer::Axis::HorizontalScroll)] {
            for _ in 0..steps.abs() {
                let step = steps.signum();
                self.pointer.axis_source(wl_pointer::AxisSource::Wheel);
                self.pointer.axis_discrete(self.time(), axis, STEP * f64::from(step), step);
                self.pointer.frame();
            }
        }
        self.flush()
    }

    // --- keyboard ---

    /// Tells the display what each key writes.
    fn set_keys(&self, given: &[u32]) -> Result<()> {
        const TEXT_V1: u32 = 1;
        let mut keys = keymap(given).into_bytes();
        keys.push(0);
        let file = in_memory(keys.len()).map_err(failed)?;
        file.write_all_at(&keys, 0).map_err(failed)?;
        self.keyboard.keymap(TEXT_V1, file.as_fd(), u32::try_from(keys.len()).unwrap_or_default());
        self.flush()
    }

    fn key_of(&self, symbol: u32) -> Result<(u32, bool)> {
        if let Some(key) = key_of(symbol) {
            return Ok(key);
        }
        let given = &mut self.given.lock().unwrap();
        let at = given.iter().position(|known| *known == symbol).map_or_else(
            || {
                given.push(symbol);
                self.set_keys(given)?;
                Ok(given.len() - 1)
            },
            Ok::<_, PluginError>,
        )?;
        Ok((FIRST_SPARE + u32::try_from(at).unwrap_or_default(), false))
    }

    pub fn press(&self, symbol: u32, held: &[u32]) -> Result<()> {
        let (code, is_shifted) = self.key_of(symbol)?;
        let shift = Some(SHIFT).filter(|shift| is_shifted && !held.contains(shift));
        let all = held.iter().copied().chain(shift);
        // Nobody works out from the keys of such a keyboard what they do to others.
        let effect =
            all.clone().filter_map(|held| EFFECTS.iter().find(|(key, _)| *key == held)).fold(0, |all, (_, one)| all | one);
        let held: Vec<_> = all.filter_map(key_of).map(|(code, _)| code).collect();
        let strike = |code, state: KeyState| self.keyboard.key(self.time(), code, state.into());
        held.iter().for_each(|held| strike(*held, KeyState::Pressed));
        self.keyboard.modifiers(effect, 0, 0, 0);
        strike(code, KeyState::Pressed);
        strike(code, KeyState::Released);
        held.iter().rev().for_each(|held| strike(*held, KeyState::Released));
        self.keyboard.modifiers(0, 0, 0, 0);
        self.flush()
    }

    // --- clipboard ---

    pub fn set_clipboard(&self, text: String) -> Result<()> {
        let clipboards = self.globals.clipboards.as_ref().ok_or_else(|| lacks("clipboard"))?;
        let source = clipboards.create_data_source(&self.queue, ());
        for kind in [TEXT, "text/plain", "UTF8_STRING", "STRING", "TEXT"] {
            source.offer(kind.into());
        }
        self.shared.state.lock().unwrap().own = Some((source.clone(), text));
        self.clipboard.set_selection(Some(&source));
        self.catch_up()
    }

    pub fn clipboard(&self) -> Result<String> {
        self.catch_up()?;
        let (offer, kinds) = {
            let state = self.shared.state.lock().unwrap();
            if let Some((_, text)) = &state.own {
                return Ok(text.clone());
            }
            let Some(offer) = state.offer.clone() else { return Ok(String::new()) };
            offer
        };
        let is_text = |kind: &&String| [TEXT, "UTF8_STRING", "text/plain"].contains(&kind.as_str());
        let Some(kind) = kinds.iter().find(is_text) else { return Ok(String::new()) };
        let (reader, writer) = UnixStream::pair().map_err(failed)?;
        offer.receive(kind.clone(), writer.as_fd());
        self.flush()?;
        drop(writer);
        reader.set_read_timeout(Some(ANSWERS_WITHIN)).map_err(failed)?;
        let mut text = Vec::new();
        (&reader).read_to_end(&mut text).map_err(|_| PluginError::invalid("the app does not hand over what it copied"))?;
        Ok(String::from_utf8_lossy(&text).into_owned())
    }

    // --- picture ---

    pub fn picture(&self) -> Result<Vec<u8>> {
        let pictures = self.globals.pictures.as_ref().ok_or_else(|| lacks("pictures"))?;
        let output = self.globals.output.as_ref().ok_or_else(|| lacks("screen"))?;
        let shm = self.globals.shm.as_ref().ok_or_else(|| lacks("shared memory"))?;
        {
            let mut state = self.shared.state.lock().unwrap();
            (state.frame, state.frame_is) = (None, None);
        }
        let frame = pictures.capture_output(0, output, &self.queue, ());
        self.flush()?;
        let about = self.wait_for(|state| state.frame)?;
        let size = about.stride as usize * about.height as usize;
        let file = in_memory(size).map_err(failed)?;
        let sized = |size: u32| i32::try_from(size).unwrap_or_default();
        let pool = shm.create_pool(file.as_fd(), i32::try_from(size).unwrap_or_default(), &self.queue, ());
        let (width, height, stride) = (sized(about.width), sized(about.height), sized(about.stride));
        let buffer = pool.create_buffer(0, width, height, stride, about.format, &self.queue, ());
        frame.copy(&buffer);
        self.flush()?;
        let is_taken = self.wait_for(|state| state.frame_is)?;
        let mut colors = vec![0; size];
        file.read_exact_at(&mut colors, 0).map_err(failed)?;
        frame.destroy();
        buffer.destroy();
        pool.destroy();
        is_taken.then_some(colors).ok_or_else(|| PluginError::internal("the display gave no picture"))
    }

    /// Waits until the display has done all it was asked. Only one thread may read what it says, so that one is waited for.
    fn catch_up(&self) -> Result<()> {
        let number = {
            let mut state = self.shared.state.lock().unwrap();
            state.asked += 1;
            state.asked
        };
        self.connection.display().sync(&self.queue, number);
        self.flush()?;
        self.wait_for(|state| (state.answered >= number).then_some(()))
    }

    fn wait_for<T>(&self, wanted: impl Fn(&State) -> Option<T>) -> Result<T> {
        let state = self.shared.state.lock().unwrap();
        let waits = |state: &mut State| wanted(state).is_none();
        let (state, _) = self.shared.changed.wait_timeout_while(state, ANSWERS_WITHIN, waits).unwrap();
        wanted(&state).ok_or_else(|| failed("it takes too long"))
    }
}

/// Waits for what the display says next. A display that is gone is not read from, which would be complained about in the output.
fn hear(events: &mut EventQueue<Heard>, heard: &mut Heard) -> Option<()> {
    events.dispatch_pending(heard).ok()?;
    events.flush().ok()?;
    let Some(reading) = events.prepare_read() else { return Some(()) };
    let mut news = libc::pollfd { fd: reading.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // SAFETY: there is one of these, and it outlives the call.
    if unsafe { libc::poll(&raw mut news, 1, -1) } > 0 {
        if news.revents & libc::POLLHUP != 0 {
            return None;
        }
        reading.read().ok()?;
    }
    Some(())
}

/// A file that is nowhere but in memory, to be shared with the display.
fn in_memory(size: usize) -> std::io::Result<File> {
    // SAFETY: the name ends in a zero, and the new descriptor is ours to close.
    let file = unsafe {
        let file = libc::memfd_create(c"everytest".as_ptr(), libc::MFD_CLOEXEC);
        if file < 0 {
            return Err(std::io::Error::last_os_error());
        }
        File::from(OwnedFd::from_raw_fd(file))
    };
    file.set_len(size as u64)?;
    Ok(file)
}

fn key_of(symbol: u32) -> Option<(u32, bool)> {
    if let Some((_, code)) = OTHERS.iter().find(|(known, _)| *known == symbol) {
        return Some((*code, false));
    }
    let letter = char::from_u32(symbol)?;
    ROWS.iter().find_map(|(first, plain, shifted)| {
        let find = |row: &str| row.chars().position(|known| known == letter).and_then(|at| u32::try_from(at).ok());
        let at = find(plain).map(|at| (at, false)).or_else(|| find(shifted).map(|at| (at, true)));
        at.map(|(at, is_shifted)| (first + at, is_shifted))
    })
}

/// An American keyboard with some more keys.
fn keymap(given: &[u32]) -> String {
    let mut codes = String::new();
    let mut symbols = String::new();
    for (code, symbol) in (FIRST_SPARE + OFFSET..).zip(given) {
        let _ = write!(codes, "<E{code}> = {code}; ");
        let symbol = match symbol {
            0x0100_0000.. => format!("U{:04X}", symbol - 0x0100_0000),
            _ => format!("U{symbol:04X}"),
        };
        let _ = write!(symbols, "key <E{code}> {{ [ {symbol} ] }}; ");
    }
    let last = FIRST_SPARE as usize + OFFSET as usize + given.len();
    format!(
        "xkb_keymap {{\n\
         xkb_keycodes {{ include \"evdev+aliases(qwerty)\" maximum = {last}; {codes} }};\n\
         xkb_types {{ include \"complete\" }};\n\
         xkb_compat {{ include \"complete\" }};\n\
         xkb_symbols {{ include \"pc+us+inet(evdev)\" {symbols} }};\n\
         }};\n"
    )
}

// --- Sway ---

const RUN_COMMAND: u32 = 0;
const SUBSCRIBE: u32 = 2;
const GET_TREE: u32 = 4;
const MAGIC: &[u8] = b"i3-ipc";

fn ask_sway(sway: &mut UnixStream, kind: u32, payload: &str) -> Result<Vec<u8>> {
    let size = u32::try_from(payload.len()).unwrap_or_default();
    let question = [MAGIC, &size.to_ne_bytes(), &kind.to_ne_bytes(), payload.as_bytes()].concat();
    sway.write_all(&question).map_err(failed)?;
    read_sway(sway).map_err(failed)
}

fn read_sway(sway: &mut UnixStream) -> std::io::Result<Vec<u8>> {
    let mut head = [0; 14];
    sway.read_exact(&mut head)?;
    let mut answer = vec![0; u32::from_ne_bytes([head[6], head[7], head[8], head[9]]) as usize];
    sway.read_exact(&mut answer)?;
    Ok(answer)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Tree {
    id: u64,
    name: Option<String>,
    pid: Option<i64>,
    focused: bool,
    rect: Rect,
    window_rect: Rect,
    nodes: Vec<Tree>,
    floating_nodes: Vec<Tree>,
}

impl Tree {
    fn collect(self, windows: &mut Vec<(Window, bool)>) {
        if self.pid.is_some() {
            let (left, top) = (self.rect.x + self.window_rect.x, self.rect.y + self.window_rect.y);
            let (right, bottom) = (left + self.window_rect.width, top + self.window_rect.height);
            let area = Area { left, top, right, bottom };
            windows.push((
                Window { id: self.id, title: self.name.unwrap_or_default(), area, is_popup: false, is_modal: false },
                self.focused,
            ));
        }
        self.nodes.into_iter().chain(self.floating_nodes).for_each(|inner| inner.collect(windows));
    }
}

// --- what the display tells ---

impl Dispatch<wl_registry::WlRegistry, ()> for Heard {
    fn event(
        heard: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global { name, interface, version } = event else { return };
        let globals = &mut heard.globals;
        match &*interface {
            "wl_seat" => globals.seat = Some(registry.bind(name, 1, queue, ())),
            "wl_shm" => globals.shm = Some(registry.bind(name, 1, queue, ())),
            "wl_output" => globals.output = Some(registry.bind(name, 1, queue, ())),
            "zwlr_virtual_pointer_manager_v1" => globals.pointers = Some(registry.bind(name, 1, queue, ())),
            "zwp_virtual_keyboard_manager_v1" => globals.keyboards = Some(registry.bind(name, 1, queue, ())),
            "zwlr_data_control_manager_v1" => globals.clipboards = Some(registry.bind(name, 1, queue, ())),
            "zwlr_screencopy_manager_v1" => globals.pictures = Some(registry.bind(name, version.min(2), queue, ())),
            _ => {}
        }
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut state = heard.shared.state.lock().unwrap();
        match event {
            zwlr_data_control_device_v1::Event::DataOffer { id } => {
                state.offered.insert(id.id().protocol_id(), Vec::new());
            }
            zwlr_data_control_device_v1::Event::Selection { id } => {
                if let Some((before, _)) = state.offer.take() {
                    before.destroy();
                }
                let mut kinds =
                    |offer: &ZwlrDataControlOfferV1| state.offered.remove(&offer.id().protocol_id()).unwrap_or_default();
                let offer = id.map(|offer| (offer.clone(), kinds(&offer)));
                state.offer = offer;
            }
            _ => {}
        }
    }

    event_created_child!(Heard, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ZwlrDataControlOfferV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        offer: &ZwlrDataControlOfferV1,
        event: zwlr_data_control_offer_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_data_control_offer_v1::Event::Offer { mime_type } = event {
            heard.shared.state.lock().unwrap().offered.entry(offer.id().protocol_id()).or_default().push(mime_type);
        }
    }
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        source: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut state = heard.shared.state.lock().unwrap();
        let is_own = state.own.as_ref().is_some_and(|(own, _)| own == source);
        match event {
            zwlr_data_control_source_v1::Event::Send { fd, .. } => {
                let text = state.own.as_ref().filter(|_| is_own).map(|(_, text)| text.clone()).unwrap_or_default();
                // An app that is slow to read must not keep the rest waiting.
                thread::spawn(move || File::from(fd).write_all(text.as_bytes()));
            }
            zwlr_data_control_source_v1::Event::Cancelled => {
                source.destroy();
                if is_own {
                    state.own = None;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for Heard {
    fn event(
        heard: &mut Self,
        _: &ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut state = heard.shared.state.lock().unwrap();
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer { format: WEnum::Value(format), width, height, stride } => {
                state.frame = Some(Frame { format, width, height, stride });
            }
            zwlr_screencopy_frame_v1::Event::Ready { .. } => state.frame_is = Some(true),
            zwlr_screencopy_frame_v1::Event::Failed => state.frame_is = Some(false),
            _ => return,
        }
        heard.shared.changed.notify_all();
    }
}

impl Dispatch<WlCallback, u32> for Heard {
    fn event(heard: &mut Self, _: &WlCallback, _: wl_callback::Event, number: &u32, _: &Connection, _: &QueueHandle<Self>) {
        heard.shared.state.lock().unwrap().answered = *number;
        heard.shared.changed.notify_all();
    }
}

delegate_noop!(Heard: ignore WlSeat);
delegate_noop!(Heard: ignore wl_shm::WlShm);
delegate_noop!(Heard: ignore WlOutput);
delegate_noop!(Heard: ignore WlBuffer);
delegate_noop!(Heard: WlShmPool);
delegate_noop!(Heard: ZwlrVirtualPointerManagerV1);
delegate_noop!(Heard: ZwlrVirtualPointerV1);
delegate_noop!(Heard: ZwpVirtualKeyboardManagerV1);
delegate_noop!(Heard: ZwpVirtualKeyboardV1);
delegate_noop!(Heard: ZwlrDataControlManagerV1);
delegate_noop!(Heard: ZwlrScreencopyManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_keys_of_a_keyboard() {
        assert_eq!(key_of('a'.into()), Some((30, false)));
        assert_eq!(key_of('?'.into()), Some((53, true)));
        assert_eq!(key_of(0xFF0D), Some((28, false)));
        assert_eq!(key_of('é'.into()), None);
    }

    #[test]
    fn gives_keys_to_other_letters() {
        let map = keymap(&['é'.into(), 0x0101_F4CC]);
        assert!(map.contains("<E424> = 424; <E425> = 425;"));
        assert!(map.contains("key <E424> { [ U00E9 ] }; key <E425> { [ U1F4CC ] };"));
    }

    #[test]
    fn knows_where_an_app_draws() {
        let tree = r#"{"id": 1, "name": "root", "nodes": [{"id": 5, "name": "Notes", "pid": 9, "focused": true,
            "rect": {"x": 428, "y": 80, "width": 424, "height": 562},
            "window_rect": {"x": 2, "y": 0, "width": 420, "height": 560}}]}"#;
        let mut windows = Vec::new();
        serde_json::from_str::<Tree>(tree).unwrap().collect(&mut windows);
        let [(Window { id: 5, area, .. }, true)] = &*windows else { panic!() };
        assert_eq!(*area, Area { left: 430.0, top: 80.0, right: 850.0, bottom: 640.0 });
    }
}
