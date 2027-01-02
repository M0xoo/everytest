//! What macOS tells about the windows of an app, and ways to use them that leave the mouse and the keyboard alone.

use std::{
    collections::HashMap,
    ffi::c_void,
    hash::{Hash, Hasher},
    ptr,
    sync::{
        LazyLock,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

use core_foundation::{
    array::{CFArray, CFArrayRef},
    base::{CFGetTypeID, CFHash, CFRange, CFType, CFTypeRef, TCFType},
    boolean::CFBoolean,
    data::{CFData, CFDataRef},
    dictionary::CFDictionary,
    number::CFNumber,
    string::{CFString, CFStringRef},
};
use everytest_app_sdk::{Area, Point};

type AxError = i32;
type Event = *const c_void;

/// The app was busy with what it was asked for, such as showing a menu, when it should have answered.
const CANNOT_COMPLETE: AxError = -25204;
const POINT: u32 = 1;
const SIZE: u32 = 2;
const RANGE: u32 = 4;
/// Seconds the app gets for an answer.
const PATIENCE: f32 = 2.0;

/// More of a table than this is not looked at, only what can be seen of it.
pub const MOST_CHILDREN: usize = 500;
const DEEPEST: i32 = 200;

pub const SHIFT: u64 = 1 << 17;
pub const CONTROL: u64 = 1 << 18;
pub const OPTION: u64 = 1 << 19;
pub const COMMAND: u64 = 1 << 20;

const LEFT_DOWN: u32 = 1;
const LEFT_UP: u32 = 2;
const RIGHT_DOWN: u32 = 3;
const RIGHT_UP: u32 = 4;
const LEFT_DRAGGED: u32 = 6;
const CLICKS: u32 = 1;
/// The window an event is for, the one below the pointer, and the one there that takes events.
const WINDOWS: [u32; 3] = [51, 91, 92];
const ALL_WINDOWS: u32 = 0;
/// The layer of what is dragged from one place to another.
const PICTURES_UNDER_POINTER: i64 = 500;
/// How far the mouse has to move until all apps take it for a drag.
const BEGINS_AFTER: f64 = 5.0;
/// How long an app may take to hand something over. The slowest of 330 took 63 ms.
const BEGINS_WITHIN: Duration = Duration::from_millis(250);
/// How long something may need to show its new number or place.
const MOVES_WITHIN: Duration = Duration::from_millis(200);
/// How long an app may take until something is dropped, or has gone back to where it was.
const DROPS_WITHIN: Duration = Duration::from_secs(3);

/// The keys that write something.
const WRITING_KEYS: u16 = 51;
const DISPLAY: u16 = 3;
const NO_DEAD_KEYS: u32 = 1;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Pair(f64, f64);

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn _AXUIElementGetWindow(element: CFTypeRef, window: *mut u32) -> AxError;
    fn AXUIElementGetPid(element: CFTypeRef, pid: *mut i32) -> AxError;
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> AxError;
    fn AXUIElementCopyMultipleAttributeValues(
        element: CFTypeRef,
        names: CFArrayRef,
        options: u32,
        values: *mut CFArrayRef,
    ) -> AxError;
    fn AXUIElementCopyActionNames(element: CFTypeRef, names: *mut CFArrayRef) -> AxError;
    fn AXUIElementSetAttributeValue(element: CFTypeRef, name: CFStringRef, value: CFTypeRef) -> AxError;
    fn AXUIElementPerformAction(element: CFTypeRef, action: CFStringRef) -> AxError;
    fn AXValueCreate(kind: u32, from: *const c_void) -> CFTypeRef;
    fn AXValueGetTypeID() -> usize;
    fn AXValueGetValue(value: CFTypeRef, kind: u32, to: *mut c_void) -> bool;
    fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, is_down: bool) -> Event;
    fn CGEventCreateMouseEvent(source: *const c_void, kind: u32, place: Pair, button: u32) -> Event;
    fn CGEventKeyboardSetUnicodeString(event: Event, length: usize, text: *const u16);
    fn CGEventSetFlags(event: Event, flags: u64);
    fn CGEventSetTimestamp(event: Event, nanoseconds: u64);
    fn CGEventSetWindowLocation(event: Event, place: Pair);
    fn CGEventSetIntegerValueField(event: Event, field: u32, value: i64);
    fn CGEventPostToPid(pid: i32, event: Event);
    fn CGWindowListCopyWindowInfo(options: u32, relative_to: u32) -> CFArrayRef;
    fn CFRelease(value: CFTypeRef);
}

