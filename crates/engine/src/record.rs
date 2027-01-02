//! Keeps what happens in a run on disk, to be looked at later.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, RecvError, Sender, channel},
    },
    thread::{self, Thread},
    time::{Duration, SystemTime},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_protocol::event::{EVENTS, LOCK, PICTURES, RUNS, SOURCE, SOURCES};
use tokio::sync::oneshot;

use crate::event::{Event, Run, Shown};

/// What all runs of a project may take. The oldest go first.
const MOST: u64 = 256 << 20;
/// How long it is enough to have looked for room, for runs without pictures, which take little.
const LOOKS_AGAIN: Duration = Duration::from_secs(60);
/// What the pictures of one run may take. Those of tests that passed go first.
const MOST_PICTURES: u64 = MOST / 2;
/// What pictures may take in memory while the disk is slower than the run. More of them are left out.
const MOST_WAITING: usize = 64 << 20;
/// How the folder of an [`Arrival`] begins.
const ARRIVAL: &str = "arriving-";
/// Nothing takes this long to arrive.
const ABANDONED: Duration = Duration::from_secs(24 * 60 * 60);
/// How long what happens is collected before it is written. To wake the thread for each step would take the tests longer
/// than the step is worth.
const COLLECTS: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 2 });

enum Note {
    Happened(Box<Event>),
    /// Asks to hear when everything before it is written.
    Settle(oneshot::Sender<()>),
}

/// A run that is being kept. A thread of its own writes it.
pub struct Record {
    notes: Sender<Note>,
    writer: Thread,
    /// What the pictures take that are not written yet.
    waiting: Arc<AtomicUsize>,
}

impl Record {
    /// Keeps a run of the project in `root`. What there is to say about the run may still be on its way. `begun` hears which
    /// folder it is in.
    pub fn begin(root: PathBuf, run: Receiver<Run>, begun: impl FnOnce(&Path) + Send + 'static) -> Self {
        let (notes, inbox) = channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let written = Arc::clone(&waiting);
        let writer = thread::spawn(move || {
            // Nobody is told when the disk is full, or the project cannot be written to: the tests matter more.
            let _ = write(&root, &run, &inbox, &written, begun);
        });
        Self { notes, writer: writer.thread().clone(), waiting }
    }

    pub fn add(&self, event: Event) {
        let size = size_in_memory(&event);
        if size > 0 && self.waiting.load(Ordering::Relaxed) + size > MOST_WAITING {
            return;
        }
        self.waiting.fetch_add(size, Ordering::Relaxed);
        let _ = self.notes.send(Note::Happened(Box::new(event)));
    }

    /// Asks for what is still to be written, and answers when that is done.
    pub fn settle(&self) -> oneshot::Receiver<()> {
        let (told, settled) = oneshot::channel();
        let _ = self.notes.send(Note::Settle(told));
        self.writer.unpark();
        settled
    }
}

/// Of the picture in it. All else is small.
fn size_in_memory(event: &Event) -> usize {
    match event {
        Event::Screen { shows: Shown::Picture(picture), .. } => picture.len(),
        _ => 0,
    }
}

fn write(
    root: &Path,
    run: &Receiver<Run>,
    inbox: &Receiver<Note>,
    waiting: &AtomicUsize,
    begun: impl FnOnce(&Path),
) -> io::Result<()> {
    let run = run.recv().map_err(io::Error::other)?;
    let runs = root.join(RUNS);
    let folder = runs.join(format!("{:013}-{}", run.started, run.id));
    fs::create_dir_all(folder.join(PICTURES))?;
    ignore(&runs)?;
    let lock = File::create(folder.join(LOCK))?;
    lock.lock()?;
    let events = File::options().create(true).append(true).open(folder.join(EVENTS))?;
    let mut writer = Writer {
        root: root.to_owned(),
        folder,
        events: BufWriter::new(events),
        lock,
        is_locked: true,
        is_empty: true,
        sources: HashSet::new(),
        pictures: HashMap::new(),
        count: 0,
        size: 0,
        passed: VecDeque::new(),
    };
    writer.write(&Event::Run(run))?;
    begun(&writer.folder);
    writer.listen(inbox, waiting)
}

/// Its time is when room was looked for last.
const IGNORED: &str = ".gitignore";

/// Keeps Git away from the runs in this folder.
fn ignore(runs: &Path) -> io::Result<()> {
    let ignored = runs.join(IGNORED);
    if ignored.exists() { Ok(()) } else { fs::write(ignored, "*\n") }
}

