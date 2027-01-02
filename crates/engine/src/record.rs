//! Keeps what happens in a run on disk, to be looked at later.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc::{Receiver, RecvError, Sender, channel},
    },
    thread::{self, Thread},
    time::Duration,
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_protocol::event::{EVENTS, PICTURES, RUNS, SOURCE, SOURCES};
use tokio::sync::oneshot;

use crate::event::{Event, Known, Run, Shown};

/// What all runs of a project may take. The oldest go first.
const MOST: u64 = 256 << 20;
/// What the pictures of one run may take. Those of tests that passed go first.
const MOST_PICTURES: u64 = MOST / 2;
/// What pictures may take in memory while the disk is slower than the run. More of them are left out.
const MOST_WAITING: usize = 64 << 20;
/// How long what happens is collected before it is written. To wake the thread for each step would take the tests longer
/// than the step is worth.
const COLLECTS: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 2 });

enum Note {
    /// What there is to say about the run. Nothing is in the record before that.
    About(Box<Run>),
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
    /// Keeps a run of the project in `root`. `begun` hears which folder it is in, as soon as it can be read there.
    pub fn begin(root: PathBuf, run: &Known, begun: impl FnOnce(&Path) + Send + 'static) -> Self {
        let folder = root.join(RUNS).join(format!("{:013}-{}", run.started, run.id));
        let (notes, inbox) = channel();
        let waiting = Arc::new(AtomicUsize::new(0));
        let written = Arc::clone(&waiting);
        let writer = thread::spawn(move || {
            // Nobody is told when the disk is full, or the project cannot be written to: the tests matter more.
            let _ = write(&root, folder, &inbox, &written, begun);
        });
        Self { notes, writer: writer.thread().clone(), waiting }
    }