unsafe extern "C" {
    fn clock_gettime_nsec_np(clock: libc::clockid_t) -> u64;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: CFStringRef;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> CFTypeRef;
    fn TISGetInputSourceProperty(source: CFTypeRef, name: CFStringRef) -> CFDataRef;
    fn LMGetKbdType() -> u8;
    fn GetProcessForPID(pid: i32, process: *mut [u32; 2]) -> i32;
    fn UCKeyTranslate(
        layout: *const u8,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        most: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
}

/// Which key writes which letter without any other held.
pub fn letters() -> HashMap<char, u16> {
    // SAFETY: the layout is only read while its source is held, and each call may write one letter to `letter`.
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return HashMap::new();
        }
        let source = CFType::wrap_under_create_rule(source);
        let layout = TISGetInputSourceProperty(source.as_CFTypeRef(), kTISPropertyUnicodeKeyLayoutData);
        if layout.is_null() {
            return HashMap::new();
        }
        let layout = CFData::wrap_under_get_rule(layout);
        let keyboard = LMGetKbdType().into();
        let written = |key| {
            let (mut dead_keys, mut length, mut letter) = (0, 0, 0);
            let error = UCKeyTranslate(
                layout.bytes().as_ptr(),
                key,
                DISPLAY,
                0,
                keyboard,
                NO_DEAD_KEYS,
                &raw mut dead_keys,
                1,
                &raw mut length,
                &raw mut letter,
            );
            let letter = char::from_u32(letter.into()).filter(|_| error == 0 && length == 1)?;
            Some((letter, key))
        };
        (0..WRITING_KEYS).filter_map(written).collect()
    }
}

pub fn is_allowed() -> bool {
    // SAFETY: takes and changes nothing.
    unsafe { AXIsProcessTrusted() }
}

/// Something in an app: the app itself, a window, or what is in it.
#[derive(Clone, PartialEq)]
pub struct Node(CFType);

impl Eq for Node {}

impl Hash for Node {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // SAFETY: asks for a number of an object that is there.
        state.write_usize(unsafe { CFHash(self.0.as_CFTypeRef()) });
    }
}

// SAFETY: it only names something in another process, and the functions that take it can be called from any thread.
unsafe impl Send for Node {}
// SAFETY: as above; nothing in it changes.
unsafe impl Sync for Node {}

/// What there is to know about a [`Node`]; empty where it says nothing.
#[derive(Default)]
pub struct Known {
    pub role: String,
    pub subrole: String,
    pub title: String,
    pub description: String,
    pub placeholder: String,
    pub id: String,
    pub value: String,
    pub number: Option<f64>,
    pub is_enabled: Option<bool>,
    pub is_focused: bool,
    pub is_selected: bool,
    pub is_modal: bool,
    pub area: Area,
    pub children: Vec<Node>,
}

const CHILDREN: &str = "AXChildren";

const NAMES: &[&str] = &[
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXPlaceholderValue",
    "AXIdentifier",
    "AXValue",
    "AXEnabled",
    "AXFocused",
    "AXSelected",
    "AXModal",
    "AXPosition",
    "AXSize",
    CHILDREN,
];

type CopyHierarchy = unsafe extern "C" fn(CFTypeRef, CFArrayRef, CFTypeRef, *mut CFTypeRef) -> AxError;

