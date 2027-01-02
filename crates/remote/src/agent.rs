//! The side of the machine where tests run.
//!
//! It lives as long as its connection. The run itself is in a session, which writes a log; whoever connects next reads on
//! from there.

use std::{
    env, fs,
    fs::File,
    io::{self, BufRead, BufReader as Lines, ErrorKind, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, OnceLock},
    time::{Duration, Instant, SystemTime},
};

use everytest_engine::{Error, Options, Result, cache, made, parts::Line, paths, room_in, session, session::Reply};
use everytest_protocol::connection::PLACE;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::mpsc,
    task::{JoinHandle, spawn_blocking},
    time::{interval, sleep, timeout},
};

use crate::{
    about::About,
    files::{Draft, Pieces, compare, left},
    pack,
    plugin::{apart, is_ours, locate},
    tunnel::{Doors, is_signed},
    wire::{Answer, Entry, GREETING, Hello, Kind, Left, Order, Project, Telling, Tells, receive, send},
};

/// How long a plugin may take to end what it started once the connection is gone.
const FAREWELL: Duration = Duration::from_secs(10);
/// How often it says that it is there.
const PULSE: Duration = Duration::from_secs(2);
/// How often it looks for news of a run.
const LOOK: Duration = Duration::from_millis(5);
/// How many runs of a project can still be told about.
const REMEMBERED: usize = 5;
/// How long the files of a project stay after its last run.
const UNUSED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

type Outbox = mpsc::Sender<(Answer, Vec<u8>)>;

/// Where everything of one project is.
struct Home {
    /// Its files, as on the other computer.
    root: PathBuf,
    /// Where tests run.
    directory: PathBuf,
    /// What was sent.
    sent: PathBuf,
    /// What tests changed since then, and went to the other computer.
    fetched: PathBuf,
    runs: PathBuf,
    /// Says which agent has the ports of the other computer.
    doors: PathBuf,
    /// Where the files of the last run are that its server keeps.
    pack: PathBuf,
    /// Whether a run ends when whoever started it is gone.
    is_bound: bool,
    /// Whether another computer has the files.
    is_joined: bool,
}

impl Home {
    fn new(project: &Project) -> Result<Self> {
        let is_name = |name: &str| !name.is_empty() && !name.contains(['/', '\\']) && name != "." && name != "..";
        if !is_name(&project.key) || !is_name(&project.name) {
            return Err(Error::Setup("the project has no usable name".into()));
        }
        let home = env::home_dir().ok_or_else(|| Error::Setup("this user has no home directory".into()))?;
        // Not in a folder with a dot, as many tools leave out what is in one.
        let place = env::var(PLACE).ok().filter(|place| is_name(place)).map(|place| format!("-{place}")).unwrap_or_default();
        let base = home.join("everytest").join(project.key.clone() + &place);
        // Next to it is what EveryTest keeps itself.
        let runs = base.join("runs");
        if let Some(run) = &project.joins {
            return Self::joined(base, run).ok_or_else(|| Error::Setup(format!("it has no run {}-{run}", project.key)));
        }
        let is_taken = ["runs", USED, SENT, FETCHED, DOORS, PACK].contains(&project.name.to_lowercase().as_str());
        let root = base.join(if is_taken { format!("{}-project", project.name) } else { project.name.clone() });
        let failed = |source| Error::Io { context: format!("cannot create {}", base.display()), source };
        // Files and logs are nothing for others who use this machine.
        session::create_private(&base).map_err(failed)?;
        fs::create_dir_all(&root).and_then(|()| fs::create_dir_all(&runs)).map_err(failed)?;
        // First, so that nobody takes this one for unused.
        File::create(base.join(USED)).map_err(failed)?;
        forget_unused(&home.join("everytest"), UNUSED);
        let root = paths::canonical(&root).map_err(failed)?;
        let directory =
            project.directory.split('/').filter(|part| !part.is_empty()).fold(root.clone(), |path, part| path.join(part));
        Ok(Self {
            root,
            directory,
            sent: base.join(SENT),
            fetched: base.join(FETCHED),
            doors: base.join(DOORS),
            pack: base.join(PACK),
            runs,
            is_bound: project.is_bound,
            is_joined: false,
        })
    }

