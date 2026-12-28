//! What macOS tells about the windows of an app, and ways to use them that leave the mouse and the keyboard alone.

use std::{collections::HashMap, ffi::c_void, ptr};

use core_foundation::{
    array::{CFArray, CFArrayRef},
    base::{CFGetTypeID, CFRange, CFType, CFTypeRef, TCFType},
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

pub const SHIFT: u64 = 1 << 17;
pub const CONTROL: u64 = 1 << 18;
pub const OPTION: u64 = 1 << 19;
pub const COMMAND: u64 = 1 << 20;

const LEFT_DOWN: u32 = 1;
const LEFT_UP: u32 = 2;
const ALL_WINDOWS: u32 = 0;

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
    fn CGEventPostToPid(pid: i32, event: Event);
    fn CGWindowListCopyWindowInfo(options: u32, relative_to: u32) -> CFArrayRef;
    fn CFRelease(value: CFTypeRef);
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: CFStringRef;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> CFTypeRef;
    fn TISGetInputSourceProperty(source: CFTypeRef, name: CFStringRef) -> CFDataRef;
    fn LMGetKbdType() -> u8;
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
    pub area: Area,
    pub children: Vec<Node>,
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
            "AXPosition",
            "AXSize",
            "AXChildren",
        ];
        let values = self.ask(NAMES)?;
        let [role, subrole, title, description, placeholder, id, value, enabled, focused, selected, position, size, children] =
            &*values
        else {
            return None;
        };
        let (Pair(left, top), Pair(width, height)) = (pair(position, POINT), pair(size, SIZE));
        let number = value.downcast::<CFNumber>().and_then(|number| number.to_f64());
        Some(Known {
            role: text(role),
            subrole: text(subrole),
            title: text(title),
            description: text(description),
            placeholder: text(placeholder),
            id: text(id),
            value: text(value),
            number: number.or_else(|| is_true(value).map(|is| f64::from(u8::from(is)))),
            is_enabled: is_true(enabled),
            is_focused: is_true(focused) == Some(true),
            is_selected: is_true(selected) == Some(true),
            area: Area { left, top, right: left + width, bottom: top + height },
            children: nodes(children),
        })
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

    pub fn actions(&self) -> Vec<String> {
        let mut names: CFArrayRef = ptr::null();
        // SAFETY: on success `names` is a new list of strings that is ours to release.
        let names = unsafe {
            if AXUIElementCopyActionNames(self.0.as_CFTypeRef(), &raw mut names) != 0 || names.is_null() {
                return Vec::new();
            }
            CFArray::<CFString>::wrap_under_create_rule(names)
        };
        names.iter().map(|name| name.to_string()).collect()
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

    /// Answers false for what holds no text.
    pub fn select_all(&self) -> bool {
        let length = self.know().map_or(0, |known| known.value.encode_utf16().count());
        let Ok(length) = isize::try_from(length) else { return false };
        let range = CFRange::init(0, length);
        // SAFETY: a range is what this kind is made from, and the new object is ours to release.
        let range = unsafe { CFType::wrap_under_create_rule(AXValueCreate(RANGE, (&raw const range).cast())) };
        self.set("AXSelectedTextRange", &range)
    }

    pub fn set_number(&self, number: f64) -> bool {
        self.set("AXValue", &CFNumber::from(number).as_CFType())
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

/// A click that only the app hears of. The pointer stays where it is.
pub fn click_at(pid: i32, point: Point) {
    for kind in [LEFT_DOWN, LEFT_UP] {
        // SAFETY: the event is ours to release.
        unsafe {
            let event = CGEventCreateMouseEvent(ptr::null(), kind, Pair(point.x, point.y), 0);
            CGEventPostToPid(pid, event);
            CFRelease(event);
        }
    }
}

/// The numbers that the system has for the windows of an app, the frontmost first.
pub fn window_numbers(pid: i32) -> Vec<i64> {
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
        number(window, "kCGWindowOwnerPID") == Some(pid.into()) && number(window, "kCGWindowLayer") == Some(0)
    };
    let mut windows: Vec<_> = list.iter().filter(|window| is_ours(window)).collect();
    // An app also has windows that are never shown.
    windows.sort_by_key(|window| !window.contains_key(&CFString::from_static_string("kCGWindowIsOnscreen")));
    windows.iter().filter_map(|window| number(window, "kCGWindowNumber")).collect()
}
