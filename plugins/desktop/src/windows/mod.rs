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

/// Only for the trial: what we did when.
pub fn note(what: &str) {
    use std::{io::Write, time::UNIX_EPOCH};
    let Some(to) = std::env::var_os("DESKTOP_TRACE") else { return };
    let at = UNIX_EPOCH.elapsed().unwrap_or_default().as_millis();
    let file = std::fs::OpenOptions::new().append(true).create(true).open(to);
    let _ = file.and_then(|mut file| file.write_all(format!("{at} we {} {what}\n", std::process::id()).as_bytes()));
}