    /// That of a run which another computer began. It makes nothing, so a wrong address leaves nothing behind.
    fn joined(base: PathBuf, run: &str) -> Option<Self> {
        let runs = base.join("runs");
        let is_there = run.chars().all(|c| c.is_ascii_alphanumeric()) && runs.join(run).with_extension("log").is_file();
        let mut folders = fs::read_dir(&base).ok().filter(|_| is_there)?.flatten().map(|entry| entry.path());
        let pack = base.join(PACK);
        let is_project = |path: &PathBuf| path.is_dir() && *path != runs && *path != pack;
        let root = paths::canonical(&folders.find(is_project)?).ok()?;
        Some(Self {
            directory: root.clone(),
            root,
            sent: base.join(SENT),
            fetched: base.join(FETCHED),
            doors: base.join(DOORS),
            pack,
            runs,
            is_bound: false,
            is_joined: true,
        })
    }

    fn log(&self, run: &str) -> PathBuf {
        self.runs.join(run).with_extension("log")
    }

    fn sent(&self) -> Vec<Entry> {
        listed(&self.sent)
    }

    /// Everything that the other computer had, too.
    fn shared(&self) -> Vec<Entry> {
        [self.sent(), listed(&self.fetched)].concat()
    }

    fn remember_fetched(&self, more: Vec<Entry>) -> std::io::Result<()> {
        let mut fetched = listed(&self.fetched);
        fetched.extend(more);
        fs::write(&self.fetched, serde_json::to_vec(&fetched)?)
    }

    /// Whether any run still uses the files.
    fn is_in_use(&self) -> bool {
        logs(&self.runs).iter().any(|log| session::is_going_on(log))
    }

    fn forget_old_runs(&self) {
        let written = |log: &PathBuf| fs::metadata(log).and_then(|about| about.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        let mut logs = logs(&self.runs);
        logs.sort_by_key(|log| std::cmp::Reverse(written(log)));
        for log in logs.iter().skip(REMEMBERED - 1).filter(|log| !session::is_going_on(log)) {
            let _ = fs::remove_file(session::mark(log));
            let _ = fs::remove_file(stopped(log));
            let _ = fs::remove_file(told(log));
            let _ = fs::remove_file(list(log));
            let _ = fs::remove_file(log);
        }
    }
}

/// Which files a project was sent.
const SENT: &str = "sent.json";
/// The files that a server had of it.
const PACK: &str = "pack";
/// Which files it changed itself, that were fetched.
const FETCHED: &str = "fetched.json";
/// Which agent has the ports of the other computer.
const DOORS: &str = "doors";
/// The server gets the files anew if more than one of so many was not in its pack.
const RENEWS: usize = 10;
/// Its time says when a project was last asked for.
const USED: &str = "used";

fn listed(file: &Path) -> Vec<Entry> {
    fs::read(file).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

pub fn logs(runs: &Path) -> Vec<PathBuf> {
    let logs = fs::read_dir(runs).into_iter().flatten().flatten().map(|file| file.path());
    logs.filter(|path| path.extension().is_some_and(|extension| extension == "log")).collect()
}

/// Removes projects that nobody has asked for in `time`, unless a run still goes on there.
fn forget_unused(projects: &Path, time: Duration) {
    for project in fs::read_dir(projects).into_iter().flatten().flatten().map(|entry| entry.path()) {
        let used = fs::metadata(project.join(USED)).and_then(|about| about.modified()).ok();
        let is_old = used.and_then(|used| used.elapsed().ok()).is_some_and(|since| since > time);
        if is_old && !logs(&project.join("runs")).iter().any(|log| session::is_going_on(log)) {
            let _ = fs::remove_dir_all(&project);
        }
    }
}

/// What an agent is started for. All but the first are for checking a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Serve,
    /// Sends back what it gets.
    Echo,
    /// Says nothing at all.
    Silence,
    /// Says a lot and ends.
    Leave,
    /// Says whether another one of these is still running.
    Alone,
    /// Says what there is to know about the machine, and then sends back what it gets.
    About,
    /// Starts a plugin that came with EveryTest, and passes on what goes to it and comes from it.
    Plugin,
}

impl Act {
    /// How many bytes [`Act::Leave`] writes.
    pub const LAST_WORDS: usize = 300_000;
    const ALL: [Self; 7] = [Self::Serve, Self::Echo, Self::Silence, Self::Leave, Self::Alone, Self::About, Self::Plugin];

