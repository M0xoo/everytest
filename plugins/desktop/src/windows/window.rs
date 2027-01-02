//! The windows of an app, and messages to them. Neither needs the app to be in front.

use std::{
    ffi::c_void,
    mem::size_of,
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use everytest_app_sdk::{Area, Point};
use everytest_plugin_sdk::{PluginError, Result};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::ScreenToClient,
        },
        System::Threading::{AttachThreadInput, GetCurrentThreadId},
        UI::{
            Input::Ime::ImmGetDefaultIMEWnd,
            Input::KeyboardAndMouse::{
                GetKeyboardState, IsWindowEnabled, MAPVK_VK_TO_VSC, MapVirtualKeyW, SetActiveWindow, SetFocus, SetKeyboardState,
                VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_MENU, VK_RETURN, VK_TAB,
            },
            WindowsAndMessaging::{
                CWP_SKIPINVISIBLE, CWP_SKIPTRANSPARENT, ChildWindowFromPointEx, EnumChildWindows, EnumWindows, GA_ROOT,
                GUITHREADINFO, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW, GetClientRect, GetGUIThreadInfo, GetMenu,
                GetMenuItemCount, GetMenuItemID, GetMenuState, GetMenuStringW, GetSubMenu, GetSystemMetrics, GetWindowLongW,
                GetWindowRect, GetWindowThreadProcessId, HMENU, HWND_NOTOPMOST, HWND_TOPMOST, IsWindow, IsWindowVisible,
                MF_BYPOSITION, MF_DISABLED, MF_GRAYED, MSG, PEEK_MESSAGE_REMOVE_TYPE, PM_NOREMOVE, PeekMessageW, PostMessageW,
                SET_WINDOW_POS_FLAGS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
                SMTO_ABORTIFHUNG, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageTimeoutW, SetWindowPos,
                WINDOW_EX_STYLE, WINDOW_STYLE, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_INITMENUPOPUP, WM_KEYDOWN, WM_KEYUP,
                WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NULL,
                WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
                WS_HSCROLL, WS_VSCROLL,
            },
        },
    },
    core::BOOL,
};

use super::keys::{Key, Stroke};

/// How long a window may take for an answer.
const PATIENCE: Duration = Duration::from_millis(200);
/// How long an app may be busy with what the mouse did.
const KEEPS_UP_WITHIN: Duration = Duration::from_secs(5);
/// How long an action waits for an app that is busy. Most tests give up earlier.
const LISTENS_WITHIN: Duration = Duration::from_secs(30);
/// One notch of a wheel, which moves three lines nearly everywhere.
const NOTCH: f64 = 120.0;
const PIXELS_PER_NOTCH: f64 = 48.0;

/// What Windows calls a list with rows.
const LIST: &str = "SYSLISTVIEW32";
const LVM_GETNEXTITEM: u32 = 0x100C;
const LVM_ISGROUPVIEWENABLED: u32 = 0x10AF;
const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;
const BM_CLICK: u32 = 0x00F5;
const TBM_GETRANGEMIN: u32 = 0x0401;
const TBM_GETRANGEMAX: u32 = 0x0402;
const TBM_SETPOSNOTIFY: u32 = 0x0422;
const WM_UPDATEUISTATE: u32 = 0x0128;
const WM_QUERYUISTATE: u32 = 0x0129;
const UIS_SET: usize = 1;
const UIS_CLEAR: usize = 2;
/// A mark that every window can have and none looks at.
const UISF_ACTIVE: usize = 4;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Window(isize);

impl From<HWND> for Window {
    fn from(window: HWND) -> Self {
        Self(window.0 as isize)
    }
}

/// Two numbers in one parameter of a message.
fn pair(low: i32, high: i32) -> LPARAM {
    let half = |number: i32| u32::from(number.clamp(i16::MIN.into(), i16::MAX.into()).cast_unsigned() as u16);
    LPARAM((half(low) | half(high) << 16).cast_signed() as isize)
}

#[expect(clippy::cast_possible_truncation, reason = "no screen is that large")]
fn pixels(place: f64) -> i32 {
    place.floor() as i32
}

