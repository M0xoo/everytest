//! When to read a database again, so that an app that writes to it is seldom in the way of it.
//!
//! A read locks the file for a moment, and an app that writes in that moment and does not wait fails. So the file is
//! only read when it may have changed, which its size and time tell without a lock. An app that writes again and again
//! is read right after a write, as the next one is furthest away then.

use std::{
    ffi::OsString,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use tokio::time::{Instant, sleep};

/// How long to wait before looking at the files again.
const LOOKS: Duration = Duration::from_millis(1);
/// How long to wait at least before reading again, and always for what is only in memory.
const PAUSE: Duration = Duration::from_millis(15);
/// Two writes in a row can leave the same time, so a read right after a change is followed by another, so long after the
/// change. Not a round number, as the pauses of apps often are: it would be read just when such an app writes again.
const AGAIN: Duration = Duration::from_millis(37);
/// It is never left unread for longer: what a statement answers can also depend on the time of day.
const SELDOM: Duration = Duration::from_millis(500);
/// After a read it is left alone for so many times as long as that took, so big tables are read less often.
const RESTS: u32 = 20;
/// When nothing changed for so long, no write is going on. A journal that is still there is kept by the app, or was left.
const QUIET: Duration = Duration::from_millis(43);
/// The same when there is no journal: an app that writes again and again has begun the next write by then. A write that
/// comes later than this leaves another time.
const SETTLED: Duration = Duration::from_millis(12);
/// How long to wait at most for an app that never stops writing.
const HOLDS_OFF: Duration = Duration::from_millis(250);

type Stamp = Option<(u64, Option<SystemTime>)>;

struct Database {
    path: PathBuf,
    seen: [Stamp; 3],
    /// Whether the journal could undo a write, which SQLite tells by its first byte.
    is_hot: bool,
    is_written: bool,
}

pub struct Watch {
    /// None if it is all in memory.
    files: Vec<Database>,
    changed: Instant,
    next: Instant,
    /// When the last read began.
    read: Option<Instant>,
}

fn beside(path: &Path, end: &str) -> PathBuf {
    let mut path = OsString::from(path);
    path.push(end);
    path.into()
}

fn stamp(path: &Path) -> Stamp {
    fs::metadata(path).ok().map(|about| (about.len(), about.modified().ok()))
}

impl Database {
    /// Whether anything changed since the last look.
    fn look(&mut self) -> bool {
        let journal = beside(&self.path, "-journal");
        let seen = [stamp(&self.path), stamp(&beside(&self.path, "-wal")), stamp(&journal)];
        let mut first = [0];
        let has_journal = seen[2].is_some_and(|(size, _)| size > 0);
        let is_hot = has_journal && File::open(journal).and_then(|mut file| file.read(&mut first)).is_ok() && first != [0];
        // An app that keeps its journal blanks that byte when a write is done. It is blank when a write begins, too, but
        // then the database itself has not changed yet.
        self.is_written =
            has_journal && (is_hot || !self.is_hot && seen[0] == self.seen[0] && (seen[2] != self.seen[2] || self.is_written));
        self.is_hot = is_hot;
        std::mem::replace(&mut self.seen, seen) != seen
    }
}

impl Watch {
    pub fn new(files: Vec<PathBuf>) -> Self {
        let now = Instant::now();
        let files = files.into_iter().map(|path| Database { path, seen: [None; 3], is_hot: false, is_written: false });
        Self { files: files.collect(), changed: now, next: now, read: None }
    }

    /// Waits until it is worth a read, but not after `end`.
    pub async fn until_due(&mut self, end: Instant) {
        let mut due = None;
        let rested = self.read.map(|read| Instant::now() + (read.elapsed() * RESTS).clamp(PAUSE, SELDOM));
        loop {
            let now = Instant::now();
            let mut has_changed = false;
            for file in &mut self.files {
                has_changed |= file.look();
            }
            if has_changed {
                (self.changed, self.next) = (now, now);
            }
            if now >= end {
                break;
            }
            if now >= self.next && rested.is_none_or(|rested| now >= rested) {
                let is_written = self.files.iter().any(|file| file.is_written);
                let is_after_a_write = has_changed && !is_written;
                let quiet = if is_written { QUIET } else { SETTLED };
                // Nobody else writes to what is only in memory.
                let is_ours = self.files.is_empty();
                if is_ours || is_after_a_write || now - self.changed >= quiet || now - *due.get_or_insert(now) >= HOLDS_OFF {
                    break;
                }
            }
            let pause = if self.files.is_empty() { PAUSE } else { LOOKS };
            sleep(pause.min(end - now)).await;
        }
        let now = Instant::now();
        let next = match now - self.changed {
            _ if self.files.is_empty() => now + PAUSE,
            since if since < SETTLED => self.changed + AGAIN,
            _ => now + SELDOM,
        };
        (self.read, self.next) = (Some(now), next);
    }
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;

    use tokio::time::timeout;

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
        fs::write(&journal, "\0page").unwrap();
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
    async fn what_is_only_in_memory_is_read_at_once_and_then_with_pauses() {
        let mut watch = Watch::new(Vec::new());
        let end = Instant::now() + Duration::from_secs(60);
        assert!(timeout(Duration::ZERO, watch.until_due(end)).await.is_ok(), "the first read waited");
        let begin = Instant::now();
        watch.until_due(end).await;
        assert!(begin.elapsed() >= PAUSE, "read again after {:?}", begin.elapsed());
    }

    #[tokio::test]
    async fn a_read_that_was_late_does_not_make_the_next_one_late() {
        let file = file("late");
        let mut watch = Watch::new(vec![file.clone()]);
        let end = Instant::now() + Duration::from_secs(60);
        watch.until_due(end).await;
        // The next read has to wait, as the last one was just now.
        fs::write(&file, "ab").unwrap();
        watch.until_due(end).await;
        let begin = Instant::now();
        watch.until_due(begin + Duration::from_millis(200)).await;
        fs::remove_file(file).unwrap();
        assert!(begin.elapsed() >= Duration::from_millis(200), "read again after {:?}", begin.elapsed());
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

    #[test]
    fn a_journal_that_an_app_keeps_tells_when_a_write_is_going_on() {
        let path = file("kept");
        let journal = beside(&path, "-journal");
        let mut database = Database { path: path.clone(), seen: [None; 3], is_hot: false, is_written: false };
        let mut look = |database_says: &str, journal_says: &str| {
            fs::write(&path, database_says).unwrap();
            fs::write(&journal, journal_says).unwrap();
            // Its size tells it too, as two writes in a row can leave the same time.
            OpenOptions::new().write(true).open(&path).unwrap().set_modified(SystemTime::UNIX_EPOCH).unwrap();
            database.look();
            database.is_written
        };
        assert!(!look("a", "\0"));
        assert!(look("a", "\0begins"), "a write begins");
        assert!(look("a", "\0begins"), "and goes on");
        assert!(look("ab", "!begins"), "it reaches the database");
        assert!(!look("ab", "\0begins"), "and is done");
        assert!(!look("abc", "\0a whole write"), "all of it between two looks");
        fs::remove_file(&path).unwrap();
        fs::remove_file(&journal).unwrap();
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