/// What Xcode asks with. It is not documented, so it may be missing one day.
static COPY_HIERARCHY: LazyLock<Option<CopyHierarchy>> = LazyLock::new(|| {
    // SAFETY: looks for a function that is of this type if it is there.
    unsafe {
        let function = libc::dlsym(libc::RTLD_DEFAULT, c"AXUIElementCopyHierarchy".as_ptr());
        (!function.is_null()).then(|| std::mem::transmute::<*mut c_void, CopyHierarchy>(function))
    }
});

impl Known {
    /// Whether it is a window with a button that puts it away, which dialogs lack.
    pub fn can_shrink(&self, others: &HashMap<Node, Self>) -> bool {
        self.children.iter().filter_map(|child| others.get(child)).any(|child| child.subrole == "AXMinimizeButton")
    }

    fn from(value: impl Fn(&'static str) -> Option<CFType>) -> Self {
        let string = |name| value(name).as_ref().map(text).unwrap_or_default();
        let is = |name| value(name).as_ref().and_then(is_true);
        let two = |name, kind| value(name).map(|value| pair(&value, kind)).unwrap_or_default();
        let (Pair(left, top), Pair(width, height)) = (two("AXPosition", POINT), two("AXSize", SIZE));
        let number = || value("AXValue")?.downcast::<CFNumber>()?.to_f64();
        Self {
            role: string("AXRole"),
            subrole: string("AXSubrole"),
            title: string("AXTitle"),
            description: string("AXDescription"),
            placeholder: string("AXPlaceholderValue"),
            id: string("AXIdentifier"),
            value: string("AXValue"),
            number: number().or_else(|| is("AXValue").map(|is| f64::from(u8::from(is)))),
            is_enabled: is("AXEnabled"),
            is_focused: is("AXFocused") == Some(true),
            is_selected: is("AXSelected") == Some(true),
            is_modal: is("AXModal") == Some(true),
            area: Area { left, top, right: left + width, bottom: top + height },
            children: value(CHILDREN).as_ref().map(nodes).unwrap_or_default(),
        }
    }
}

fn text(value: &CFType) -> String {
    value.downcast::<CFString>().map(|text| text.to_string()).unwrap_or_default()
}

fn is_true(value: &CFType) -> Option<bool> {
    value.downcast::<CFBoolean>().map(Into::into)
}

fn pair(value: &CFType, kind: u32) -> Pair {
    let mut pair = Pair::default();
    // SAFETY: a point and a size are two doubles each, and it answers false and writes nothing for any other kind.
    unsafe {
        if CFGetTypeID(value.as_CFTypeRef()) == AXValueGetTypeID() {
            AXValueGetValue(value.as_CFTypeRef(), kind, (&raw mut pair).cast());
        }
    }
    pair
}

fn nodes(value: &CFType) -> Vec<Node> {
    let Some(list) = value.downcast::<CFArray>() else { return Vec::new() };
    // SAFETY: the list holds references to objects, which are retained here.
    list.iter().map(|item| Node(unsafe { CFType::wrap_under_get_rule(*item) })).collect()
}

impl Node {
    pub fn app(pid: i32) -> Self {
        // SAFETY: creates an object that is ours to release.
        unsafe {
            let app = AXUIElementCreateApplication(pid);
            AXUIElementSetMessagingTimeout(app, PATIENCE);
            Self(CFType::wrap_under_create_rule(app))
        }
    }

    /// The process that draws it, which can be another one than that of the app.
    pub fn pid(&self) -> Option<i32> {
        let mut pid = 0;
        // SAFETY: writes one number.
        let error = unsafe { AXUIElementGetPid(self.0.as_CFTypeRef(), &raw mut pid) };
        (error == 0).then_some(pid)
    }

    /// The number that the system has for the window it is in.
    pub fn window_number(&self) -> Option<u32> {
        let mut number = 0;
        // SAFETY: writes one number.
        let error = unsafe { _AXUIElementGetWindow(self.0.as_CFTypeRef(), &raw mut number) };
        (error == 0).then_some(number)
    }

