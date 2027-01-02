//! Keeps an app behind the one that somebody works in. Many apps come to the front as they start, and macOS lets them.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use crate::ax;

/// How soon after its first window an app has started.
const STARTS_WITHIN: Duration = Duration::from_secs(2);
/// How long to wait before looking again, while it starts and then.
const PAUSE: Duration = Duration::from_millis(2);
const LATER_PAUSE: Duration = Duration::from_millis(10);
/// How long the system may take to do what it was asked.
const ANSWERS_WITHIN: Duration = Duration::from_millis(60);
/// What is in front for less than this may be another app that is tested, on its way back.
const STAYS_FOR: Duration = Duration::from_millis(200);
const ONLY_ITS_FRONT_WINDOW: u32 = 1;

/// How the system calls an app.
type Serial = [u32; 2];

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn GetFrontProcess(process: *mut Serial) -> i16;
    fn GetProcessForPID(pid: i32, process: *mut Serial) -> i32;
    fn SetFrontProcessWithOptions(process: *const Serial, options: u32) -> i32;
    fn IsProcessVisible(process: *const Serial) -> u8;
    fn ShowHideProcess(process: *const Serial, is_visible: u8) -> i16;
}

fn in_front() -> Option<Serial> {
    let mut serial = Serial::default();
    // SAFETY: writes one serial number.
    (unsafe { GetFrontProcess(&raw mut serial) } == 0).then_some(serial)
}

fn serial_of(pid: i32) -> Option<Serial> {
    let mut serial = Serial::default();
    // SAFETY: writes one serial number.
    (unsafe { GetProcessForPID(pid, &raw mut serial) } == 0).then_some(serial)
}

/// What somebody works in.
pub struct Before {
    app: Option<Serial>,
    last: Option<Serial>,
    since: Instant,
    has_stayed: bool,
}

impl Before {
    pub fn now() -> Self {
        let app = in_front();
        Self { app, last: app, since: Instant::now(), has_stayed: false }
    }

    fn saw(&mut self, app: Option<Serial>, at: Instant) {
        if app != self.last {
            (self.last, self.since) = (app, at);
        }
        let stays = at.duration_since(self.since) >= STAYS_FOR;
        if stays || !self.has_stayed {
            self.app = app;
        }
        self.has_stayed |= stays;
    }

    /// Keeps an app behind this one for as long as what this answers is there: a hidden one always, another one while it starts.
    ///
    /// One that shows itself is hidden again, unless it has a web page: in a window that nobody can see, WebKit draws nothing and
    /// animates nothing, so that what waits for that never comes.
    pub fn stays_in_front_of(self, pid: i32, is_hidden: bool) -> Keeper {
        let (keeper, told) = channel();
        thread::spawn(move || self.keep(pid, is_hidden, &told));
        Keeper { told: keeper, has_told_of_page: AtomicBool::new(false) }
    }

    fn keep(mut self, pid: i32, is_hidden: bool, told: &Receiver<Told>) {
        let (mut pause, mut end) = (PAUSE, None);
        let (mut before, mut asked) = ((false, false), Instant::now());
        let (mut shows_itself, mut has_page) = (false, false);
        loop {
            match told.recv_timeout(pause) {
                Ok(Told::HasWindow) => end = Some(Instant::now() + STARTS_WITHIN),
                Ok(Told::HasPage) => {
                    has_page = true;
                    if let Some(app) = serial_of(pid).filter(|_| shows_itself) {
                        // SAFETY: reads one serial number.
                        unsafe { ShowHideProcess(&raw const app, 1) };
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            let now = Instant::now();
            if end.is_some_and(|end| now >= end) {
                if !is_hidden {
                    return;
                }
                pause = LATER_PAUSE;
            }
            let Some(app) = serial_of(pid) else { continue };
            let front = in_front();
            let is_in_front = front == Some(app);
            if !is_in_front {
                self.saw(front, now);
            }
            // SAFETY: reads one serial number.
            let may_be_seen = is_hidden && !has_page && unsafe { IsProcessVisible(&raw const app) } != 0;
            // Asking for the windows takes longer.
            let is_seen = may_be_seen && ax::is_on_screen(pid);
            shows_itself |= is_in_front || is_seen;
            let is = (is_in_front, is_seen);
            if is != (false, false) && (is != before || now.duration_since(asked) >= ANSWERS_WITHIN) {
                asked = now;
                // SAFETY: each reads one serial number.
                unsafe {
                    if let Some(front) = self.app.filter(|_| is_in_front) {
                        SetFrontProcessWithOptions(&raw const front, ONLY_ITS_FRONT_WINDOW);
                    }
                    if is_hidden && !has_page {
                        ShowHideProcess(&raw const app, 0);
                    }
                }
            }
            before = is;
        }
    }
}

enum Told {
    HasWindow,
    HasPage,
}

pub struct Keeper {
    told: Sender<Told>,
    has_told_of_page: AtomicBool,
}

impl Keeper {
    pub fn has_a_window(&self) {
        // It only ends before this does when nothing is left to do.
        let _ = self.told.send(Told::HasWindow);
    }

    pub fn has_a_page(&self) {
        if !self.has_told_of_page.swap(true, Ordering::Relaxed) {
            let _ = self.told.send(Told::HasPage);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_tested_app_is_not_what_somebody_works_in() {
        let (editor, mail, tested) = (Some([0, 1]), Some([0, 2]), Some([0, 3]));
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);

        let mut before = Before { app: tested, last: tested, since: start, has_stayed: false };
        before.saw(editor, after(30));
        assert_eq!(before.app, editor);
        before.saw(editor, after(300));
        before.saw(tested, after(400));
        before.saw(tested, after(450));
        assert_eq!(before.app, editor);
        before.saw(mail, after(460));
        before.saw(mail, after(700));
        assert_eq!(before.app, mail);
    }
}