/// Which run a file in the folder of all runs belongs to, by the name of its folder.
pub fn record_of(file: &Path) -> Option<&str> {
    let mut parts = file.components();
    let name = parts.next()?.as_os_str().to_str()?;
    (parts.next().is_some() && is_run(name)).then_some(name)
}

fn is_run(name: &str) -> bool {
    name.split_once('-').is_some_and(|(started, _)| started.len() == 13 && started.bytes().all(|digit| digit.is_ascii_digit()))
}

/// What runs on another machine kept, on its way into the project. Nobody takes it for a run before all of it is here.
pub struct Arrival {
    runs: PathBuf,
    folder: PathBuf,
    name: String,
}

impl Arrival {
    /// `name` is that of no other arrival.
    pub fn begin(directory: &Path, name: &str) -> io::Result<Self> {
        let runs = directory.join(RUNS);
        fs::create_dir_all(&runs)?;
        ignore(&runs)?;
        for entry in fs::read_dir(&runs)?.flatten() {
            let is_arrival = entry.file_name().to_string_lossy().starts_with(ARRIVAL);
            let written = entry.metadata().and_then(|about| about.modified());
            if is_arrival && written.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > ABANDONED)) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        let name = format!("{ARRIVAL}{name}");
        let folder = runs.join(&name);
        fs::create_dir(&folder)?;
        Ok(Self { runs, folder, name })
    }

    /// The folder in that of all runs where its files go, each below the name of its run.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Puts the runs where they can be found. What is there of one already is replaced file by file.
    pub fn finish(self) -> io::Result<()> {
        for run in fs::read_dir(&self.folder)? {
            let run = run?;
            let to = self.runs.join(run.file_name());
            if to.exists() {
                // Last, as it names the others.
                let events = run.path().join(EVENTS);
                let waiting = self.folder.join(EVENTS);
                fs::rename(&events, &waiting)?;
                merge(&run.path(), &to)?;
                fs::rename(waiting, to.join(EVENTS))?;
            } else if run.path().join(EVENTS).is_file() {
                fs::rename(run.path(), to)?;
            }
        }
        make_room(&self.runs, MOST)
    }
}

impl Drop for Arrival {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn merge(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() { merge(&entry.path(), &to)? } else { fs::rename(entry.path(), to)? }
    }
    Ok(())
}

struct Writer {
    root: PathBuf,
    folder: PathBuf,
    events: BufWriter<File>,
    lock: File,
    is_locked: bool,
    /// Whether nothing ran, and nothing went wrong.
    is_empty: bool,
    /// The files that are kept as they are now.
    sources: HashSet<PathBuf>,
    /// The pictures of each test, and their size.
    pictures: HashMap<String, (Vec<PathBuf>, u64)>,
    /// How many pictures there were so far.
    count: usize,
    size: u64,
    /// Tests that passed and still have their pictures.
    passed: VecDeque<String>,
}

impl Writer {
    fn listen(&mut self, inbox: &Receiver<Note>, waiting: &AtomicUsize) -> io::Result<()> {
        let mut is_busy = false;
        loop {
            let note = match inbox.try_recv() {
                Ok(note) => note,
                Err(_) => {
                    // A run that is stopped can still be read up to here.
                    self.events.flush()?;
                    if std::mem::take(&mut is_busy) {
                        thread::park_timeout(COLLECTS);
                        continue;
                    }
                    match inbox.recv() {
                        Ok(note) => note,
                        Err(RecvError) => return Ok(()),
                    }
                }
            };
            is_busy = true;
            match note {
                Note::Happened(event) => {
                    let size = size_in_memory(&event);
                    self.take_in(*event)?;
                    waiting.fetch_sub(size, Ordering::Relaxed);
                }
                Note::Settle(told) => {
                    self.events.flush()?;
                    if self.is_empty {
                        fs::remove_dir_all(&self.folder)?;
                    }
                    if self.is_locked {
                        // It can be read from now on, and is not removed as long as a test waits.
                        self.lock.unlock()?;
                        self.lock.lock_shared()?;
                        self.is_locked = false;
                    }
                    let _ = told.send(());
                    if let Some(runs) = self.folder.parent() {
                        let _ = if self.count > 0 { make_room(runs, MOST) } else { look_for_room(runs) };
                    }
                }
            }
        }
    }