    /// Takes what there is to say about the run, which may come after the first tests.
    pub fn is_about(&self) -> impl FnOnce(Run) + Send + use<> {
        let (notes, writer) = (self.notes.clone(), self.writer.clone());
        move |run| {
            let _ = notes.send(Note::About(Box::new(run)));
            writer.unpark();
        }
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
    folder: PathBuf,
    inbox: &Receiver<Note>,
    waiting: &AtomicUsize,
    begun: impl FnOnce(&Path),
) -> io::Result<()> {
    let runs = root.join(RUNS);
    fs::create_dir_all(folder.join(PICTURES))?;
    let ignored = runs.join(".gitignore");
    if !ignored.exists() {
        fs::write(ignored, "*\n")?;
    }
    thread::spawn(move || make_room(&runs, MOST));
    // Windows locks no file that is open for nothing but appending.
    let events = File::options().create(true).read(true).append(true).open(folder.join(EVENTS))?;
    events.lock()?;
    let mut writer = Writer {
        root: root.to_owned(),
        folder,
        events: BufWriter::new(events),
        early: Some(Vec::new()),
        is_locked: true,
        is_empty: true,
        sources: HashSet::new(),
        pictures: HashMap::new(),
        count: 0,
        size: 0,
        passed: VecDeque::new(),
    };
    writer.listen(inbox, waiting, begun)
}

struct Writer {
    root: PathBuf,
    folder: PathBuf,
    events: BufWriter<File>,
    /// What happened before there was something to say about the run, which comes first.
    early: Option<Vec<u8>>,
    is_locked: bool,
    /// Whether nothing ran, and nothing went wrong.
    is_empty: bool,
    /// The files that were seen. Those of the project are kept as they are now.
    sources: HashSet<OsString>,
    /// The pictures of each test, and their size.
    pictures: HashMap<String, (Vec<PathBuf>, u64)>,
    /// How many pictures there were so far.
    count: usize,
    size: u64,
    /// Tests that passed and still have their pictures.
    passed: VecDeque<String>,
}

impl Writer {
    fn listen(&mut self, inbox: &Receiver<Note>, waiting: &AtomicUsize, begun: impl FnOnce(&Path)) -> io::Result<()> {
        let mut is_busy = false;
        let mut begun = Some(begun);
        let mut asked = Vec::new();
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
                Note::About(run) => {
                    let early = self.early.take().unwrap_or_default();
                    self.write(&Event::Run(*run))?;
                    self.events.write_all(&early)?;
                    if let Some(begun) = begun.take() {
                        begun(&self.folder);
                    }
                    asked.drain(..).try_for_each(|told| self.settle(told))?;
                }
                Note::Happened(event) => {
                    let size = size_in_memory(&event);
                    self.take_in(*event)?;
                    waiting.fetch_sub(size, Ordering::Relaxed);
                }
                Note::Settle(told) if self.early.is_some() => asked.push(told),
                Note::Settle(told) => self.settle(told)?,
            }
        }
    }

    fn settle(&mut self, told: oneshot::Sender<()>) -> io::Result<()> {
        self.events.flush()?;
        if self.is_empty {
            fs::remove_dir_all(&self.folder)?;
        }
        if self.is_locked {
            // It can be read from now on, and is not removed as long as a test waits.
            self.events.get_ref().unlock()?;
            self.events.get_ref().lock_shared()?;
            self.is_locked = false;
        }
        let _ = told.send(());
        if let Some(runs) = self.folder.parent() {
            let _ = make_room(runs, MOST);
        }
        Ok(())
    }

    fn take_in(&mut self, mut event: Event) -> io::Result<()> {
        if !self.is_locked {
            // A kept test is carried on with.
            self.events.get_ref().unlock()?;
            self.events.get_ref().lock()?;
            self.is_locked = true;
        }
        match &mut event {
            Event::Found { tests } => {
                self.sources.clear();
                tests.iter().for_each(|test| self.keep_source(&test.file));
            }
            Event::Began { carries_on, .. } => {
                self.is_empty = false;
                if *carries_on {
                    for file in std::mem::take(&mut self.sources) {
                        self.keep_source(Path::new(&file));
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
        fn line(mut to: impl Write, event: &Event) -> io::Result<()> {
            serde_json::to_writer(&mut to, event)?;
            to.write_all(b"\n")
        }
        match &mut self.early {
            Some(early) => line(early, event),
            None => line(&mut self.events, event),
        }
    }

    /// Copies a file of the project as it is now. One that cannot be read is missing, and nothing else.
    fn keep_source(&mut self, file: &Path) {
        // Each step names its file, so this has to be quick.
        if self.sources.contains(file.as_os_str()) {
            return;
        }
        self.sources.insert(file.into());
        if !file.components().all(|part| matches!(part, Component::Normal(name) if name != "node_modules")) {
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

/// Removes the oldest runs until the rest takes no more than `most`. The last one stays.
fn make_room(runs: &Path, most: u64) -> io::Result<()> {
    // Whatever else is there belongs to someone else.
    let is_run = |path: &PathBuf| {
        let name = path.file_name().and_then(|name| name.to_str()).and_then(|name| name.split_once('-'));
        path.is_dir()
            && name.is_some_and(|(started, _)| started.len() == 13 && started.bytes().all(|digit| digit.is_ascii_digit()))
    };
    let mut folders: Vec<_> = fs::read_dir(runs)?.flatten().map(|entry| entry.path()).filter(is_run).collect();
    folders.sort();
    let mut taken = 0;
    for folder in folders.iter().rev() {
        let is_last = taken == 0;
        taken += size_of(folder)?;
        if taken <= most || is_last {
            continue;
        }
        let events = folder.join(EVENTS);
        if File::open(&events).is_ok_and(|events| events.try_lock().is_err()) {
            // Someone still writes it, or may go on with it.
            continue;
        }
        // Without these it is no run any more, even if we are stopped before the rest is gone.
        let _ = fs::remove_file(events);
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

    fn known() -> Known {
        let mut known = Known::default();
        (known.id, known.started) = ("ab".into(), 7);
        known
    }

    async fn record(root: &Path, events: &[&str]) -> (Record, PathBuf) {
        let record = Record::begin(root.to_owned(), &known(), |_| {});
        record.is_about()(Run::default());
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
    async fn begins_before_all_is_known_about_the_run() {
        let root = project("early");
        let record = Record::begin(root.clone(), &known(), |_| {});
        record.add(event(FOUND));
        record.add(event(BEGAN));
        let folder = root.join(RUNS).join("0000000000007-ab");
        let is_copied = async {
            while !fs::read_to_string(folder.join(SOURCES).join("tests/a.spec.ts.txt")).is_ok_and(|text| text == "test('a')") {
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), is_copied).await.unwrap();
        assert_eq!(fs::read_to_string(folder.join(EVENTS)).unwrap(), "");
        let mut settled = record.settle();
        assert!(tokio::time::timeout(COLLECTS * 2, &mut settled).await.is_err());
        record.is_about()(Run { message: Some("First".into()), ..Run::default() });
        settled.await.unwrap();
        let events = fs::read_to_string(folder.join(EVENTS)).unwrap();
        let events: Vec<serde_json::Value> = events.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(events.iter().map(|one| &one["event"]).collect::<Vec<_>>(), ["run", "found", "began"]);
        assert_eq!(events[0]["message"], "First");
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
        let (go_on, waits) = channel();
        let record = Record::begin(root.clone(), &known(), move |_| waits.recv().unwrap());
        record.is_about()(Run::default());
        let picture = "A".repeat(MOST_WAITING / 2);
        let screen = format!(r#"{{"event":"screen","test":"t","at":1,"shows":{{"picture":"{picture}"}}}}"#);
        record.add(event(BEGAN));
        (0..3).for_each(|_| record.add(event(&screen)));
        record.add(event(BEGAN));
        // Nothing is written before this.
        go_on.send(()).unwrap();
        let _ = record.settle().await;
        record.add(event(&screen));
        let _ = record.settle().await;
        let folder = root.join(RUNS).join("0000000000007-ab");
        let events = fs::read_to_string(folder.join(EVENTS)).unwrap();
        assert_eq!(events.matches(r#""event":"began""#).count(), 2);
        assert_eq!(events.matches(r#""event":"screen""#).count(), 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn is_locked_while_it_goes_on() {
        let root = project("lock");
        let (record, folder) = record(&root, &[BEGAN]).await;
        let events = File::open(folder.join(EVENTS)).unwrap();
        events.try_lock_shared().unwrap();
        events.unlock().unwrap();
        record.add(event(BEGAN));
        let is_locked = async {
            while events.try_lock_shared().is_ok() {
                events.unlock().unwrap();
                tokio::task::yield_now().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), is_locked).await.unwrap();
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
    fn removes_the_oldest_runs() {
        let runs = project("room").join(RUNS);
        let names = ["0000000000001-a", "0000000000002-b", "0000000000003-c", "mine"];
        for name in names {
            fs::create_dir_all(runs.join(name)).unwrap();
            fs::write(runs.join(name).join(EVENTS), [0; 10]).unwrap();
        }
        let left = || names.map(|name| runs.join(name).exists());
        let waiting = File::open(runs.join(names[0]).join(EVENTS)).unwrap();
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