    pub fn name(self) -> &'static str {
        match self {
            Self::Serve => "serve",
            Self::Echo => "echo",
            Self::Silence => "silence",
            Self::Leave => "leave",
            Self::Alone => "alone",
            Self::About => "about",
            Self::Plugin => "plugin",
        }
    }
}

/// Does what an agent called `name` does.
pub async fn act(name: &str) -> Result<()> {
    let act = Act::ALL.into_iter().find(|act| act.name() == name);
    let act = act.ok_or_else(|| Error::Setup(format!("there is no agent \"{name}\"")))?;
    if act == Act::Serve {
        return serve().await;
    }
    if act == Act::Plugin {
        return pass_on().await;
    }
    println!("{GREETING}{{\"variables\":[]}}");
    let (mut stdin, mut stdout) = (std::io::stdin(), std::io::stdout());
    let failed = |source| Error::Io { context: "the connection is gone".to_owned(), source };
    if act == Act::About {
        println!("{}", serde_json::to_string(&About::here()).map_err(|error| Error::Setup(error.to_string()))?);
    }
    match act {
        Act::Leave => {
            stdout.write_all(&vec![b'x'; Act::LAST_WORDS]).and_then(|()| stdout.flush()).map_err(failed)?;
        }
        Act::Alone => {
            let file = cache().unwrap_or_else(env::temp_dir).join("alone.lock");
            let file = File::create(file).map_err(failed)?;
            let deadline = Instant::now() + Duration::from_secs(5);
            while file.try_lock().is_err() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            let word = if Instant::now() < deadline { b"y" } else { b"n" };
            stdout.write_all(word).and_then(|()| stdout.flush()).map_err(failed)?;
            let _ = std::io::copy(&mut stdin, &mut std::io::sink());
        }
        Act::Silence => {
            let _ = std::io::copy(&mut stdin, &mut std::io::sink());
        }
        Act::Echo | Act::About | Act::Serve | Act::Plugin => {
            let mut buffer = vec![0; 64 * 1024];
            while let Ok(count @ 1..) = std::io::Read::read(&mut stdin, &mut buffer) {
                stdout.write_all(&buffer[..count]).and_then(|()| stdout.flush()).map_err(failed)?;
            }
        }
    }
    Ok(())
}

/// Passes everything between the other side and the plugin that it names in its first line, until one of them hangs up.
async fn pass_on() -> Result<()> {
    let failed = |source| Error::Io { context: "the connection is gone".to_owned(), source };
    println!("{GREETING}{{\"variables\":[]}}");
    let (mut stdin, mut stdout) = (BufReader::new(tokio::io::stdin()), tokio::io::stdout());
    let mut name = String::new();
    stdin.read_line(&mut name).await.map_err(failed)?;
    let started = beside_us(name.trim());
    let mut answer = serde_json::to_vec(&started.as_ref().err()).unwrap_or_default();
    answer.push(b'\n');
    stdout.write_all(&answer).await.map_err(failed)?;
    stdout.flush().await.map_err(failed)?;
    let Ok(mut plugin) = started else { return Ok(()) };
    let (Some(mut input), Some(mut output)) = (plugin.stdin.take(), plugin.stdout.take()) else { return Ok(()) };
    let there = async move {
        let _ = tokio::io::copy_buf(&mut stdin, &mut input).await;
    };
    let back = async {
        let mut piece = vec![0; 64 * 1024];
        while let Ok(count @ 1..) = output.read(&mut piece).await {
            if stdout.write_all(&piece[..count]).await.is_err() || stdout.flush().await.is_err() {
                break;
            }
        }
    };
    tokio::pin!(back);
    tokio::select! {
        () = &mut back => {}
        // Its machine has to end before it does, and it hears that nobody is there any more.
        () = there => {
            let _ = timeout(FAREWELL, back).await;
        }
    }
    let _ = timeout(FAREWELL, plugin.wait()).await;
    // Someone may still hold the other end of stdin, and reading from it cannot be given up.
    std::process::exit(0)
}

/// Starts the plugin `name`, or says why not. Only one that came with EveryTest: nobody agreed to run another one here.
fn beside_us(name: &str) -> std::result::Result<Child, String> {
    let program = locate(name, Path::new(".")).filter(|program| is_ours(program));
    let program = program.ok_or_else(|| format!("no plugin `{name}` came with EveryTest"))?;
    let mut command = Command::new(program);
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).kill_on_drop(true);
    apart(&mut command);
    command.spawn().map_err(|error| format!("the plugin `{name}` does not start: {error}"))
}