    /// Several attributes with one question. Those it does not have are of a type that nobody expects.
    fn ask(&self, names: &[&'static str]) -> Option<Vec<CFType>> {
        let names: Vec<_> = names.iter().map(|name| CFString::from_static_string(name)).collect();
        let mut values: CFArrayRef = ptr::null();
        // SAFETY: on success `values` is a new list that is ours to release.
        let values = unsafe {
            let list = CFArray::from_CFTypes(&names);
            let error =
                AXUIElementCopyMultipleAttributeValues(self.0.as_CFTypeRef(), list.as_concrete_TypeRef(), 0, &raw mut values);
            if error != 0 || values.is_null() {
                return None;
            }
            CFArray::<CFType>::wrap_under_create_rule(values)
        };
        Some(values.iter().map(|value| value.clone()).collect())
    }

    /// Nothing if it is gone.
    pub fn know(&self) -> Option<Known> {
        let values = self.ask(NAMES)?;
        Some(Known::from(|name| values.get(NAMES.iter().position(|known| *known == name)?).cloned()))
    }

    /// What there is to know about this and what is in it, with one question. What another process draws is left out.
    pub fn know_all(&self) -> HashMap<Self, Known> {
        let alone = || self.know().map(|known| (self.clone(), known)).into_iter().collect();
        let Some(copy_hierarchy) = *COPY_HIERARCHY else { return alone() };
        let names: Vec<_> = NAMES.iter().map(|name| CFString::from_static_string(name)).collect();
        let children = CFArray::from_CFTypes(&[CFString::from_static_string(CHILDREN)]);
        let options = CFDictionary::from_CFType_pairs(&[
            (CFString::from_static_string("AXCHAA"), children.as_CFType()),
            (CFString::from_static_string("AXCHMAC"), CFNumber::from(MOST_CHILDREN as i64).as_CFType()),
            (CFString::from_static_string("AXCHMD"), CFNumber::from(DEEPEST).as_CFType()),
        ]);
        let mut found: CFTypeRef = ptr::null();
        // SAFETY: everything outlives the call, and on success `found` is a new dictionary that is ours to release.
        let found = unsafe {
            let names = CFArray::from_CFTypes(&names);
            let options = options.as_concrete_TypeRef().cast();
            if copy_hierarchy(self.0.as_CFTypeRef(), names.as_concrete_TypeRef(), options, &raw mut found) != 0 || found.is_null()
            {
                return alone();
            }
            CFType::wrap_under_create_rule(found)
        };
        let Some(found) = found.downcast::<CFDictionary>() else { return alone() };
        let (nodes, told) = found.get_keys_and_values();
        let known = nodes.into_iter().zip(told).map(|(node, told)| {
            // SAFETY: the dictionary holds elements and, for each, a dictionary by the names of attributes.
            let (node, told) = unsafe {
                (CFType::wrap_under_get_rule(node), CFDictionary::<CFString, CFType>::wrap_under_get_rule(told.cast()))
            };
            let value = |name| {
                let entry = told.find(CFString::from_static_string(name))?.downcast::<CFDictionary>()?;
                let value = *entry.find(CFString::from_static_string("value").as_CFTypeRef())?;
                // SAFETY: the entry holds an object, which is retained here.
                Some(unsafe { CFType::wrap_under_get_rule(value) })
            };
            (Self(node), Known::from(value))
        });
        // Of what another process draws, only the name is there.
        let mut known: HashMap<_, _> = known.filter(|(_, known)| !known.role.is_empty()).collect();
        if !known.contains_key(self) {
            known.extend(alone());
        }
        known
    }

    /// The rows of a table that can be seen, if it says so.
    pub fn visible_rows(&self) -> Option<Vec<Self>> {
        self.ask(&["AXVisibleRows"])?.first().map(nodes).filter(|rows| !rows.is_empty())
    }

    /// Those of the app, the frontmost first; nothing if the app does not answer.
    pub fn windows(&self) -> Option<Vec<Self>> {
        self.ask(&["AXWindows"])?.first().map(nodes)
    }

    pub fn child(&self, name: &'static str) -> Option<Self> {
        let value = self.ask(&[name])?.into_iter().next()?;
        // SAFETY: asks for the type of an object that is there.
        let is_node = unsafe { CFGetTypeID(value.as_CFTypeRef()) == CFGetTypeID(self.0.as_CFTypeRef()) };
        is_node.then_some(Self(value))
    }

    pub fn can(&self, action: &str) -> bool {
        let mut names: CFArrayRef = ptr::null();
        // SAFETY: on success `names` is a new list of strings that is ours to release.
        let names = unsafe {
            if AXUIElementCopyActionNames(self.0.as_CFTypeRef(), &raw mut names) != 0 || names.is_null() {
                return false;
            }
            CFArray::<CFString>::wrap_under_create_rule(names)
        };
        names.iter().any(|name| *name == action)
    }

    fn set(&self, name: &'static str, value: &CFType) -> bool {
        let name = CFString::from_static_string(name);
        // SAFETY: all three outlive the call.
        unsafe { AXUIElementSetAttributeValue(self.0.as_CFTypeRef(), name.as_concrete_TypeRef(), value.as_CFTypeRef()) == 0 }
    }

    pub fn turn_on(&self, name: &'static str) -> bool {
        self.set(name, &CFBoolean::true_value().as_CFType())
    }

    pub fn set_text(&self, text: &str) -> bool {
        self.set("AXValue", &CFString::new(text).as_CFType())
    }

    pub fn selected_text(&self) -> Option<String> {
        self.ask(&["AXSelectedText"])?.first()?.downcast::<CFString>().map(|text| text.to_string())
    }

    pub fn replace_selected(&self, text: &str) -> bool {
        self.set("AXSelectedText", &CFString::new(text).as_CFType())
    }

    /// Answers false for what holds no text.
    pub fn select_all(&self) -> bool {
        let length = self.know().map_or(0, |known| known.value.encode_utf16().count());
        let Ok(length) = isize::try_from(length) else { return false };
        let range = CFRange::init(0, length);
        // SAFETY: a range is what this kind is made from, and the new object is ours to release.
        let range = unsafe { CFType::wrap_under_create_rule(AXValueCreate(RANGE, (&raw const range).cast())) };
        self.set("AXSelectedTextRange", &range)
    }

    /// Chooses one of what it lists.
    pub fn choose(&self, child: &Self) -> bool {
        self.set("AXSelectedChildren", &CFArray::from_CFTypes(std::slice::from_ref(&child.0)).as_CFType())
    }

    pub fn set_number(&self, number: f64) -> bool {
        self.set("AXValue", &CFNumber::from(number).as_CFType())
    }

    /// Whether it stands there soon: sliders of web pages take a number, say so, and stay where they are.
    pub fn comes_to(&self, goal: f64) -> bool {
        let is_there = |at: f64| (at - goal).abs() <= goal.abs().max(1.0) * 1e-6;
        self.number_once(is_there).is_some_and(is_there)
    }

    /// Whether it soon is somewhere else than in this area.
    pub fn comes_from(&self, area: &Area) -> bool {
        let end = Instant::now() + MOVES_WITHIN;
        loop {
            if self.know().is_none_or(|known| known.area != *area) {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Its number as soon as it is as wanted, or what it is when it had the time to move.
    fn number_once(&self, is_wanted: impl Fn(f64) -> bool) -> Option<f64> {
        let end = Instant::now() + MOVES_WITHIN;
        loop {
            let at = self.know()?.number?;
            if is_wanted(at) || Instant::now() >= end {
                return Some(at);
            }
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// For sliders that take no number, such as SwiftUI's: goes there in the steps they have, and answers where it ended.
    pub fn step_to(&self, goal: f64) -> Option<f64> {
        let mut at = self.can("AXIncrement").then(|| self.know()?.number)??;
        loop {
            let action = if at < goal { "AXIncrement" } else { "AXDecrement" };
            if at == goal || !self.perform(action) {
                return Some(at);
            }
            let next = self.number_once(|next| next != at)?;
            if (next - goal).abs() >= (at - goal).abs() {
                return Some(next);
            }
            at = next;
        }
    }

    pub fn perform(&self, action: &str) -> bool {
        let action = CFString::new(action);
        // SAFETY: both outlive the call.
        let error = unsafe { AXUIElementPerformAction(self.0.as_CFTypeRef(), action.as_concrete_TypeRef()) };
        matches!(error, 0 | CANNOT_COMPLETE)
    }
}

/// A key goes down and up, in one app only.
pub fn press_key(pid: i32, code: u16, flags: u64, text: &str) {
    let text: Vec<_> = text.encode_utf16().collect();
    for is_down in [true, false] {
        // SAFETY: the event is ours to release, and `text` outlives the call that copies it.
        unsafe {
            let event = CGEventCreateKeyboardEvent(ptr::null(), code, is_down);
            CGEventSetFlags(event, flags);
            if !text.is_empty() {
                CGEventKeyboardSetUnicodeString(event, text.len(), text.as_ptr());
            }
            CGEventPostToPid(pid, event);
            CFRelease(event);
        }
    }
}

/// A mouse that only one window hears of. The pointer stays where it is.
pub struct Mouse {
    pub pid: i32,
    pub window: u32,
    /// Where the window is.
    pub corner: Point,
}

impl Mouse {
    fn send(&self, kind: u32, point: Point, clicks: i64) {
        // SAFETY: the event is ours to release.
        unsafe {
            let button = matches!(kind, RIGHT_DOWN | RIGHT_UP).into();
            let event = CGEventCreateMouseEvent(ptr::null(), kind, Pair(point.x, point.y), button);
            CGEventSetTimestamp(event, clock_gettime_nsec_np(libc::CLOCK_UPTIME_RAW));
            CGEventSetWindowLocation(event, Pair(point.x - self.corner.x, point.y - self.corner.y));
            CGEventSetIntegerValueField(event, CLICKS, clicks);
            WINDOWS.iter().for_each(|field| CGEventSetIntegerValueField(event, *field, self.window.into()));
            CGEventPostToPid(self.pid, event);
            CFRelease(event);
        }
    }

    /// The first click on a window in the background only wakes it, so that one goes beside everything in it. Tables and
    /// others only take a double click in an app that takes itself for the one in front, which it is told here: the one
    /// in front stays there and keeps the keyboard. Answers whether it could be told.
    fn wake(&self) -> bool {
        let is_told = self.tell_active();
        let beside = Point { x: self.corner.x - 1.0, y: self.corner.y - 1.0 };
        self.send(LEFT_DOWN, beside, 1);
        self.send(LEFT_UP, beside, 1);
        // It has taken in what was sent before the first answer by the time of the second.
        let app = Node::app(self.pid);
        let _ = app.windows().is_some() && app.windows().is_some();
        is_told
    }

    /// Sends the app what it gets from the system when it comes to the front.
    fn tell_active(&self) -> bool {
        const LENGTH: u8 = 0xf8;
        const ACTIVATION: u8 = 0x0d;
        type Post = unsafe extern "C" fn(*const [u32; 2], *const u8) -> i32;
        let mut record = [0; LENGTH as usize];
        (record[4], record[8], record[0x8a]) = (LENGTH, ACTIVATION, 1);
        record[0x3c..0x40].copy_from_slice(&self.window.to_ne_bytes());
        let mut process = [0; 2];
        // SAFETY: looks for a function that is of this type if it is there. It reads a record of the length that it says.
        unsafe {
            let post = libc::dlsym(libc::RTLD_DEFAULT, c"SLPSPostEventRecordTo".as_ptr());
            !post.is_null()
                && GetProcessForPID(self.pid, &raw mut process) == 0
                && std::mem::transmute::<*mut c_void, Post>(post)(&raw const process, record.as_ptr()) == 0
        }
    }

    /// Answers whether the app takes clicks as when it is in front.
    pub fn click(&self, point: Point, times: i64) -> bool {
        let is_awake = self.wake();
        for clicks in 1..=times {
            self.send(LEFT_DOWN, point, clicks);
            self.send(LEFT_UP, point, clicks);
        }
        is_awake
    }

    pub fn right_click(&self, point: Point) {
        self.wake();
        self.send(RIGHT_DOWN, point, 1);
        self.send(RIGHT_UP, point, 1);
    }

    /// Along points, each a while after the first. Answers false when it is not known where it was let go.
    ///
    /// What an app hands over with a picture under the pointer ends with the next move of the mouse, as no button is really
    /// held. So that move goes to the end of the way, and nothing on the way gets it.
    pub fn drag(&self, path: &[(Point, Duration)]) -> bool {
        let ([(from, start), ..], [.., (to, _)]) = (path, path) else { return true };
        self.wake();
        self.send(LEFT_DOWN, *from, 1);
        let began = Instant::now();
        // All apps take the first move for a drag, as it is more than a shaky hand. A next one would end what an app is about
        // to hand over.
        let is_near = |(point, _): &&(Point, Duration)| (point.x - from.x).hypot(point.y - from.y) < BEGINS_AFTER;
        let near = path[1..].iter().take_while(is_near).count().min(path.len().saturating_sub(2));
        let mut at_least = BEGINS_WITHIN;
        for (point, at) in &path[1 + near..] {
            thread::sleep(at.saturating_sub(*start).saturating_sub(began.elapsed()));
            self.send(LEFT_DRAGGED, *point, 1);
            if let Some(picture) = self.begins_to_hand_over(at_least) {
                return self.hand_over(picture, *to);
            }
            at_least = Duration::ZERO;
        }
        self.send(LEFT_UP, *to, 1);
        true
    }

    fn hand_over(&self, picture: u32, to: Point) -> bool {
        self.send(LEFT_DRAGGED, to, 1);
        let end = Instant::now() + DROPS_WITHIN;
        let mut shown = Some(picture);
        while shown == Some(picture) && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
            shown = self.picture();
        }
        // It had ended before, and that move began another one.
        let begins_over = shown != Some(picture) && shown.or_else(|| self.begins_to_hand_over(Duration::ZERO)).is_some();
        while begins_over && self.picture().is_some() && Instant::now() < end {
            thread::sleep(Duration::from_millis(5));
        }
        self.send(LEFT_UP, to, 1);
        !begins_over
    }

    /// Waits until the app has taken in what was sent, for `at_least` in any case, and answers the picture of what it hands
    /// over. Meanwhile it answers nothing.
    fn begins_to_hand_over(&self, at_least: Duration) -> Option<u32> {
        let began = Instant::now();
        let (answers, answered) = mpsc::channel();
        let app = Node::app(self.pid);
        // It has taken in what was sent before the first answer by the time of the second.
        thread::spawn(move || answers.send(app.windows().and_then(|_| app.windows()).is_some()));
        loop {
            let picture = self.picture();
            if picture.is_some() {
                return picture;
            }
            if answered.recv_timeout(Duration::from_millis(5)) != Err(RecvTimeoutError::Timeout) {
                break;
            }
        }
        // Now and then its answer overtakes a move.
        let mut picture = self.picture();
        while picture.is_none() && began.elapsed() < at_least {
            thread::sleep(Duration::from_millis(5));
            picture = self.picture();
        }
        picture
    }

    fn picture(&self) -> Option<u32> {
        windows_of(self.pid, PICTURES_UNDER_POINTER).into_iter().find_map(|(number, _, is_shown)| is_shown.then_some(number))
    }
}

/// What is in front of an app, by the numbers that the system has for windows.
#[derive(Clone)]
pub struct Front {
    pub window: u32,
    /// What a sheet on it is drawn in, the lowest first, and how far from the top left of the window.
    pub sheet: Vec<(u32, Point)>,
}

/// Nothing if the app does not answer.
pub fn front(pid: i32, patience: Duration) -> Option<Front> {
    let hurry = |node: Node| {
        // SAFETY: changes only how long this object waits.
        unsafe { AXUIElementSetMessagingTimeout(node.0.as_CFTypeRef(), patience.as_secs_f32()) };
        node
    };
    let app = hurry(Node::app(pid));
    let front = hurry(app.child("AXFocusedWindow").or_else(|| app.windows()?.into_iter().next())?);
    let number = front.window_number()?;
    if front.know()?.role != "AXSheet" {
        return Some(Front { window: number, sheet: Vec::new() });
    }
    let window = hurry(front.child("AXParent")?).window_number()?;
    let windows = windows_of(pid, 0);
    let area = |number| windows.iter().find(|(other, ..)| *other == number).map(|(_, area, _)| *area);
    let (below, sheet) = (area(window)?, area(number)?);
    // The system draws a sheet in another window around that of the app.
    let is_part = |(other, area, _): &&(u32, Area, bool)| *other != window && area.middle() == sheet.middle();
    let from = |area: &Area| Point { x: area.left - below.left, y: area.top - below.top };
    Some(Front { window, sheet: windows.iter().filter(is_part).map(|(number, area, _)| (*number, from(area))).rev().collect() })
}

/// The same if the app does not answer, as well as the system knows it.
pub fn some_front(pid: i32) -> Option<Front> {
    Some(Front { window: windows_of(pid, 0).first()?.0, sheet: Vec::new() })
}

pub fn is_on_screen(pid: i32) -> bool {
    windows_of(pid, 0).first().is_some_and(|(.., is_shown)| *is_shown)
}

/// All windows of an app in one layer, and whether they are on the screen, the frontmost of those first.
fn windows_of(pid: i32, layer: i64) -> Vec<(u32, Area, bool)> {
    // SAFETY: answers a new list of dictionaries that is ours to release.
    let list = unsafe {
        let list = CGWindowListCopyWindowInfo(ALL_WINDOWS, 0);
        if list.is_null() {
            return Vec::new();
        }
        CFArray::<CFDictionary<CFString, CFType>>::wrap_under_create_rule(list)
    };
    let number = |window: &CFDictionary<CFString, CFType>, name| {
        window.find(CFString::from_static_string(name)).and_then(|value| value.downcast::<CFNumber>()?.to_i64())
    };
    let is_ours = |window: &CFDictionary<CFString, CFType>| {
        number(window, "kCGWindowOwnerPID") == Some(pid.into()) && number(window, "kCGWindowLayer") == Some(layer)
    };
    let area = |window: &CFDictionary<CFString, CFType>| {
        let bounds = window.find(CFString::from_static_string("kCGWindowBounds"))?.downcast::<CFDictionary>()?;
        let side = |name| {
            let side = *bounds.find(CFString::from_static_string(name).as_CFTypeRef())?;
            // SAFETY: the entry holds an object, which is retained here.
            unsafe { CFType::wrap_under_get_rule(side) }.downcast::<CFNumber>()?.to_f64()
        };
        let (left, top) = (side("X")?, side("Y")?);
        Some(Area { left, top, right: left + side("Width")?, bottom: top + side("Height")? })
    };
    let is_shown =
        |window: &CFDictionary<CFString, CFType>| window.contains_key(&CFString::from_static_string("kCGWindowIsOnscreen"));
    let known = |window: &CFDictionary<CFString, CFType>| {
        Some((number(window, "kCGWindowNumber")?.try_into().ok()?, area(window)?, is_shown(window)))
    };
    let mut windows: Vec<_> = list.iter().filter(|window| is_ours(window)).filter_map(|window| known(&window)).collect();
    // An app also has windows that are never shown.
    windows.sort_by_key(|(.., is_shown)| !is_shown);
    windows
}
