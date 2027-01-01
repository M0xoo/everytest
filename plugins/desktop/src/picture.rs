//! Pictures of a window on a Mac, as fast as videos need them.

use std::{
    ffi::c_void,
    sync::{LazyLock, Mutex},
};

use core_foundation::{
    array::{CFArray, CFArrayRef},
    base::TCFType,
    data::{CFData, CFDataRef},
};
use everytest_plugin_sdk::{PluginError, Result};

use crate::{ax::Front, film::Picture};

/// Also what the screen does not show, with one dot for each point.
const WHOLE: u32 = 1 << 11 | 1 << 9;
/// Four bytes for each dot.
const DOT: usize = 4;

type Image = *const c_void;
/// Answers a list with a picture for each window.
type Capture = unsafe extern "C" fn(i32, *const u32, u32, u32) -> CFArrayRef;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGImageGetWidth(image: Image) -> usize;
    fn CGImageGetHeight(image: Image) -> usize;
    fn CGImageGetBytesPerRow(image: Image) -> usize;
    fn CGImageGetDataProvider(image: Image) -> *const c_void;
    fn CGDataProviderCopyData(provider: *const c_void) -> CFDataRef;
}

/// Apple does not document these two, so they may be missing one day. What it documents takes twice as long, and its older
/// function answers nothing any more.
static CAPTURE: LazyLock<Option<(i32, Capture)>> = LazyLock::new(|| {
    // SAFETY: looks for functions that are of these types if they are there. The first one takes nothing.
    unsafe {
        let connection = libc::dlsym(libc::RTLD_DEFAULT, c"CGSMainConnectionID".as_ptr());
        let capture = libc::dlsym(libc::RTLD_DEFAULT, c"CGSHWCaptureWindowList".as_ptr());
        (!connection.is_null() && !capture.is_null()).then(|| {
            let connection = std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> i32>(connection);
            (connection(), std::mem::transmute::<*mut c_void, Capture>(capture))
        })
    }
});

/// Fails if macOS would give no pictures. It does not ask whoever sits there.
pub fn may_be_taken() -> Result<()> {
    /// While a process takes its first picture, macOS says for a moment that it may not. So a yes is kept, and nothing is
    /// taken before there is one.
    static MAY: Mutex<bool> = Mutex::new(false);
    let mut may = MAY.lock().unwrap();
    // SAFETY: it takes nothing.
    *may = *may || unsafe { CGPreflightScreenCaptureAccess() };
    may.then_some(()).ok_or_else(|| {
        PluginError::invalid(
            "macOS does not let this terminal film windows; allow it in System Settings › Privacy & Security › Screen Recording",
        )
    })
}

/// How a window looks now, with its sheet.
pub fn take(front: Option<Front>) -> Result<Picture> {
    let front = front.ok_or_else(|| PluginError::invalid("the app has no window"))?;
    let mut picture = take_window(front.window)?;
    for (window, from) in front.sheet {
        // It may have closed just now.
        let Ok(part) = take_window(window) else { continue };
        #[expect(clippy::cast_possible_truncation, reason = "no screen is that large")]
        lay(&part, &mut picture, (from.x.round() as isize, from.y.round() as isize));
    }
    Ok(picture)
}

/// Lays one picture over another, as far as it is seen through and as it fits.
fn lay(top: &Picture, below: &mut Picture, (left, down): (isize, isize)) {
    let place = |at: usize, by: isize, end: usize| at.checked_add_signed(by).filter(|at| *at < end);
    for (at, color) in top.colors.as_chunks::<DOT>().0.iter().enumerate() {
        let (x, y) = (place(at % top.width, left, below.width), place(at / top.width, down, below.height));
        let (Some(x), Some(y)) = (x, y) else { continue };
        let under = &mut below.colors[(y * below.width + x) * DOT..][..DOT];
        let rest = u32::from(u8::MAX - color[3]);
        for (under, over) in under.iter_mut().zip(color) {
            let shines = u32::from(*under) * rest / u32::from(u8::MAX);
            *under = over.saturating_add(u8::try_from(shines).unwrap_or(u8::MAX));
        }
    }
}

fn take_window(window: u32) -> Result<Picture> {
    let (connection, capture) =
        CAPTURE.ok_or_else(|| PluginError::invalid("this macOS has no way to film windows that EveryTest knows"))?;
    // SAFETY: the list is released at the end, its image belongs to it, and the copy of the data belongs to `data`.
    let (width, height, line, data) = unsafe {
        let images = capture(connection, &raw const window, 1, WHOLE);
        if images.is_null() {
            return Err(PluginError::invalid("the window has no picture"));
        }
        let images = CFArray::<*const c_void>::wrap_under_create_rule(images);
        let image = *images.get(0).ok_or_else(|| PluginError::invalid("the window has no picture"))?;
        let size = (CGImageGetWidth(image), CGImageGetHeight(image), CGImageGetBytesPerRow(image));
        let data = CGDataProviderCopyData(CGImageGetDataProvider(image));
        if data.is_null() {
            return Err(PluginError::invalid("the picture of the window is empty"));
        }
        (size.0, size.1, size.2, CFData::wrap_under_create_rule(data))
    };
    let bytes = data.bytes();
    let used = width * DOT;
    if used == 0 || height == 0 || line < used || bytes.len() < line * (height - 1) + used {
        return Err(PluginError::invalid("the picture of the window has an unknown form"));
    }
    // Lines can be longer than what they show.
    let colors = bytes.chunks(line).take(height).flat_map(|line| &line[..used]).copied().collect();
    Ok(Picture { width, height, colors })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lays_a_sheet_over_its_window() {
        let plain = |width, height, color: [u8; 4]| Picture { width, height, colors: color.repeat(width * height) };
        let blues = |picture: &Picture| picture.colors.iter().step_by(DOT).copied().collect::<Vec<_>>();
        let mut window = plain(3, 2, [100, 0, 0, 255]);
        lay(&plain(2, 2, [200, 0, 0, 255]), &mut window, (2, 1));
        assert_eq!(blues(&window), [100, 100, 100, 100, 100, 200], "what does not fit is left out");
        lay(&plain(1, 1, [0, 0, 0, 0]), &mut window, (0, 0));
        lay(&plain(1, 1, [20, 0, 0, 51]), &mut window, (1, 0));
        lay(&plain(1, 1, [9, 0, 0, 255]), &mut window, (-1, 0));
        assert_eq!(blues(&window), [100, 100, 100, 100, 100, 200], "it is seen through");
    }
}