impl Window {
    /// Those of the processes that can be seen, the frontmost first.
    pub fn all(processes: &[u32]) -> Vec<Self> {
        unsafe extern "system" fn add(window: HWND, all: LPARAM) -> BOOL {
            // SAFETY: this is the list below, which nobody else uses until all windows are told.
            unsafe { (*(all.0 as *mut Vec<Window>)).push(window.into()) };
            true.into()
        }
        let mut all: Vec<Self> = Vec::new();
        // SAFETY: calls `add` for each window, only until it returns.
        let _ = unsafe { EnumWindows(Some(add), LPARAM((&raw mut all) as isize)) };
        all.retain(|window| processes.contains(&window.owner().1) && window.is_seen());
        all
    }

    /// All screens together.
    pub fn screens() -> Area {
        // SAFETY: only asks.
        let [left, top, width, height] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN]
            .map(|side| unsafe { GetSystemMetrics(side) });
        area_of(&RECT { left, top, right: left + width, bottom: top + height })
    }

    /// Whether it is still open.
    fn is_open(self) -> bool {
        // SAFETY: only asks.
        unsafe { IsWindow(Some(self.handle())) }.as_bool()
    }

    /// Whether its app takes messages right now.
    pub fn answers(self) -> bool {
        self.ask(WM_NULL, 0, LPARAM(0)).is_some()
    }

    /// Whether a point is where the app draws, and not on the title bar or a frame.
    pub fn is_inside(self, point: Point) -> bool {
        let mut area = RECT::default();
        // SAFETY: only writes the area.
        let _ = unsafe { GetClientRect(self.handle(), &raw mut area) };
        let POINT { x, y } = self.inside(point);
        (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
    }

    pub fn exists(self) -> bool {
        self.0 != 0
    }

    pub fn handle(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }

    /// The thread and the process it belongs to.
    fn owner(self) -> (u32, u32) {
        let mut process = 0;
        // SAFETY: only writes the number of the process. A window that is gone has none.
        let thread = unsafe { GetWindowThreadProcessId(self.handle(), Some(&raw mut process)) };
        (thread, process)
    }

    fn is_seen(self) -> bool {
        let mut cloaked = 0_u32;
        let size = u32::try_from(size_of::<u32>()).unwrap_or_default();
        // SAFETY: only asks, and writes the number that `size` is for.
        unsafe {
            let _ = DwmGetWindowAttribute(self.handle(), DWMWA_CLOAKED, (&raw mut cloaked).cast(), size);
            IsWindowVisible(self.handle()).as_bool() && cloaked == 0 && !self.area().is_empty()
        }
    }

    /// Whether a person could do something with it. Some libraries keep a window for themselves that takes no clicks, and an
    /// app that loses it never ends.
    pub fn can_be_used(self) -> bool {
        // SAFETY: only asks.
        let style = unsafe { GetWindowLongW(self.handle(), GWL_EXSTYLE) };
        !WINDOW_EX_STYLE(style.cast_unsigned()).contains(WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)
    }

    /// Windows of an app are not while a dialog of it has to be answered first.
    pub fn is_enabled(self) -> bool {
        // SAFETY: only asks.
        unsafe { IsWindowEnabled(self.handle()) }.as_bool()
    }

    pub fn area(self) -> Area {
        let mut area = RECT::default();
        // SAFETY: only writes the area.
        let _ = unsafe { GetWindowRect(self.handle(), &raw mut area) };
        area_of(&area)
    }

    /// The part of its area that can be seen. Around that is a frame to take hold of.
    pub fn visible_area(self) -> Area {
        let mut area = RECT::default();
        let size = u32::try_from(size_of::<RECT>()).unwrap_or_default();
        // SAFETY: only writes the area, which `size` is for.
        let is_told =
            unsafe { DwmGetWindowAttribute(self.handle(), DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut area).cast(), size) }.is_ok();
        if is_told { area_of(&area) } else { self.area() }
    }

    pub fn class(self) -> String {
        let mut name = [0; 256];
        // SAFETY: no more is written than there is room for.
        let length = unsafe { GetClassNameW(self.handle(), &mut name) };
        String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or_default()])
    }

    /// Whether it is one of the controls of Windows of that name, or made from one.
    pub fn is_kind(self, name: &str) -> bool {
        self.class().to_ascii_uppercase().contains(name)
    }

    /// Windows Forms does what it is asked for before it answers, and nobody else can ask until then. Messages do not wait.
    pub fn is_from_forms(self) -> bool {
        self.class().starts_with("WindowsForms")
    }

    /// WPF draws all controls of a window itself.
    pub fn is_from_wpf(self) -> bool {
        self.class().starts_with("HwndWrapper")
    }

    /// Whether it has bars to scroll with, down or across.
    pub fn has_scroll_bars(self) -> bool {
        // SAFETY: only asks.
        let style = WINDOW_STYLE(unsafe { GetWindowLongW(self.handle(), GWL_STYLE) }.cast_unsigned());
        style.contains(WS_VSCROLL) || style.contains(WS_HSCROLL)
    }

    /// What in the app has the focus, or would have it if the app were in front; and what has caught the mouse.
    fn thread_info(self) -> GUITHREADINFO {
        let mut info =
            GUITHREADINFO { cbSize: u32::try_from(size_of::<GUITHREADINFO>()).unwrap_or_default(), ..Default::default() };
        // SAFETY: only writes what it is asked for, whose size it knows.
        let _ = unsafe { GetGUIThreadInfo(self.owner().0, &raw mut info) };
        info
    }

    pub fn focus(self) -> Option<Self> {
        Some(self.thread_info().hwndFocus.into()).filter(|window: &Self| window.exists())
    }

    // --- without the front window ---

    /// Has the app believe that this window of it is in front, so that something in it has the focus.
    pub fn activate(self) {
        let _shared = Shared::with(self);
        // SAFETY: while the threads share their input, this is what the app could do itself.
        let _ = unsafe { SetActiveWindow(self.handle()) };
    }

    pub fn take_focus(self) {
        let _shared = Shared::with(self);
        // SAFETY: as above.
        let _ = unsafe { SetFocus(Some(self.handle())) };
    }

    // --- messages ---

    fn post(self, message: u32, first: usize, second: LPARAM) -> Result<()> {
        // SAFETY: none of the messages here has pointers.
        unsafe { PostMessageW(Some(self.handle()), message, WPARAM(first), second) }
            .map_err(|error| PluginError::invalid(format!("the app takes no messages: {error}")))
    }

    fn ask(self, message: u32, first: usize, second: LPARAM) -> Option<usize> {
        let mut answer = 0;
        let patience = u32::try_from(PATIENCE.as_millis()).unwrap_or_default();
        // SAFETY: only the answer is written. The one message with a pointer has a text that ends in a zero and outlives this.
        let is_answered = unsafe {
            SendMessageTimeoutW(self.handle(), message, WPARAM(first), second, SMTO_ABORTIFHUNG, patience, Some(&raw mut answer))
        };
        (is_answered.0 != 0).then_some(answer)
    }

    /// Waits until the app has taken all that was posted to it, and answers whether it has. What is asked overtakes what is
    /// posted, so this posts a mark and asks for it. The window for writing in other scripts gets it, which every thread with
    /// windows has and no app uses.
    fn settle(self, limit: Duration) -> bool {
        // SAFETY: only asks.
        let hidden = Self::from(unsafe { ImmGetDefaultIMEWnd(self.handle()) });
        // Other windows may not keep the mark.
        if hidden.exists() { hidden.wait_for_mark(limit) } else { self.wait_for_mark(PATIENCE) || self.answers() }
    }

    fn wait_for_mark(self, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        let is_marked = || self.ask(WM_QUERYUISTATE, 0, LPARAM(0)).map(|state| state & UISF_ACTIVE != 0);
        let before = loop {
            match is_marked() {
                Some(before) => break before,
                None if !self.is_open() => return true,
                None if Instant::now() >= end => return false,
                // One that has been busy for long is given up at once.
                None => thread::sleep(Duration::from_millis(1)),
            }
        };
        let change = if before { UIS_CLEAR } else { UIS_SET };
        if self.post(WM_UPDATEUISTATE, change | UISF_ACTIVE << 16, LPARAM(0)).is_err() {
            return !self.is_open();
        }
        // An app that does not answer has not taken it either.
        while is_marked() != Some(!before) {
            if !self.is_open() {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            thread::sleep(Duration::from_micros(200));
        }
        true
    }

    /// Waits for an app that is busy, which would otherwise do what it is told long after that was said to be done.
    pub fn listen(self) -> Result<()> {
        self.settle(LISTENS_WITHIN)
            .then_some(())
            .ok_or_else(|| PluginError::timeout("the app is busy with something else and does not answer"))
    }

    pub fn close(self) {
        let _ = self.post(WM_CLOSE, 0, LPARAM(0));
    }

    pub fn write(self, text: &str) -> Result<()> {
        self.listen()?;
        let mut units = [0; 2];
        for letter in text.chars() {
            match letter {
                '\r' => {}
                '\n' | '\t' => {
                    self.strike(if letter == '\n' { VK_RETURN.0 } else { VK_TAB.0 }, false, false)?;
                    // What it writes is posted once it is taken, and would come after the next letters.
                    self.listen()?;
                }
                _ => {
                    for unit in letter.encode_utf16(&mut units) {
                        self.post(WM_CHAR, usize::from(*unit), LPARAM(1))?;
                    }
                }
            }
        }
        self.listen()?;
        // What a key writes is posted once the key is taken.
        self.listen()
    }

    pub fn press(self, key: &Key) -> Result<()> {
        let (code, is_extended) = match key.stroke {
            Stroke::Letter(letter) => return self.write(&letter.to_string()),
            Stroke::Key { code, is_extended } => (code, is_extended),
        };
        self.listen()?;
        let _held = (!key.held.is_empty()).then(|| Held::new(self, &key.held));
        let is_for_menus = key.held.contains(&VK_MENU) && !key.held.contains(&VK_CONTROL);
        self.strike(code, is_extended, is_for_menus)?;
        // It may be busy for long with what the key does.
        let _ = self.settle(PATIENCE) && self.settle(PATIENCE);
        Ok(())
    }

    fn strike(self, code: u16, is_extended: bool, is_for_menus: bool) -> Result<()> {
        // SAFETY: only looks at the layout of the keyboard.
        let place = unsafe { MapVirtualKeyW(code.into(), MAPVK_VK_TO_VSC) };
        let about = 1 | place << 16 | u32::from(is_extended) << 24 | u32::from(is_for_menus) << 29;
        let (down, up) = if is_for_menus { (WM_SYSKEYDOWN, WM_SYSKEYUP) } else { (WM_KEYDOWN, WM_KEYUP) };
        self.post(down, code.into(), LPARAM(about as isize))?;
        self.post(up, code.into(), LPARAM((about | 3 << 30) as isize))
    }

    // --- the controls of Windows ---

    /// Where the selected part of a field begins and ends, in units of UTF-16.
    pub fn selection(self) -> Option<(usize, usize)> {
        /// A longer text does not fit into the answer.
        const NOT_TOLD: usize = 0xFFFF_FFFF;
        let answer = self.is_kind("EDIT").then(|| self.ask(EM_GETSEL, 0, LPARAM(0))).flatten()? & NOT_TOLD;
        (answer != NOT_TOLD).then_some((answer & 0xFFFF, answer >> 16))
    }

    /// Whether a list with rows is in it.
    pub fn has_list(self) -> bool {
        unsafe extern "system" fn find(window: HWND, found: LPARAM) -> BOOL {
            let is_list = Window::from(window).is_kind(LIST);
            if is_list {
                // SAFETY: points to the value below, which outlives the search.
                unsafe { *(found.0 as *mut bool) = true };
            }
            (!is_list).into()
        }
        let mut found = false;
        // SAFETY: `find` only gets what is given here, and only until this returns.
        let _ = unsafe { EnumChildWindows(Some(self.handle()), Some(find), LPARAM(&raw mut found as isize)) };
        found
    }

    /// Which row of a list keys go to, counted from 0. Rows in groups are in another order than they are counted.
    pub fn focused_row(self) -> Option<usize> {
        const FROM_THE_START: usize = usize::MAX;
        const HAS_FOCUS: LPARAM = LPARAM(1);
        if !self.is_kind(LIST) || self.ask(LVM_ISGROUPVIEWENABLED, 0, LPARAM(0)) != Some(0) {
            return None;
        }
        self.ask(LVM_GETNEXTITEM, FROM_THE_START, HAS_FOCUS)
    }

    pub fn select_all(self) -> bool {
        self.is_kind("EDIT") && self.ask(EM_SETSEL, 0, LPARAM(-1)).is_some()
    }

    /// Replaces all that is written in a field, and tells its window. Answers false for what is no field of Windows.
    pub fn set_text(self, text: &str) -> bool {
        if !self.select_all() {
            return false;
        }
        let lines = text.replace("\r\n", "\n").replace('\n', "\r\n");
        let text: Vec<_> = lines.encode_utf16().chain([0]).collect();
        const CAN_BE_UNDONE: usize = 1;
        // The system takes this text over to the app, and it ends in a zero.
        self.ask(EM_REPLACESEL, CAN_BE_UNDONE, LPARAM(text.as_ptr() as isize)).is_some()
    }

    /// Clicks a button without its place on the screen.
    pub fn press_button(self) -> Result<()> {
        // SAFETY: only asks.
        let root = Self::from(unsafe { GetAncestor(self.handle(), GA_ROOT) });
        // A dialog only takes this while it is the active one.
        if self.focus().is_none() {
            root.activate();
        }
        self.post(BM_CLICK, 0, LPARAM(0))
    }

    /// Moves a slider and tells its window. Answers false where it does not go that far.
    pub fn slide(self, number: f64) -> bool {
        let end = |message| self.ask(message, 0, LPARAM(0)).map(|end| f64::from(end as i32));
        let (Some(low), Some(high)) = (end(TBM_GETRANGEMIN), end(TBM_GETRANGEMAX)) else { return false };
        (low..=high).contains(&number) && self.ask(TBM_SETPOSNOTIFY, 0, LPARAM(pixels(number) as isize)).is_some()
    }

    // --- the mouse ---

    /// Keeps it in front of the windows of all apps while this is there. Many controls look whether they are what is under
    /// the mouse, and otherwise take a click for one that ended elsewhere.
    fn uncover(self) -> Result<Uncovered> {
        static MOUSE: Mutex<()> = Mutex::new(());
        let mouse = MOUSE.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: only asks.
        let root = Self::from(unsafe { GetAncestor(self.handle(), GA_ROOT) });
        // SAFETY: only asks.
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongW(root.handle(), GWL_EXSTYLE) }.cast_unsigned());
        let is_moved = !style.contains(WS_EX_TOPMOST);
        if is_moved {
            // One that is busy would keep us waiting.
            if !self.keeps_up() && self.is_open() {
                return Err(PluginError::timeout("the app is too busy to be clicked"));
            }
            root.move_to(HWND_TOPMOST, SWP_NOACTIVATE);
        }
        Ok(Uncovered { window: root, is_moved, _mouse: mouse })
    }

    fn move_to(self, place: HWND, how: SET_WINDOW_POS_FLAGS) {
        // SAFETY: only changes the order of windows, on a desktop that nobody sees.
        let _ = unsafe { SetWindowPos(self.handle(), Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | how) };
    }

    /// Waits until the app has taken all that was posted to it, also while it is busy. Answers whether it has.
    fn keeps_up(self) -> bool {
        let end = Instant::now() + KEEPS_UP_WITHIN;
        self.settle(PATIENCE);
        while !self.answers() {
            if !self.is_open() || Instant::now() >= end {
                return false;
            }
        }
        true
    }

    /// The innermost window at a point of the screen. What else is in front there is of no matter to messages.
    fn at(self, point: Point) -> Self {
        // SAFETY: only asks.
        let mut inner = Self::from(unsafe { GetAncestor(self.handle(), GA_ROOT) });
        loop {
            // SAFETY: only asks.
            let next =
                unsafe { ChildWindowFromPointEx(inner.handle(), inner.inside(point), CWP_SKIPINVISIBLE | CWP_SKIPTRANSPARENT) };
            let next = Self::from(next);
            if !next.exists() || next == inner {
                return inner;
            }
            inner = next;
        }
    }

    fn inside(self, point: Point) -> POINT {
        let mut place = POINT { x: pixels(point.x), y: pixels(point.y) };
        // SAFETY: only writes the point.
        let _ = unsafe { ScreenToClient(self.handle(), &raw mut place) };
        place
    }

    fn point(self, point: Point) -> LPARAM {
        let POINT { x, y } = self.inside(point);
        pair(x, y)
    }

    pub fn click(self, point: Point, times: usize) -> Result<()> {
        self.at(point).click_inside(point, times)
    }

    /// Clicks this window and not what is in it.
    pub fn click_inside(self, point: Point, times: usize) -> Result<()> {
        const LEFT: usize = 1;
        let _alone = self.uncover()?;
        let place = self.point(point);
        self.post(WM_MOUSEMOVE, 0, place)?;
        for time in 0..times {
            self.post(if time % 2 == 0 { WM_LBUTTONDOWN } else { WM_LBUTTONDBLCLK }, LEFT, place)?;
            self.post(WM_LBUTTONUP, 0, place)?;
        }
        self.settle(PATIENCE);
        Ok(())
    }

    /// Moves something along with the mouse. Answers false where the app hands it to other apps: that goes by the real
    /// pointer, which is not ours to move.
    pub fn drag(self, path: &[(Point, Duration)]) -> Result<bool> {
        const LEFT: usize = 1;
        let [(first, _), .., (last, _)] = path else { return Ok(true) };
        let window = self.at(*first);
        let _held = Held::new(window, &[VK_LBUTTON]);
        window.post(WM_MOUSEMOVE, 0, window.point(*first))?;
        window.post(WM_LBUTTONDOWN, LEFT, window.point(*first))?;
        let began = Instant::now();
        for (point, at) in path {
            thread::sleep(at.saturating_sub(began.elapsed()));
            window.post(WM_MOUSEMOVE, LEFT, window.point(*point))?;
            // What the app makes of it shows once it has taken it.
            window.keeps_up();
            let caught = Self::from(window.thread_info().hwndCapture);
            if caught.exists() && caught.class() == "CLIPBRDWNDCLASS" {
                caught.strike(VK_ESCAPE.0, false, false)?;
                return Ok(false);
            }
        }
        let _alone = window.uncover()?;
        window.post(WM_LBUTTONUP, 0, window.point(*last))?;
        window.settle(PATIENCE);
        Ok(true)
    }

    /// Turns a wheel so that what is below or to the right comes into sight.
    pub fn wheel(self, point: Point, across: f64, down: f64) -> Result<()> {
        let is_across = across.abs() > down.abs();
        let distance = if is_across { across } else { -down };
        let notches = (distance.abs() / PIXELS_PER_NOTCH).ceil().max(1.0);
        let message = if is_across { WM_MOUSEHWHEEL } else { WM_MOUSEWHEEL };
        // Windows without room for more notches at once count them one by one.
        for _ in 0..pixels(notches) {
            let turn = pair(0, pixels(NOTCH.copysign(distance)));
            self.post(message, turn.0.cast_unsigned(), pair(pixels(point.x), pixels(point.y)))?;
        }
        self.settle(PATIENCE);
        Ok(())
    }

    /// Clicks with the right button. What that chooses and opens is up to the app.
    pub fn ask_for_menu(self, point: Point) -> Result<()> {
        const RIGHT: usize = 2;
        let _alone = self.uncover()?;
        let place = self.point(point);
        self.post(WM_MOUSEMOVE, 0, place)?;
        self.post(WM_RBUTTONDOWN, RIGHT, place)?;
        self.post(WM_RBUTTONUP, 0, place)
    }

    // --- the menu bar ---

    /// Its menu bar, if that is one of Windows itself.
    pub fn menu(self) -> Option<Menu> {
        // SAFETY: only asks.
        let menu = unsafe { GetMenu(self.handle()) };
        (!menu.is_invalid()).then_some(Menu { window: self, menu })
    }
}