    fn take_in(&mut self, mut event: Event) -> io::Result<()> {
        if !self.is_locked {
            // A kept test is carried on with.
            self.lock.unlock()?;
            self.lock.lock()?;
            self.is_locked = true;
        }
        match &mut event {
            Event::Found { tests } => {
                self.sources.clear();
                tests.iter().for_each(|test| self.keep_source(&test.file));
            }
            Event::Began { carries_on, .. } => {
                if std::mem::take(&mut self.is_empty)
                    && let Some(runs) = self.folder.parent().map(Path::to_owned)
                {
                    // Not sooner: looking at all runs holds up the threads that read the test files.
                    thread::spawn(move || look_for_room(&runs));
                }
                if *carries_on {
                    for file in std::mem::take(&mut self.sources) {
                        self.keep_source(&file);
                    }
                }
            }
            Event::StepBegan { file: Some(file), .. } => self.keep_source(file),
            Event::Screen { test, shows, .. } => {
                if let Shown::Picture(picture) = shows {
                    let Some(name) = self.keep_picture(test, picture)? else { return Ok(()) };
                    *shows = Shown::File(name);
                }
            }
            Event::Ended { test, status, .. } if status == "passed" => self.passed.push_back(test.clone()),
            Event::Finished { problem: Some(_), .. } => self.is_empty = false,
            _ => {}
        }
        self.write(&event)
    }

    fn write(&mut self, event: &Event) -> io::Result<()> {
        serde_json::to_writer(&mut self.events, event)?;
        self.events.write_all(b"\n")
    }

    /// Copies a file of the project as it is now. One that cannot be read is missing, and nothing else.
    fn keep_source(&mut self, file: &Path) {
        let is_ours = file.components().all(|part| matches!(part, Component::Normal(name) if name != "node_modules"));
        if !is_ours || !self.sources.insert(file.to_owned()) {
            return;
        }
        let mut copy = self.folder.join(SOURCES).join(file).into_os_string();
        copy.push(SOURCE);
        let copy = PathBuf::from(copy);
        let folder = copy.parent().map_or(Ok(()), fs::create_dir_all);
        let _ = folder.and_then(|()| fs::copy(self.root.join(file), &copy));
    }

    /// Writes a picture of `test`, and answers with its name.
    fn keep_picture(&mut self, test: &str, picture: &str) -> io::Result<Option<String>> {
        let Ok(bytes) = BASE64_STANDARD.decode(picture) else { return Ok(None) };
        while self.size > MOST_PICTURES {
            let Some(test) = self.passed.pop_front() else { return Ok(None) };
            let Some((files, size)) = self.pictures.remove(&test) else { continue };
            files.iter().try_for_each(fs::remove_file)?;
            self.size -= size;
        }
        self.count += 1;
        let name = format!("{}.{}", self.count, if bytes.starts_with(b"\x89PNG") { "png" } else { "jpg" });
        let file = self.folder.join(PICTURES).join(&name);
        fs::write(&file, &bytes)?;
        let (files, size) = self.pictures.entry(test.to_owned()).or_default();
        files.push(file);
        *size += bytes.len() as u64;
        self.size += bytes.len() as u64;
        Ok(Some(name))
    }
}

/// Makes room, unless someone did a moment ago: to look at every file of every run can take longer than a run of small tests.
fn look_for_room(runs: &Path) -> io::Result<()> {
    let looked = File::options().write(true).open(runs.join(IGNORED))?;
    if looked.metadata()?.modified()?.elapsed().is_ok_and(|ago| ago < LOOKS_AGAIN) {
        return Ok(());
    }
    looked.set_modified(SystemTime::now())?;
    make_room(runs, MOST)
}

/// Removes the oldest runs until the rest takes no more than `most`. The last one stays.
fn make_room(runs: &Path, most: u64) -> io::Result<()> {
    // Whatever else is there belongs to someone else.
    let is_run = |path: &PathBuf| path.is_dir() && path.file_name().and_then(|name| name.to_str()).is_some_and(is_run);
    let mut folders: Vec<_> = fs::read_dir(runs)?.flatten().map(|entry| entry.path()).filter(is_run).collect();
    folders.sort();
    let mut taken = 0;
    for folder in folders.iter().rev() {
        let is_last = taken == 0;
        taken += size_of(folder)?;
        if taken <= most || is_last {
            continue;
        }
        if File::open(folder.join(LOCK)).is_ok_and(|lock| lock.try_lock().is_err()) {
            // Someone still writes it, or may go on with it.
            continue;
        }
        // Without these it is no run any more, even if we are stopped before the rest is gone.
        let _ = fs::remove_file(folder.join(EVENTS));
        fs::remove_dir_all(folder)?;
    }
    Ok(())
}

