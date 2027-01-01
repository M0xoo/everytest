//! Pictures of a window on a Mac, as fast as videos need them.

use std::{ffi::c_void, sync::LazyLock};

use core_foundation::{
    base::TCFType,
    data::{CFData, CFDataRef},
};
use everytest_plugin_sdk::{PluginError, Result};

use crate::{ax, film::Picture};

const THIS_WINDOW: u32 = 1 << 3;
/// Without its shadow, and with one dot for each point.
const PLAIN: u32 = 1 | 1 << 4;
/// Four bytes for each dot.
const DOT: usize = 4;

#[repr(C)]
struct Area([f64; 4]);

/// As large as the window is.
const WHOLE: Area = Area([f64::INFINITY, f64::INFINITY, 0.0, 0.0]);

type Image = *const c_void;
type CreateImage = unsafe extern "C" fn(Area, u32, u32, u32) -> Image;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGImageGetWidth(image: Image) -> usize;
    fn CGImageGetHeight(image: Image) -> usize;
    fn CGImageGetBytesPerRow(image: Image) -> usize;
    fn CGImageGetDataProvider(image: Image) -> *const c_void;
    fn CGDataProviderCopyData(provider: *const c_void) -> CFDataRef;
    fn CGImageRelease(image: Image);
}

/// Apple wants apps to use something newer, so it may be missing one day.
static CREATE_IMAGE: LazyLock<Option<CreateImage>> = LazyLock::new(|| {
    // SAFETY: looks for a function that is of this type if it is there.
    unsafe {
        let function = libc::dlsym(libc::RTLD_DEFAULT, c"CGWindowListCreateImage".as_ptr());
        (!function.is_null()).then(|| std::mem::transmute::<*mut c_void, CreateImage>(function))
    }
});

/// Fails if macOS would give no pictures. It does not ask whoever sits there.
pub fn may_be_taken() -> Result<()> {
    // SAFETY: it takes nothing.
    if !unsafe { CGPreflightScreenCaptureAccess() } {
        return Err(PluginError::invalid(
            "macOS does not let this terminal film windows; allow it in System Settings › Privacy & Security › Screen Recording",
        ));
    }
    Ok(())
}

/// The frontmost window of an app.
pub fn take(pid: i32) -> Result<Picture> {
    let create =
        CREATE_IMAGE.ok_or_else(|| PluginError::invalid("this macOS has no way to film windows that EveryTest knows"))?;
    let window = ax::window_numbers(pid).into_iter().next().and_then(|window| u32::try_from(window).ok());
    let window = window.ok_or_else(|| PluginError::invalid("the app has no window"))?;
    // SAFETY: the image is released once its data was copied, and the copy belongs to `data`.
    let (width, height, line, data) = unsafe {
        let image = create(WHOLE, THIS_WINDOW, window, PLAIN);
        if image.is_null() {
            return Err(PluginError::invalid("the window has no picture"));
        }
        let size = (CGImageGetWidth(image), CGImageGetHeight(image), CGImageGetBytesPerRow(image));
        let data = CGDataProviderCopyData(CGImageGetDataProvider(image));
        CGImageRelease(image);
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