pub fn area_of(area: &RECT) -> Area {
    let RECT { left, top, right, bottom } = *area;
    Area { left: left.into(), top: top.into(), right: right.into(), bottom: bottom.into() }
}

pub struct Menu {
    window: Window,
    menu: HMENU,
}

impl Menu {
    /// Chooses what is at the end of the path, without opening anything.
    pub fn choose(&self, path: &[String]) -> Result<()> {
        let mut menu = self.menu;
        for (depth, name) in path.iter().enumerate() {
            // SAFETY: only asks. A menu that is gone has no items.
            let count = unsafe { GetMenuItemCount(Some(menu)) }.max(0).cast_unsigned();
            let names: Vec<_> = (0..count).map(|item| name_of(menu, item)).collect();
            let at = position(&names, name)?;
            let at_as_u32 = u32::try_from(at).unwrap_or_default();
            // SAFETY: only asks.
            let (state, inner, id) = unsafe {
                let place = i32::try_from(at).unwrap_or_default();
                (GetMenuState(menu, at_as_u32, MF_BYPOSITION), GetSubMenu(menu, place), GetMenuItemID(menu, place))
            };
            if state & (MF_GRAYED.0 | MF_DISABLED.0) != 0 {
                return Err(is_disabled());
            }
            if depth + 1 == path.len() {
                if !inner.is_invalid() {
                    return Err(PluginError::invalid(format!("{name:?} is a menu; say what to choose in it")));
                }
                return self.window.post(WM_COMMAND, usize::try_from(id).unwrap_or_default(), LPARAM(0));
            }
            // An app may only now decide what is in it and what can be used.
            let place = isize::try_from(at).unwrap_or_default();
            self.window.ask(WM_INITMENUPOPUP, inner.0 as usize, LPARAM(place));
            menu = inner;
        }
        Ok(())
    }
}