fn size_of(folder: &Path) -> io::Result<u64> {
    let mut size = 0;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let known = entry.metadata()?;
        size += if known.is_dir() { size_of(&entry.path())? } else { known.len() };
    }
    Ok(size)
}

#[cfg(test)]
mod tests {
    use std::{env::temp_dir, time::Instant};

    use super::*;

    /// A project with one file, in an empty folder.
    fn project(name: &str) -> PathBuf {
        let root = temp_dir().join(format!("everytest-record-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("tests")).unwrap();
        fs::write(root.join("tests/a.spec.ts"), "test('a')").unwrap();
        root
    }

    fn event(json: &str) -> Event {
        serde_json::from_str(json).unwrap()
    }

    async fn record(root: &Path, events: &[&str]) -> (Record, PathBuf) {
        let (told, asked) = channel();
        let record = Record::begin(root.to_owned(), asked, |_| {});
        told.send(Run { id: "ab".into(), started: 7, root: root.to_owned(), ..Run::default() }).unwrap();
        events.iter().for_each(|json| record.add(event(json)));
        let _ = record.settle().await;
        (record, root.join(RUNS).join("0000000000007-ab"))
    }

    const FOUND: &str =
        r#"{"event":"found","tests":[{"id":"t","project":"","file":"tests/a.spec.ts","line":1,"titles":["a"],"plugins":[]}]}"#;
    const BEGAN: &str = r#"{"event":"began","test":"t","attempt":0,"carries_on":false,"at":0,"worker":0}"#;

    #[tokio::test]
    async fn keeps_pictures_and_sources_beside_the_events() {
        let root = project("pictures");
        let screen = r#"{"event":"screen","test":"t","at":1,"shows":{"picture":"iVBORw=="}}"#;
        let (record, folder) = record(&root, &[FOUND, BEGAN, screen]).await;
        let events = fs::read_to_string(folder.join(EVENTS)).unwrap();
        let last: serde_json::Value = serde_json::from_str(events.lines().last().unwrap()).unwrap();
        assert_eq!(last["shows"]["file"], "1.png");
        assert_eq!(fs::read(folder.join(PICTURES).join("1.png")).unwrap(), b"\x89PNG");
        assert_eq!(fs::read_to_string(folder.join(SOURCES).join("tests/a.spec.ts.txt")).unwrap(), "test('a')");

        fs::write(root.join("tests/a.spec.ts"), "test('b')").unwrap();
        record.add(event(&BEGAN.replace("false", "true")));
        let _ = record.settle().await;
        assert_eq!(fs::read_to_string(folder.join(SOURCES).join("tests/a.spec.ts.txt")).unwrap(), "test('b')");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn writes_soon_what_happens_and_at_once_when_the_run_ends() {
        let root = project("soon");
        let (record, folder) = record(&root, &[BEGAN]).await;
        let lines = || fs::read_to_string(folder.join(EVENTS)).unwrap().lines().count();
        for count in 3..6 {
            record.add(event(BEGAN));
            let end = Instant::now() + Duration::from_secs(10);
            while lines() < count {
                assert!(Instant::now() < end, "{} of {count} lines are written", lines());
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        }
        let mut waits = Vec::new();
        for _ in 0..21 {
            // By then it collects.
            tokio::time::sleep(COLLECTS / 4).await;
            record.add(event(BEGAN));
            let began = Instant::now();
            let _ = record.settle().await;
            waits.push(began.elapsed());
        }
        waits.sort();
        assert!(waits[10] < COLLECTS / 2, "{waits:?}");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn leaves_out_pictures_that_a_slow_disk_cannot_take() {
        let root = project("slow");
        let (told, asked) = channel();
        let record = Record::begin(root.clone(), asked, |_| {});
        let picture = "A".repeat(MOST_WAITING / 2);
        let screen = format!(r#"{{"event":"screen","test":"t","at":1,"shows":{{"picture":"{picture}"}}}}"#);
        record.add(event(BEGAN));
        (0..3).for_each(|_| record.add(event(&screen)));
        record.add(event(BEGAN));
        // Nothing is written before this.
        told.send(Run { id: "ab".into(), started: 7, root: root.clone(), ..Run::default() }).unwrap();
        let _ = record.settle().await;
        record.add(event(&screen));
        let _ = record.settle().await;
        let folder = root.join(RUNS).join("0000000000007-ab");
        let events = fs::read_to_string(folder.join(EVENTS)).unwrap();
        assert_eq!(events.matches(r#""event":"began""#).count(), 2);
        assert_eq!(events.matches(r#""event":"screen""#).count(), 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn takes_in_runs_from_elsewhere() {
        let runs = project("arrival").join(RUNS);
        let name = "0000000000007-ab";
        let arrive = |files: &[(&str, &str)]| {
            let arrival = Arrival::begin(runs.ancestors().nth(2).unwrap(), "x").unwrap();
            for (file, text) in files {
                let file = runs.join(arrival.name()).join(name).join(file);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, text).unwrap();
            }
            arrival
        };
        let read = |file: &str| fs::read_to_string(runs.join(name).join(file)).ok();
        drop(arrive(&[(EVENTS, "half")]));
        assert_eq!(read(EVENTS), None);
        arrive(&[("pictures/1.png", "no events")]).finish().unwrap();
        assert!(!runs.join(name).exists());
        arrive(&[(EVENTS, "one"), ("pictures/1.png", "first")]).finish().unwrap();
        arrive(&[(EVENTS, "one two"), ("pictures/2.png", "second"), ("sources/a.ts.txt", "a")]).finish().unwrap();
        assert_eq!(read(EVENTS).as_deref(), Some("one two"));
        assert_eq!(read("pictures/1.png").as_deref(), Some("first"));
        assert_eq!(read("pictures/2.png").as_deref(), Some("second"));
        assert_eq!(read("sources/a.ts.txt").as_deref(), Some("a"));
        assert_eq!(fs::read_to_string(runs.join(".gitignore")).unwrap(), "*\n");
        assert_eq!(fs::read_dir(&runs).unwrap().count(), 2);
        fs::remove_dir_all(runs.ancestors().nth(2).unwrap()).unwrap();
    }

    #[tokio::test]
    async fn is_locked_while_it_goes_on() {
        let root = project("lock");
        let (record, folder) = record(&root, &[BEGAN]).await;
        let lock = File::open(folder.join(LOCK)).unwrap();
        lock.try_lock_shared().unwrap();
        lock.unlock().unwrap();
        record.add(event(BEGAN));
        let is_locked = async {
            while lock.try_lock_shared().is_ok() {
                lock.unlock().unwrap();
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), is_locked).await.unwrap();
        fs::read_to_string(folder.join(EVENTS)).unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn keeps_nothing_of_a_run_without_tests() {
        let root = project("nothing");
        let (_, folder) = record(&root, &[r#"{"event":"finished","passed":true,"duration":1,"problem":null}"#]).await;
        assert!(!folder.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn looks_for_room_once_in_a_while() {
        let runs = project("looks").join(RUNS);
        let names = ["0000000000001-a", "0000000000002-b"];
        let keep = || {
            for name in names {
                fs::create_dir_all(runs.join(name)).unwrap();
                File::create(runs.join(name).join(EVENTS)).unwrap().set_len(MOST / 2 + 1).unwrap();
            }
        };
        let left = || names.map(|name| runs.join(name).exists());
        keep();
        ignore(&runs).unwrap();
        look_for_room(&runs).unwrap();
        assert_eq!(left(), [true; 2]);
        let long_ago = SystemTime::now() - LOOKS_AGAIN;
        File::options().write(true).open(runs.join(IGNORED)).unwrap().set_modified(long_ago).unwrap();
        look_for_room(&runs).unwrap();
        assert_eq!(left(), [false, true]);
        keep();
        look_for_room(&runs).unwrap();
        assert_eq!(left(), [true; 2]);
        fs::remove_dir_all(runs.parent().unwrap().parent().unwrap()).unwrap();
    }

    #[test]
    fn removes_the_oldest_runs() {
        let runs = project("room").join(RUNS);
        let names = ["0000000000001-a", "0000000000002-b", "0000000000003-c", "mine"];
        for name in names {
            fs::create_dir_all(runs.join(name)).unwrap();
            fs::write(runs.join(name).join(EVENTS), [0; 10]).unwrap();
        }
        let left = || names.map(|name| runs.join(name).exists());
        let waiting = File::create(runs.join(names[0]).join(LOCK)).unwrap();
        waiting.lock_shared().unwrap();
        make_room(&runs, 20).unwrap();
        assert_eq!(left(), [true; 4]);
        // Closing it is not enough while another test starts a program, which has the file too for a moment.
        waiting.unlock().unwrap();
        make_room(&runs, 20).unwrap();
        assert_eq!(left(), [false, true, true, true]);
        make_room(&runs, 5).unwrap();
        assert_eq!(left(), [false, false, true, true]);
        fs::remove_dir_all(runs.parent().unwrap().parent().unwrap()).unwrap();
    }
}