/// Does what the other side orders, over stdin and stdout, until it hangs up.
async fn serve() -> Result<()> {
    let hello = Hello {
        variables: env::vars_os().filter_map(|(name, _)| name.into_string().ok()).collect(),
        room: env::home_dir().and_then(|home| room_in(&home)),
    };
    let hello = serde_json::to_string(&hello).map_err(|error| Error::Setup(error.to_string()))?;
    println!("{GREETING}{hello}");
    let (outbox, mut outgoing) = mpsc::channel::<(Answer, Vec<u8>)>(16);
    let speak = async {
        let mut stdout = tokio::io::stdout();
        while let Some((answer, bytes)) = outgoing.recv().await {
            if send(&mut stdout, &answer, &bytes).await.is_err() {
                break;
            }
        }
    };
    let pulse = async {
        let mut beat = interval(PULSE);
        loop {
            beat.tick().await;
            // When there is no room, enough is on its way.
            let _ = outbox.try_send((Answer::Alive {}, Vec::new()));
        }
    };
    let bound = OnceLock::new();
    let listen = async {
        let mut agent = Agent {
            home: None,
            wanted: Vec::new(),
            changed: Vec::new(),
            draft: None,
            doors: None,
            outbox: outbox.clone(),
            pack: None,
            is_new: false,
        };
        let mut reader = BufReader::with_capacity(64 * 1024, tokio::io::stdin());
        let mut line = String::new();
        while let Ok(Some((order, bytes))) = receive::<Order>(&mut reader, &mut line).await {
            if let Err(error) = agent.obey(order, bytes).await {
                let _ = outbox.send((Answer::Problem(error.to_string()), Vec::new())).await;
            }
            if let Some(home) = agent.home.as_ref().filter(|home| home.is_bound) {
                bound.get_or_init(|| Arc::clone(home));
            }
        }
    };
    tokio::select! {
        () = speak => {}
        () = pulse => {}
        () = listen => {}
    }
    if let Some(home) = bound.get().filter(|home| home.is_in_use()) {
        let _ = session::stop(Some(&home.directory)).await;
    }
    // Reading from stdin cannot be cancelled, and would keep this process.
    std::process::exit(0)
}

struct Agent {
    home: Option<Arc<Home>>,
    /// The files that are expected.
    wanted: Vec<Entry>,
    /// What tests changed in the run that was asked for last.
    changed: Vec<Entry>,
    /// The file that is arriving, and which of the expected ones it is.
    draft: Option<(usize, Draft)>,
    /// The ports of the other computer that are open here.
    doors: Option<Doors>,
    outbox: Outbox,
    /// Brings what the server has of the files.
    pack: Option<JoinHandle<()>>,
    /// Whether the server should keep those of this run.
    is_new: bool,
}

impl Agent {
    async fn answer(&self, answer: Answer) {
        let _ = self.outbox.send((answer, Vec::new())).await;
    }

    fn home(&self) -> Result<Arc<Home>> {
        self.home.clone().ok_or_else(|| Error::Setup("no project was named".into()))
    }