pub fn is_disabled() -> PluginError {
    PluginError::invalid("this menu item is disabled")
}

/// Where a name is in a menu.
pub fn position(names: &[String], name: &str) -> Result<usize> {
    names.iter().position(|known| known == name).ok_or_else(|| {
        let there: Vec<_> = names.iter().filter(|name| !name.is_empty()).map(|name| format!("{name:?}")).collect();
        PluginError::invalid(format!("the menu has no {name:?}; it has {}", there.join(", ")))
    })
}

fn name_of(menu: HMENU, item: u32) -> String {
    let mut name = [0; 256];
    // SAFETY: no more is written than there is room for.
    let length = unsafe { GetMenuStringW(menu, item, Some(&mut name), MF_BYPOSITION) };
    plain(&String::from_utf16_lossy(&name[..usize::try_from(length).unwrap_or_default()]))
}

/// A name without the mark of its letter and without its shortcut.
fn plain(name: &str) -> String {
    let name = name.split('\t').next().unwrap_or_default();
    let mut letters = name.chars();
    let mut plain = String::new();
    while let Some(letter) = letters.next() {
        plain.extend(if letter == '&' { letters.next() } else { Some(letter) });
    }
    plain
}

/// A window that no other is over, for as long as this is there.
struct Uncovered {
    window: Window,
    is_moved: bool,
    _mouse: MutexGuard<'static, ()>,
}

