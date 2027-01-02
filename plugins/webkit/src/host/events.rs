//! Input as GTK tells of it, which pages take for that of a person.

use std::ffi::{c_char, c_double, c_int, c_uint};

use super::library::Object;

pub const MOVE: c_int = 3;
pub const PRESS: c_int = 4;
pub const RELEASE: c_int = 7;
pub const KEY_DOWN: c_int = 8;
pub const KEY_UP: c_int = 9;
pub const FOCUS: c_int = 12;
pub const WHEEL: c_int = 31;
pub const TOUCH_BEGIN: c_int = 37;
pub const TOUCH_END: c_int = 39;
/// A turn of the wheel by as many pixels as its fields say.
pub const SMOOTH: c_int = 4;

/// What all of them begin with.
#[repr(C)]
pub struct Any {
    pub kind: c_int,
    pub window: Object,
    pub is_sent: i8,
    pub time: u32,
}

#[repr(C)]
pub struct Motion {
    pub any: Any,
    pub x: c_double,
    pub y: c_double,
    axes: *mut c_double,
    pub state: c_uint,
    is_hint: i16,
    device: Object,
    pub x_root: c_double,
    pub y_root: c_double,
}

#[repr(C)]
pub struct Button {
    pub any: Any,
    pub x: c_double,
    pub y: c_double,
    axes: *mut c_double,
    pub state: c_uint,
    pub button: c_uint,
    device: Object,
    pub x_root: c_double,
    pub y_root: c_double,
}

#[repr(C)]
pub struct Wheel {
    pub any: Any,
    pub x: c_double,
    pub y: c_double,
    pub state: c_uint,
    pub direction: c_int,
    device: Object,
    pub x_root: c_double,
    pub y_root: c_double,
    pub delta_x: c_double,
    pub delta_y: c_double,
    is_stop: c_uint,
}

#[repr(C)]
pub struct Touch {
    pub any: Any,
    pub x: c_double,
    pub y: c_double,
    axes: *mut c_double,
    pub state: c_uint,
    /// Tells one finger from another.
    pub finger: Object,
    emulates_pointer: c_int,
    device: Object,
    pub x_root: c_double,
    pub y_root: c_double,
}

#[repr(C)]
pub struct Key {
    pub any: Any,
    pub state: c_uint,
    pub value: c_uint,
    length: c_int,
    string: *mut c_char,
    pub code: u16,
    group: u8,
    is_modifier: c_uint,
}

#[repr(C)]
pub struct Focus {
    kind: c_int,
    pub window: Object,
    is_sent: i8,
    pub is_in: i16,
}

/// Why something did not work, as GLib tells it.
#[repr(C)]
pub struct Failure {
    domain: u32,
    pub code: c_int,
    pub message: *const c_char,
}

/// A list of GLib.
#[repr(C)]
pub struct List {
    pub data: Object,
    pub next: *mut List,
    previous: *mut List,
}
