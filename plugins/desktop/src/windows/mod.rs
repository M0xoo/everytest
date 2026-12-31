//! Apps on Windows, used through UI Automation and messages to their own windows.

pub mod app;
mod hidden;
mod keys;
mod picture;
mod process;
mod uia;
mod window;

use std::{io, process::abort};

use windows::Win32::{
    Media::timeBeginPeriod,
    System::{
        Com::CoIncrementMTAUsage,
        Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode},
        Threading::{GetCurrentProcess, TerminateProcess},
    },
    UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
};

/// Has to run before anything else does.
pub fn get_ready() -> io::Result<()> {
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

/// Ends this process at once. At its usual end UI Automation sometimes goes round in circles while it cleans up, for ever.
pub fn leave(served: io::Result<()>) -> ! {
    if let Err(error) = &served {
        eprintln!("Error: {error}");
    }
    // SAFETY: only ends this process.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), served.is_err().into()) };
    abort()
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        ffi::c_void,
        process::Command,
        sync::atomic::{AtomicBool, Ordering},
        thread,
        time::Duration,
    };

    use super::leave;

    const LEAVES: &str = "EVERYTEST_TEST_LEAVES";
    static NEVER_ENDS: AtomicBool = AtomicBool::new(false);

    /// Windows calls what is listed here when a process ends, as it does with the cleanup of its libraries.
    #[used]
    #[unsafe(link_section = ".CRT$XLC")]
    static CLEANUP: extern "system" fn(*mut c_void, u32, *mut c_void) = clean_up;

    extern "system" fn clean_up(_: *mut c_void, reason: u32, _: *mut c_void) {
        const PROCESS_ENDS: u32 = 0;
        while reason == PROCESS_ENDS && NEVER_ENDS.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_secs(1));
        }
    }

    #[test]
    fn ends_although_a_library_never_finishes_its_cleanup() {
        if env::var_os(LEAVES).is_some() {
            NEVER_ENDS.store(true, Ordering::Relaxed);
            leave(Ok(()));
        }
        let name = "windows::tests::ends_although_a_library_never_finishes_its_cleanup";
        let mut left = Command::new(env::current_exe().unwrap()).args(["--exact", name]).env(LEAVES, "1").spawn().unwrap();
        let ended = (0..100).find_map(|_| {
            thread::sleep(Duration::from_millis(100));
            left.try_wait().unwrap()
        });
        let _ = left.kill();
        assert_eq!(ended.and_then(|status| status.code()), Some(0));
    }
}
