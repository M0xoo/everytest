//! A process that is told to end writes first what it knows of its run.

use std::{
    sync::{Mutex, Once},
    time::Duration,
};

use tokio::time::timeout;

use crate::output::Console;

/// Nobody who presses Ctrl-C waits for a slow disk.
const PATIENCE: Duration = Duration::from_secs(1);

static LAST: Mutex<Option<Console>> = Mutex::new(None);

/// From now on a signal that ends this process does so when the record of the run in `console` is written.
pub fn write_first(console: Console) {
    static WATCHED: Once = Once::new();
    *LAST.lock().unwrap() = Some(console);
    WATCHED.call_once(watch);
}

async fn settle() {
    let last = LAST.lock().unwrap().clone();
    if let Some(console) = last {
        let _ = timeout(PATIENCE, console.settle()).await;
    }
}

#[cfg(unix)]
fn watch() {
    use tokio::signal::unix::{SignalKind, signal};

    for number in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        // As with `nohup`, or for what a script runs with `&`.
        if is_ignored(number) {
            continue;
        }
        let Ok(mut told) = signal(SignalKind::from_raw(number)) else { continue };
        tokio::spawn(async move {
            told.recv().await;
            settle().await;
            // SAFETY: gives the signal back what it does by itself, which is to end this process.
            unsafe {
                libc::signal(number, libc::SIG_DFL);
                libc::raise(number);
            }
        });
    }
}

#[cfg(unix)]
fn is_ignored(number: i32) -> bool {
    let mut action = std::mem::MaybeUninit::<libc::sigaction>::zeroed();
    // SAFETY: only asks what the signal does, and writes that into a place of the right size. All zeros are valid there.
    unsafe {
        libc::sigaction(number, std::ptr::null(), action.as_mut_ptr());
        action.assume_init().sa_sigaction == libc::SIG_IGN
    }
}

#[cfg(windows)]
fn watch() {
    use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close};

    /// What a program ends with that does not listen for these, `STATUS_CONTROL_C_EXIT`.
    const ENDED: i32 = 0xC000_013A_u32.cast_signed();

    let (Ok(mut pressed), Ok(mut broken), Ok(mut closed)) = (ctrl_c(), ctrl_break(), ctrl_close()) else { return };
    tokio::spawn(async move {
        tokio::select! {
            _ = pressed.recv() => {}
            _ = broken.recv() => {}
            _ = closed.recv() => {}
        }
        settle().await;
        std::process::exit(ENDED)
    });
}
