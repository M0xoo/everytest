//! When to read a database again, so that an app that writes to it is seldom in the way of it.
//!
//! A read locks the file for a moment, and an app that writes in that moment and does not wait fails. So the file is
//! only read when it may have changed, which its size and time tell without a lock. An app that writes again and again
//! is read right after a write, as the next one is furthest away then.

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use tokio::time::{Instant, sleep};

/// How long to wait before looking at the files again.
const LOOKS: Duration = Duration::from_millis(1);
/// How long to wait at least before reading again, and always for what is only in memory.
const PAUSE: Duration = Duration::from_millis(15);
/// Two writes in a row can leave the same time, so it is read again when the last read was sooner than this after a change.
/// Not a round number, as the pauses of apps often are: it would be read just when such an app writes again.
const AGAIN: Duration = Duration::from_millis(37);
/// It is never left unread for longer: what a statement answers can also depend on the time of day.
const SELDOM: Duration = Duration::from_millis(500);
/// After a read it is left alone for so many times as long as that took, so big tables are read less often.
const RESTS: u32 = 20;
/// When nothing changed for so long, no write is going on. A journal that is still there is kept by the app, or was left.
const QUIET: Duration = Duration::from_millis(43);
/// The same when there is no journal: an app that writes again and again has begun the next write by then.
const SETTLED: Duration = Duration::from_millis(12);
/// How long to wait at most for an app that never stops writing.
const HOLDS_OFF: Duration = Duration::from_millis(250);

type Stamp = Option<(u64, Option<SystemTime>)>;

pub struct Watch {
    /// None if it is all in memory.
    files: Vec<PathBuf>,
    seen: Vec<[Stamp; 3]>,
    changed: Instant,
    next: Instant,
    /// When the last read began.
    read: Option<Instant>,
}

fn stamp(path: &Path, end: &str) -> Stamp {
    let mut path = OsString::from(path);
    path.push(end);
    fs::metadata(path).ok().map(|about| (about.len(), about.modified().ok()))
}

impl Watch {
    pub fn new(files: Vec<PathBuf>) -> Self {
        let now = Instant::now();
        Self { files, seen: Vec::new(), changed: now, next: now, read: None }
    }

    /// Waits until it is worth a read, but not after `end`.
    pub async fn until_due(&mut self, end: Instant) {
        let mut due = None;
        let rested = self.read.map(|read| Instant::now() + (read.elapsed() * RESTS).clamp(PAUSE, SELDOM));
        loop {
            let seen: Vec<_> = self.files.iter().map(|file| ["", "-wal", "-journal"].map(|end| stamp(file, end))).collect();
            let now = Instant::now();
            let has_changed = seen != self.seen;
            if has_changed {
                (self.seen, self.changed, self.next) = (seen, now, now);
            }
            if now >= end {
                break;
            }
            if now >= self.next && rested.is_none_or(|rested| now >= rested) {
                let is_written = self.seen.iter().any(|[_, _, journal]| journal.is_some_and(|(size, _)| size > 0));
                let is_after_a_write = has_changed && !is_written;
                let quiet = if is_written { QUIET } else { SETTLED };
                if is_after_a_write || now - self.changed >= quiet || now - *due.get_or_insert(now) >= HOLDS_OFF {
                    break;
                }
            }
            let pause = if self.files.is_empty() { PAUSE } else { LOOKS };
            sleep(pause.min(end - now)).await;
        }
        let now = Instant::now();
        let pause = match now - self.changed {
            _ if self.files.is_empty() => PAUSE,
            since if since < AGAIN => AGAIN,
            _ => SELDOM,
        };
        (self.read, self.next) = (Some(now), now + pause);
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{File, OpenOptions};

    use super::*;

    fn file(name: &str) -> PathBuf {
        let file = std::env::temp_dir().join(format!("everytest-{name}-{}.db", std::process::id()));
        fs::write(&file, "a").unwrap();
        file
    }

    async fn reads(watch: &mut Watch, time: Duration) -> usize {
        let end = Instant::now() + time;
        let mut count = 0;
        while Instant::now() < end {
            watch.until_due(end).await;
            count += 1;
        }
        count
    }

    #[tokio::test]
    async fn a_file_nobody_writes_to_is_seldom_read() {
        let file = file("still");
        let count = reads(&mut Watch::new(vec![file.clone()]), Duration::from_secs(1)).await;
        fs::remove_file(file).unwrap();
        // At 0, 37 and 537 ms, and at the end.
        assert!((2..=5).contains(&count), "{count} reads");
    }

    #[tokio::test]
    async fn an_app_that_writes_every_100_ms_is_not_read_when_it_writes_again() {
        let file = file("regular");
        // As it is after a write with `journal_mode=persist`.
        let journal = file.with_extension("db-journal");
        fs::write(&journal, "page").unwrap();
        let mut watch = Watch::new(vec![file.clone()]);
        let begin = Instant::now();
        while begin.elapsed() < Duration::from_millis(150) {
            watch.until_due(begin + Duration::from_millis(150)).await;
            let at = begin.elapsed();
            assert!(!(Duration::from_millis(85)..Duration::from_millis(115)).contains(&at), "read after {at:?}");
        }
        fs::remove_file(journal).unwrap();
        fs::remove_file(file).unwrap();
    }

    #[tokio::test]
    async fn a_write_that_leaves_the_same_size_and_time_is_not_missed() {
        let file = file("same");
        let mut watch = Watch::new(vec![file.clone()]);
        let end = Instant::now() + Duration::from_secs(60);
        let time = fs::metadata(&file).unwrap().modified().unwrap();
        watch.until_due(end).await;
        fs::write(&file, "b").unwrap();
        OpenOptions::new().write(true).open(&file).unwrap().set_modified(time).unwrap();
        watch.until_due(end).await;
        fs::remove_file(file).unwrap();
        assert!(Instant::now() < end);
    }

    #[tokio::test]
    async fn it_waits_for_a_journal_but_not_for_ever() {
        let file = file("journal");
        let journal = file.with_extension("db-journal");
        let mut growing = File::create(&journal).unwrap();
        let writes = tokio::spawn(async move {
            loop {
                std::io::Write::write_all(&mut growing, b"page").unwrap();
                sleep(Duration::from_millis(5)).await;
            }
        });
        sleep(PAUSE).await;
        let begin = Instant::now();
        let mut watch = Watch::new(vec![file.clone()]);
        watch.until_due(begin + Duration::from_secs(60)).await;
        let waited = begin.elapsed();
        writes.abort();
        fs::remove_file(journal).unwrap();
        fs::remove_file(file).unwrap();
        assert!(waited >= QUIET && waited < Duration::from_secs(30), "{waited:?}");
    }
}