impl Drop for Uncovered {
    fn drop(&mut self) {
        let wait = if self.window.keeps_up() { SET_WINDOW_POS_FLAGS::default() } else { SWP_ASYNCWINDOWPOS };
        if self.is_moved {
            self.window.move_to(HWND_NOTOPMOST, SWP_NOACTIVATE | wait);
        }
    }
}

/// While this is there, our thread and that of a window share the focus and the state of the keyboard.
struct Shared {
    ours: u32,
    theirs: u32,
}

impl Shared {
    fn with(window: Window) -> Self {
        let theirs = window.owner().0;
        let mut message = MSG::default();
        // SAFETY: looking for messages only has the system give our thread a queue, without which it shares nothing.
        let ours = unsafe {
            let _ = PeekMessageW(&raw mut message, None, 0, 0, PEEK_MESSAGE_REMOVE_TYPE(PM_NOREMOVE.0));
            let ours = GetCurrentThreadId();
            let _ = AttachThreadInput(ours, theirs, true);
            ours
        };
        Self { ours, theirs }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: undoes what `with` did. A thread that has ended is no longer attached.
        let _ = unsafe { AttachThreadInput(self.ours, self.theirs, false) };
    }
}

/// Keys that an app finds held, for as long as this is there. The real keyboard does not notice.
struct Held {
    before: [u8; 256],
    _shared: Shared,
}

impl Held {
    fn new(window: Window, keys: &[VIRTUAL_KEY]) -> Self {
        const DOWN: u8 = 0x80;
        let shared = Shared::with(window);
        let mut state = [0; 256];
        // SAFETY: only fills in and takes the state of all keys.
        let _ = unsafe { GetKeyboardState(&mut state) };
        let before = state;
        keys.iter().for_each(|key| state[usize::from(key.0)] = DOWN);
        // SAFETY: as above.
        let _ = unsafe { SetKeyboardState(&state) };
        Self { before, _shared: shared }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: gives back the state it had.
        let _ = unsafe { SetKeyboardState(&self.before) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_names_of_menu_items() {
        assert_eq!(plain("&File"), "File");
        assert_eq!(plain("Save &As...\tCtrl+Shift+S"), "Save As...");
        assert_eq!(plain("Fish && Chips"), "Fish & Chips");
    }

    #[test]
    fn packs_places_left_of_the_screen() {
        assert_eq!(pair(-1, 2).0, 0x0002_FFFF);
    }
}