    async fn obey(&mut self, order: Order, bytes: Vec<u8>) -> Result<()> {
        match order {
            Order::Project(project) => {
                let home = Home::new(&project)?;
                self.answer(Answer::Here(home.root.clone())).await;
                self.home = Some(Arc::new(home));
            }
            Order::Pack(tells) => {
                let folder = self.home()?.pack.clone();
                self.pack = Some(tokio::spawn(pack::fetch(tells, folder)));
            }
            Order::Files(entries) => {
                let home = self.home()?;
                if home.is_in_use() {
                    self.answer(Answer::Waits {}).await;
                    while home.is_in_use() {
                        sleep(Duration::from_millis(200)).await;
                    }
                }
                self.wanted.clone_from(&entries);
                let fetched = self.pack.take();
                let has_pack = fetched.is_some();
                if let Some(fetched) = fetched {
                    let _ = fetched.await;
                }
                let wants = spawn_blocking(move || {
                    let has = |mark| has_pack && home.pack.join(mark).exists();
                    let (keeps, is_old) = (has_pack && !has(pack::NOT_KEPT), has(pack::OLD));
                    if has_pack {
                        pack::unpack(&home.pack, &home.root, &entries);
                        let _ = fs::remove_dir_all(&home.pack);
                    }
                    let wants = compare(&home.root, &home.shared(), &entries)?;
                    fs::write(&home.sent, serde_json::to_vec(&entries)?)?;
                    let _ = fs::remove_file(&home.fetched);
                    fs::create_dir_all(&home.directory)?;
                    Ok::<_, std::io::Error>((wants, home, keeps, is_old))
                });
                let failed = |source| Error::Io { context: "cannot compare the files of the project".to_owned(), source };
                let (wants, home, keeps, is_old) =
                    wants.await.map_err(|error| Error::Setup(error.to_string()))?.map_err(failed)?;
                self.is_new = keeps && (is_old || wants.len() * RENEWS > self.wanted.len());
                self.answer(Answer::Wants(wants)).await;
                // It gets ready while the files arrive.
                tokio::spawn(async move { session::ensure(&home.directory, true).await });
            }
            Order::Content { index, is_more, .. } => {
                let home = self.home()?;
                let entry = self.wanted.get(index).ok_or_else(|| Error::Setup("a file arrived that nobody asked for".into()))?;
                let draft = self.draft.take().filter(|(of, _)| *of == index).map(|(_, draft)| draft);
                let written = draft.map_or_else(|| Draft::new(&home.root, &entry.path), Ok).and_then(|mut draft| {
                    draft.add(&bytes)?;
                    if is_more { Ok(Some(draft)) } else { draft.put(entry.kind).map(|()| None) }
                });
                let written = written.map_err(|source| Error::Io { context: format!("cannot write {}", entry.path), source })?;
                self.draft = written.map(|draft| (index, draft));
            }
            Order::Open { ports, sign, near } => {
                if let Some((port, word)) = sign
                    && is_signed(port, &word).await
                {
                    self.answer(Answer::Open(Vec::new())).await;
                    return Ok(());
                }
                let outbox = self.outbox.clone();
                let (sender, mut pieces) = mpsc::channel(16);
                tokio::spawn(async move {
                    while let Some((piece, bytes)) = pieces.recv().await {
                        let _ = outbox.send((Answer::App(piece), bytes)).await;
                    }
                });
                self.doors = None;
                let (doors, unsure) = Doors::open(&ports, near, &self.home()?.doors, sender).await?;
                self.doors = Some(doors);
                self.answer(Answer::Open(unsure)).await;
            }
            Order::App(piece) => {
                if let Some(doors) = &self.doors {
                    doors.tunnel.take(piece, bytes);
                }
            }
            Order::Run { run, from, options, tells } => {
                let home = self.home()?;
                start(&home, &run, *options).await?;
                if let Some(tells) = tells {
                    if std::mem::take(&mut self.is_new) {
                        tokio::spawn(keep(tells.clone(), Arc::clone(&home), std::mem::take(&mut self.wanted)));
                    }
                    tell(tells, home.log(&run))
                        .map_err(|source| Error::Io { context: "nothing can tell the server about this run".into(), source })?;
                }
                tokio::spawn(follow(home.log(&run), from, self.outbox.clone()));
            }
            Order::Tests { run, from, lines } => {
                let list = list(&self.home()?.log(&run));
                // One that is not there belongs to a run that never began.
                if list.is_file() {
                    add(&list, from, &lines)
                        .map_err(|source| Error::Io { context: format!("cannot write {}", list.display()), source })?;
                }
            }
            Order::Follow { run, from } => {
                let log = self.home()?.log(&run);
                if log.is_file() {
                    tokio::spawn(follow(log, from, self.outbox.clone()));
                } else {
                    self.answer(Answer::Unknown {}).await;
                }
            }
            Order::Stop { run } => {
                let home = self.home()?;
                let log = home.log(&run);
                if session::is_going_on(&log) {
                    File::create(stopped(&log)).map_err(|error| Error::Setup(error.to_string()))?;
                    session::stop(Some(&home.directory)).await?;
                }
            }
            Order::Results { run } => {
                let home = self.home()?;
                let found =
                    spawn_blocking(move || results(&home, &run)).await.map_err(|error| Error::Setup(error.to_string()))?;
                let changed = found.iter().filter(|result| result.left == Left::Changed);
                self.changed = changed
                    .map(|result| Entry { path: result.path.clone(), hash: result.hash.clone(), kind: Kind::File })
                    .collect();
                self.answer(Answer::Results(found)).await;
            }
            Order::Fetch { paths, mut from } => {
                let home = self.home()?;
                let fetched = self.changed.drain(..).filter(|entry| paths.contains(&entry.path)).collect();
                if !home.is_joined {
                    home.remember_fetched(fetched)
                        .map_err(|source| Error::Io { context: "cannot note which files were fetched".to_owned(), source })?;
                }
                for path in paths {
                    let mut pieces = Pieces::after(&home.root, &path, std::mem::take(&mut from)).ok();
                    loop {
                        let next =
                            spawn_blocking(move || pieces.and_then(|mut pieces| Some((pieces.next().ok()?, pieces)))).await;
                        // One that is gone by now is told as nothing at all.
                        let ((packed, is_more), rest) =
                            next.ok().flatten().map_or_else(Default::default, |(piece, rest)| (piece, Some(rest)));
                        pieces = rest;
                        let answer = Answer::Content { path: path.clone(), bytes: packed.len(), is_more };
                        if self.outbox.send((answer, packed)).await.is_err() || !is_more {
                            break;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Starts a run, unless an earlier connection did.
async fn start(home: &Home, run: &str, mut options: Options) -> Result<()> {
    options.ground.root = Some(home.root.clone());
    let log = home.log(run);
    home.forget_old_runs();
    if options.part.is_some() {
        let list = list(&log);
        File::options()
            .create(true)
            .append(true)
            .open(&list)
            .map_err(|source| Error::Io { context: format!("cannot write {}", list.display()), source })?;
        options.part = Some(list);
    }
    // Another connection may have been faster with the same folder.
    while !log.is_file() && !session::run_afar(&home.directory, options.clone(), log.clone()).await? {
        sleep(Duration::from_millis(200)).await;
    }
    Ok(())
}

/// The names of the tests that the run with this log does, if it is one of several.
fn list(log: &Path) -> PathBuf {
    log.with_extension("tests")
}

/// Adds the lines that `list` does not have yet. The first of them has the number `from`.
fn add(list: &Path, from: usize, lines: &[Line]) -> io::Result<()> {
    let has = fs::read(list)?.iter().filter(|byte| **byte == b'\n').count();
    let mut new = Vec::new();
    for line in lines.iter().skip(has.saturating_sub(from)) {
        if let Some(names) = line {
            serde_json::to_writer(&mut new, names)?;
        }
        new.push(b'\n');
    }
    File::options().append(true).open(list)?.write_all(&new)
}

/// Gives the server the files of this run for the next one. Without it, that one only takes longer.
async fn keep(tells: Tells, home: Arc<Home>, entries: Vec<Entry>) {
    let folder = home.pack.clone();
    let packed = spawn_blocking(move || pack::pack(&home.pack, &home.root, &entries)).await;
    if matches!(packed, Ok(Ok(true))) {
        let _ = pack::carry(tells, folder, true).await;
    }
}

/// Is there once something tells a server about the run with this log.
fn told(log: &Path) -> PathBuf {
    log.with_extension("told")
}

/// Starts what tells a server about a run, unless an earlier connection did. It goes on when this connection ends.
fn tell(tells: Tells, log: PathBuf) -> io::Result<()> {
    match File::create_new(told(&log)) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(()),
        begun => begun?,
    };
    let mut command = std::process::Command::new(env::current_exe()?);
    let mut process = session::detached(command.arg("tell").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()))?;
    let telling = serde_json::to_vec(&Telling { tells, log })?;
    process.stdin.take().map_or(Ok(()), |mut stdin| stdin.write_all(&telling))
}

/// Tells what a run said and says, without the first `from` replies.
async fn follow(log: PathBuf, from: usize, outbox: Outbox) {
    let Ok(file) = File::open(&log) else { return };
    let mut lines = Lines::new(file);
    let (mut line, mut seen, mut is_over) = (Vec::new(), 0, false);
    loop {
        // As bytes, as what is there may end in the middle of a character.
        match lines.read_until(b'\n', &mut line) {
            Ok(1..) if line.ends_with(b"\n") => {
                let reply = serde_json::from_slice::<serde_json::Value>(&line).unwrap_or_default();
                line.clear();
                let is_last = reply.get("finished").is_some();
                seen += 1;
                if seen > from && outbox.send((Answer::Reply(reply), Vec::new())).await.is_err() || is_last {
                    return;
                }
            }
            // The rest of the line is still being written.
            Ok(_) if !is_over => {
                is_over = !session::is_going_on(&log);
                sleep(LOOK).await;
            }
            // Nothing came after the session was gone.
            _ => {
                let was_stopped = stopped(&log).exists();
                end(
                    &log,
                    if was_stopped {
                        "this run was stopped before it was over, so it has no result. Run the command again"
                    } else {
                        "EveryTest ended there before the run was over, as when a machine restarts or has no memory left. \
                         Tests without a result above did not finish. Run the command again"
                    },
                );
                is_over = false;
            }
        }
    }
}

/// Is there when somebody asked for the end of the run with this log.
fn stopped(log: &Path) -> PathBuf {
    log.with_extension("stopped")
}

/// Writes the end of a run that could not do so itself.
fn end(log: &Path, problem: &str) {
    if let Ok(mut file) = File::options().read(true).append(true).open(log) {
        let mut last = [0];
        let is_whole =
            file.seek(SeekFrom::End(-1)).and_then(|_| std::io::Read::read_exact(&mut file, &mut last)).is_err() || last == *b"\n";
        if !is_whole {
            let _ = file.write_all(b"\n");
        }
        let _ = session::record(&mut file, &Reply::Finished(Err(problem.to_owned())));
    }
}

fn results(home: &Home, run: &str) -> Vec<crate::wire::Result> {
    let log = home.log(run);
    let Ok(since) = fs::metadata(session::mark(&log)).and_then(|about| about.modified()) else { return Vec::new() };
    let replies = File::open(&log).into_iter().flat_map(|file| Lines::new(file).lines()).map_while(std::result::Result::ok);
    let leaves = replies.filter(|line| line.starts_with("{\"leaves\"")).last();
    let leaves = leaves.and_then(|line| serde_json::from_str(&line).ok());
    let Some(Reply::Leaves(leaves)) = leaves else { return Vec::new() };
    // Some file systems only know seconds.
    left(&home.root, &home.sent(), since - Duration::from_secs(1), &leaves, &made(&home.root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forgets_projects_that_nobody_uses() {
        let projects = env::temp_dir().join(format!("everytest-projects-{}", std::process::id()));
        let project = |name: &str, days: u64| {
            let folder = projects.join(name);
            fs::create_dir_all(folder.join("runs")).unwrap();
            let used = File::create(folder.join(USED)).unwrap();
            used.set_modified(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60)).unwrap();
            folder
        };
        let (old, new, busy) = (project("old", 31), project("new", 29), project("busy", 31));
        fs::create_dir_all(projects.join("unknown")).unwrap();
        let log = busy.join("runs/1.log");
        File::create(&log).unwrap();
        let mark = File::create(session::mark(&log)).unwrap();
        mark.lock().unwrap();
        forget_unused(&projects, UNUSED);
        assert!(!old.exists() && new.exists() && busy.exists());
        assert!(projects.join("unknown").exists(), "it may be somebody else's");
        // Closing it is not enough while another test starts a program, which has it too for a moment.
        mark.unlock().unwrap();
        forget_unused(&projects, UNUSED);
        assert!(!busy.exists());
        fs::remove_dir_all(&projects).unwrap();
    }

    #[tokio::test]
    async fn waits_for_the_rest_of_a_character() {
        let log = env::temp_dir().join(format!("everytest-half-{}.log", std::process::id()));
        let mark = File::create(session::mark(&log)).unwrap();
        mark.lock().unwrap();
        let line = "{\"output\":{\"out\":\"\u{203a}\"}}\n";
        let (half, rest) = line.as_bytes().split_at(line.find('\u{203a}').unwrap() + 1);
        let mut file = File::create(&log).unwrap();
        file.write_all(half).unwrap();
        let (outbox, mut said) = mpsc::channel(4);
        tokio::spawn(follow(log.clone(), 0, outbox));
        sleep(LOOK * 10).await;
        file.write_all(rest).unwrap();
        let Some((Answer::Reply(reply), _)) = said.recv().await else { panic!("it says nothing") };
        assert_eq!(reply["output"]["out"], "\u{203a}", "{reply}");
        mark.unlock().unwrap();
        fs::remove_file(session::mark(&log)).unwrap();
        fs::remove_file(log).unwrap();
    }
}
