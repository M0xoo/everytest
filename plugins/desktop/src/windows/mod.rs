//! Apps on Windows, used through UI Automation and messages to their own windows.

pub mod app;
mod hidden;
mod keys;
mod picture;
mod process;
mod uia;
mod window;

use windows::Win32::{
    Media::timeBeginPeriod,
    System::{
        Com::CoIncrementMTAUsage,
        Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode},
    },
    UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
};

/// Has to run before anything else does.
pub fn get_ready() -> std::io::Result<()> {
    hidden::move_there()?;
    // SAFETY: only settings of this process. The first keeps the apartment that all threads share until the end.
    unsafe {
        CoIncrementMTAUsage()?;
        // Places are in pixels of the screen. This fails where a manifest already says so.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Apps inherit this: one that crashes ends at once, and no box about it waits for somebody.
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        // A pause would take 16 milliseconds at least.
        timeBeginPeriod(1);
    }
    Ok(())
}
