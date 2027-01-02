//! The side of the computer where someone asked for a run.

pub mod several;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    env, fmt, fs,
    fs::File,
    io::{self, Read, Write},
    mem,
    path::{Path, PathBuf},
    pin::Pin,
    process,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::{Duration, SystemTime},
};

use everytest_engine::{
    Arrival, Engine, Error, Ground, Options, Output, Result, Step, cache, changed_since, describe,
    services::{self, Served},
    session::Reply,
    share::News,
};
use everytest_protocol::{
    connection::{KIND, SANDBOX, STAYS, Target},
    event::{self, EVENTS, Event, RUNS},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, ReadBuf},
    signal,
    sync::mpsc,
    task::{AbortHandle, JoinHandle, JoinSet},
    time::{Instant, sleep, timeout, timeout_at},
};

use self::several::Part;
use crate::{
    about::too_little,
    agent::Act,
    files::{
        self, Draft, Pieces, entry, ignored, is_as_named, is_private, kind_here, kind_of, list, place, record, scripts_that_stay,
        stays,
    },
    hash, keeper,
    launch::{self, Agent},
    machines::{self, Connection, Machine},
    paths::Folders,
    plugin::{Held, Plugin, content, is_ours, locate},
    stream::{self, Ends, Stream, Way, is, target},
    trust::{self, Named},
    tunnel::{Piece, Tunnel, sign},
    wire::{Answer, Entry, Frame, Hello, Left, Order, Project, Tells, receive},
};

/// Silence for longer than this means that the connection is gone; an agent never stays silent.
const SILENCE: Duration = Duration::from_secs(15);
/// How long a piece of data may take to leave.
const PATIENCE: Duration = Duration::from_secs(30);
const PIECE: usize = 64 * 1024;
/// How long it tries to connect again.
const PERSISTENCE: Duration = Duration::from_secs(600);
/// What says which tests failed last.
const LAST_RUN: &str = ".everytest/last-run.json";
/// How many files are worth a word.
const MANY: usize = 200;
/// How many files left out are named.
const NAMED: usize = 10;
/// How long the config may take to be read here once a run is over there.
const READING: Duration = Duration::from_secs(10);
/// How long the next piece of a file may take that a run left.
const ARRIVING: Duration = Duration::from_secs(120);
/// How much a run may leave: a machine could fill the disk.
const ALL: u64 = 32 << 30;
/// How much of what a run prints is searched for hints.
const HEARD: usize = 1 << 20;

/// What tests see of the environment here. All else, and with it every secret, stays.
const TOLD: &[&str] = &["CI", "EVERYTEST_MAESTRO", "EVERYTEST_RUNTIME", "FORCE_COLOR", "NO_COLOR", "TZ"];
const TOLD_FAMILIES: &[&str] = &["PLAYWRIGHT_JSON_OUTPUT_", "PLAYWRIGHT_JUNIT_"];

/// Variables of an environment.
pub type Variables = HashMap<String, String>;

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Passed,
    Failed,
    /// By Ctrl-C.
    Stopped,
    /// The connection is lost for good, and it may go on there.
    Lost,
}

/// What `attach` has to know.
#[derive(Serialize, Deserialize)]
struct Begun {
    /// Its address, or its name in `machines.yml`.
    on: String,
    /// Which of the machines it is.
    machine: String,
    run: String,
    #[serde(default)]
    config: Option<PathBuf>,
    #[serde(default)]
    overrides: Value,
    #[serde(default)]
    sent: HashMap<String, String>,
}

pub enum Trouble {
    /// Connecting again may help.
    Lost(String),
    /// It may help even so once the machine was reached.
    Final(Error),
    /// The connection itself says that it never will.
    Refused(Error),
}

impl fmt::Display for Trouble {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lost(why) => out.write_str(why),
            Self::Final(error) | Self::Refused(error) => error.fmt(out),
        }
    }
}

impl From<Error> for Trouble {
    fn from(error: Error) -> Self {
        Self::Final(error)
    }
}

pub type Attempt<T> = std::result::Result<T, Trouble>;

/// The services that start, and what stands for them.
type Starting = JoinSet<Result<(Vec<Served>, Vec<(String, String)>)>>;

/// Takes what a run prints.
pub type Show<'a> = dyn Fn(Output) + Sync + 'a;

fn tell(show: &Show<'_>, text: String) {
    show(Output::Err(text + "\n"));
}

/// Runs tests on the machine that `address` means, and hands what they print to `show`. `on` is what the user calls it, for the
/// commands that a report proposes. `given` are variables that go there too.
pub async fn check(
    on: &str,
    place: machines::Place,
    directory: &Path,
    options: Options,
    given: Variables,
    tells: Option<Tells>,
    show: &Show<'_>,
) -> Result<Ending> {
    let run = reach(on, place, directory, options, given, tells, show).await?;
    run.finish().await
}

/// The same with the app on this computer: what `webServer` starts runs here, and tests there reach its ports.
pub async fn check_app_here(on: &str, directory: &Path, options: Options, given: Variables, show: &Show<'_>) -> Result<Ending> {
    // A test that waits there would have no app once this is over.
    let options = Options { keep_after: None, has_servers_afar: true, ..options };
    let place = machines::find(on, directory)?;
    let mut run = reach(on, place, directory, options.clone(), given, None, show).await?;
    let mut engine = Engine::new(unprefixed(&run.directory))?;
    let mut here = options;
    here.env.insert("EVERYTEST_ON".to_owned(), on.to_owned());
    let (printer, mut printed) = mpsc::unbounded_channel();
    let whole = async {
        let started = tokio::select! {
            started = engine.serve(here, printer) => started,
            _ = signal::ctrl_c() => return Ok(Ending::Stopped),
        };
        run.app = started?;
        if run.app.is_empty() {
            return Err(Error::Setup(
                "--app-here starts the `webServer` of the config on this computer, and there is none. If your app runs already, name \
                 it there with `reuseExistingServer: true`"
                    .into(),
            ));
        }
        let (name, places) = (run.machine_name(), run.app.join(", "));
        tell(show, format!("  The app stays on this computer: tests on {name} reach {places} through the connection"));
        run.finish().await
    };
    let ending = {
        tokio::pin!(whole);
        loop {
            tokio::select! {
                ending = &mut whole => break ending,
                Some(output) = printed.recv() => show(output),
            }
        }
    };
    engine.abandon().await;
    while let Ok(output) = printed.try_recv() {
        show(output);
    }
    ending
}

/// Connects to the first machine that answers.
async fn reach<'s>(
    on: &str,
    place: machines::Place,
    directory: &Path,
    options: Options,
    given: Variables,
    tells: Option<Tells>,
    show: &'s Show<'s>,
) -> Result<Run<'s>> {
    let mut run = Run::new(on, &place.address, directory, new_name(), show)?;
    run.tells = tells;
    run.file = place.file;
    if let Some(file) = &run.file {
        agree_to_commands(&place.machines, file)?;
    }
    run.connect_to_first(place.machines).await?;
    (run.config, run.overrides) = (options.config.clone(), options.overrides.clone());
    run.options = Some(options);
    run.given = given;
    Ok(run)
}

/// Why this computer cannot start the sandbox, if its plugin says so. Starts none.
pub async fn why_no_sandbox(plugin: String, options: Map<String, Value>, file: &Path) -> Result<Option<String>> {
    let connection = Connection::Plugin { plugin, options };
    let machine = Machine { name: String::new(), connection, is_windows: false };
    let Way::Plugin { plugin, target, .. } = way(&machine, Some(file)).await? else { return Ok(None) };
    Ok(match stream::open(&plugin, &target).await {
        Ok((ends, ..)) => {
            let why = ends.check().await;
            ends.close().await;
            why
        }
        Err(error) => Some(error.message),
    })
}

/// The machines that `on` means, for a sandbox on one of them.
pub struct Afar {
    on: String,
    place: machines::Place,
}

impl Afar {
    pub fn find(on: &str, directory: &Path) -> Result<Self> {
        Ok(Self { on: on.to_owned(), place: machines::find(on, directory)? })
    }

    /// The first one that can be reached.
    async fn first(self) -> Result<Machine> {
        let machines::Place { machines, file, .. } = self.place;
        let say = |text: String| eprintln!("  {text}");
        let mut problems = Vec::new();
        let has_choice = machines.len() > 1;
        for machine in machines {
            if !has_choice {
                return Ok(machine);
            }
            let reached = async {
                let way = way(&machine, file.as_deref()).await?;
                launch::launch(&way, &machine.name, machine.is_windows, Act::Echo, &say).await
            };
            match reached.await {
                Ok(_) => {
                    problems.iter().for_each(|problem| eprintln!("  ! {problem}"));
                    eprintln!("  Running on {}", machine.name);
                    return Ok(machine);
                }
                Err(trouble) => problems.push(trouble.to_string()),
            }
        }
        Err(Error::Setup(problems.join("\n  ")))
    }
}

/// The option that names what a sandbox begins as.
pub const FROM: &str = "from";
/// The plugin whose sandbox tests run in if nobody names another one.
pub const FOLDER: &str = "folder";

/// The sandbox that `file` asks for.
pub struct Asked<'a> {
    pub plugin: String,
    pub options: Map<String, Value>,
    pub file: &'a Path,
}

/// Runs tests in a sandbox that a plugin starts for them alone, here or on another machine. How it is after the setup is kept
/// there, so that the next run goes on from it, unless what is in the sandbox stays anyway.
pub async fn check_in(
    asked: Asked<'_>,
    directory: &Path,
    options: Options,
    given: Variables,
    afar: Option<Afar>,
    show: &(dyn Fn(Output) + Sync),
) -> Result<Ending> {
    const NAME: &str = "the sandbox";
    let Asked { plugin, options: sandbox, file } = asked;
    let on = afar.as_ref().map(|afar| afar.on.clone());
    let place = on.as_ref().map(|on| format!(" on {on}")).unwrap_or_default();
    let mut run = Run::new(on.as_deref().unwrap_or(NAME), NAME, directory, new_name(), show)?;
    if let Some(on) = on.as_ref().filter(|_| plugin.contains(['/', '\\'])) {
        return Err(Error::Setup(format!(
            "{} asks for the sandbox `{plugin}`, which is a file on this computer. Only a plugin that comes with EveryTest, such \
             as `vm`, can start one on {on}",
            file.display()
        )));
    }
    let machines_file = afar.as_ref().and_then(|afar| afar.place.file.clone());
    let host = match afar {
        Some(afar) => Some(afar.first().await?),
        None => None,
    };
    run.is_afar = host.is_some();
    let kept = name_of_setup(&plugin, &sandbox, &run.project, &options.ground)?;
    let is_windows = host.as_ref().map_or(cfg!(windows), |host| host.is_windows);
    let connection = match host {
        Some(host) => Connection::Afar { plugin: plugin.clone(), options: sandbox, on: Box::new(host), file: machines_file },
        None => Connection::Plugin { plugin: plugin.clone(), options: sandbox },
    };
    let machine = Machine { name: NAME.to_owned(), connection, is_windows: false };
    run.is_apart = true;
    run.place = Some(plugin.clone());
    run.file = Some(file.to_owned());
    run.options = Some(options);
    run.given = given;
    let ready = async {
        let failed = |trouble: Trouble| {
            let instead = on.as_ref().map_or_else(
                || "in a folder of their own on this computer, and can read your other files".to_owned(),
                |on| format!("on {on} itself, and can read its other files"),
            );
            let instead = format!("\n  Without `machine` there, they run {instead}");
            Error::Setup(format!(
                "cannot run tests in the sandbox `{plugin}` that {} asks for{place}: {trouble}{}",
                file.display(),
                if plugin == FOLDER { "" } else { &instead }
            ))
        };
        let way = way(&machine, Some(file)).await.map_err(|error| failed(error.into()))?;
        let Way::Plugin { plugin: starts, target, is_here } = &way else {
            return Err(Error::Setup(format!("{plugin} is no plugin")));
        };
        if !is(starts, SANDBOX) {
            return Err(Error::Setup(format!("the plugin {plugin} is no sandbox: its `kinds` do not have \"{SANDBOX}\"")));
        }
        show(Output::Err(match starts.manifest.about.trim() {
            "" => format!("  Sandbox: {plugin}, started for this run alone{place}\n"),
            about => format!("  Sandbox: {about}\n"),
        }));
        if is(starts, STAYS) {
            run.project.is_bound = true;
            return run.connect_through(&way, Machine { is_windows, ..machine }).await.map_err(failed);
        }
        if let Some(options) = &mut run.options {
            if let Some((service, on)) = options.ground.services.first().zip(on.as_ref()) {
                return Err(Error::Setup(format!(
                    "the service `{}` of {} starts beside the sandbox `{plugin}`, and cannot be started on {on} yet. Take `machine` \
                     out, or start it in the setup",
                    service.name,
                    file.file_name().unwrap_or_default().display()
                )));
            }
            // It ends with the run, so there is nothing to carry on with.
            options.keep_after = None;
        }
        let mut starting = run.start_services();
        let can_keep = starts.manifest.accepts([&FROM.to_owned()].into_iter()).is_ok();
        let kept_way = || {
            let mut target = Target::clone(target);
            target.options.insert(FROM.to_owned(), kept.clone().into());
            Way::Plugin { plugin: Arc::clone(starts), target: Arc::new(target), is_here: *is_here }
        };
        let mut unusable = None;
        if can_keep {
            match run.connect_through(&kept_way(), machine.clone()).await {
                Ok(()) => return run.find_services(&mut starting).await,
                // Nothing was kept yet.
                Err(Trouble::Refused(_)) => {}
                Err(trouble) => unusable = Some(trouble),
            }
        }
        run.connect_through(&way, machine.clone()).await.map_err(failed)?;
        if let Some(trouble) = unusable {
            eprintln!("  ! What was kept of the last setup cannot be used, so it is done again: {trouble}");
        }
        let gone = |trouble: Trouble| match trouble {
            Trouble::Lost(why) => Error::Setup(format!("the setup did not end, as its sandbox is gone: {why}")),
            Trouble::Final(error) | Trouble::Refused(error) => error,
        };
        run.find_services(&mut starting).await?;
        run.set_up().await.map_err(gone)?;
        if !can_keep {
            return Ok(());
        }
        let is_kept = run.link().map_err(gone)?.ends.keep(&kept).await;
        if is_kept.map_err(|error| Error::Setup(format!("the sandbox cannot be kept for the next runs: {error}")))? {
            run.hang_up().await;
            run.connect_through(&kept_way(), machine).await.map_err(failed)?;
        }
        Ok(())
    };
    let ready = tokio::select! {
        ready = ready => ready,
        _ = signal::ctrl_c() => {
            run.let_go().await;
            return Ok(Ending::Stopped);
        }
    };
    if ready.is_err() {
        run.let_go().await;
    }
    ready?;
    run.finish().await
}

/// Without the steps at the end that every run does anyway.
fn steps_to_keep(ground: &Ground) -> &[Step] {
    let count = ground.steps.iter().rposition(|step| step.when.is_some()).map_or(0, |last| last + 1);
    &ground.steps[..count]
}

/// Names what the setup of a project makes from the files it has now. A wrong one would only cost time, as each step looks at its
/// files again.
fn name_of_setup(plugin: &str, sandbox: &Map<String, Value>, project: &Project, ground: &Ground) -> Result<String> {
    let steps = steps_to_keep(ground).iter().map(|step| {
        let files = step.when.iter().flatten().map(|file| hash(&fs::read(ground.folder.join(file)).unwrap_or_default()));
        json!([step.run, step.when, files.collect::<Vec<_>>()])
    });
    let all = json!([launch::build()?, plugin, sandbox, project.key, ground.folder, steps.collect::<Vec<_>>()]);
    Ok(hash(all.to_string().as_bytes())[..32].to_owned())
}

/// What is seen elsewhere of the variables here.
fn seen(env: &Variables, given: &Variables) -> Variables {
    let told = env.iter().filter(|(name, _)| is_told(name));
    told.chain(given).map(|(name, value)| (name.clone(), value.clone())).collect()
}

/// Whether a variable of this name goes to any machine.
fn is_told(name: &str) -> bool {
    TOLD.contains(&name) || TOLD_FAMILIES.iter().any(|family| name.starts_with(family))
}

/// Shows the last run of `directory` on another machine from its beginning, and goes on with it if it is not over.
pub async fn attach(directory: &Path, show: &Show<'_>) -> Result<Ending> {
    let none = || Error::Setup("no run on another machine was started in this folder".into());
    let begun = begun_file(directory).and_then(|file| fs::read(file).ok()).ok_or_else(none)?;
    let begun: Begun = serde_json::from_slice(&begun).map_err(|_| none())?;
    let mut run = Run::new(&begun.on, &begun.on, directory, begun.run, show)?;
    let place = machines::find(&begun.on, &run.directory)?;
    run.file = place.file;
    run.machine = place.machines.into_iter().find(|machine| machine.name == begun.machine);
    if run.machine.is_none() {
        return Err(Error::Setup(format!("the run is on {}, which \"{}\" no longer names", begun.machine, begun.on)));
    }
    (run.config, run.overrides, run.sent) = (begun.config, begun.overrides, begun.sent);
    run.is_ordered = true;
    run.finish().await
}

/// Shows the run with this address, which another computer began, as [`attach`] does. It can change neither the run nor the
/// project here.
pub async fn join(on: &str, address: &str, directory: &Path, show: &Show<'_>) -> Result<Ending> {
    let is_name = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let (key, name) = address.rsplit_once('-').filter(|(key, name)| is_name(key) && is_name(name)).ok_or_else(|| {
        Error::Setup(format!("\"{address}\" is not the address of a run: `everytest machine {on}` shows those that go on"))
    })?;
    let mut run = Run::new(on, on, directory, name.to_owned(), show)?;
    (run.project.key, run.project.joins) = (key.to_owned(), Some(name.to_owned()));
    let place = machines::find(on, &run.directory)?;
    run.file = place.file;
    if let Some(file) = &run.file {
        agree_to_commands(&place.machines, file)?;
    }
    run.is_ordered = true;
    run.connect_to_first(place.machines).await?;
    run.finish().await
}

/// Runs tests on a machine whose connection breaks after so many replies, each time as in a crash.
pub async fn check_breaking(
    machine: Machine,
    directory: &Path,
    options: Options,
    show: &Show<'_>,
    breaks: &'static [usize],
) -> Result<Ending> {
    let mut run = Run::new(&machine.name, &machine.name, directory, new_name(), show)?;
    run.machine = Some(machine);
    (run.config, run.overrides) = (options.config.clone(), options.overrides.clone());
    run.options = Some(options);
    run.breaks = breaks;
    run.finish().await
}

/// The events of a run from elsewhere, with what this computer knows better: whose run it is, and of what.
fn as_run_here(events: String, here: &event::Run) -> String {
    let Some((first, rest)) = events.split_once('\n') else { return events };
    let Ok(Event::Run(there)) = serde_json::from_str(first) else { return events };
    let machine = here.machine.clone().or(there.machine);
    let run =
        event::Run { version: there.version, id: there.id, started: there.started, root: there.root, machine, ..here.clone() };
    serde_json::to_string(&Event::Run(run)).map(|first| format!("{first}\n{rest}")).unwrap_or(events)
}

fn new_name() -> String {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    hash(format!("{} {now:?}", process::id()).as_bytes())[..16].to_owned()
}

fn begun_file(directory: &Path) -> Option<PathBuf> {
    let directory = directory.canonicalize().ok()?;
    Some(cache()?.join("remote").join(&hash(directory.to_string_lossy().as_bytes())[..16]).with_extension("json"))
}

/// Tells a project from others. In CI every job may have a new computer, so there it is the address of the repository.
fn origin(root: &Path) -> Result<String> {
    let address = env::var_os("CI").and_then(|_| files::address(root));
    address.map_or_else(|| Ok(format!("{} {}", computer()?, root.display())), Ok)
}

/// Tells this computer from others, for machines that several use.
fn computer() -> Result<String> {
    let path = cache().ok_or_else(|| Error::Setup("there is no home directory".into()))?.join("remote/computer");
    let named = || -> io::Result<String> {
        path.parent().map_or(Ok(()), fs::create_dir_all)?;
        let mut file = File::options().read(true).append(true).create(true).open(&path)?;
        // Two first runs at once have to agree on one name.
        file.lock()?;
        let mut name = String::new();
        file.read_to_string(&mut name)?;
        if name.is_empty() {
            name = new_name();
            file.write_all(name.as_bytes())?;
        }
        Ok(name)
    };
    named().map_err(|source| Error::Io { context: format!("cannot use {}", path.display()), source })
}

struct Run<'s> {
    on: String,
    address: String,
    name: String,
    /// The folder of the project, and the one in it where the command was given.
    root: PathBuf,
    directory: PathBuf,
    project: Project,
    /// Whether `everytest.yml` says where it is, and no `--on`.
    is_apart: bool,
    /// Whether that is on the machine that `--on` names.
    is_afar: bool,
    /// The plugin of its sandbox.
    place: Option<String>,
    /// The file that names the machine.
    file: Option<PathBuf>,
    machine: Option<Machine>,
    link: Option<Link>,
    /// `None` for a run that someone started before.
    options: Option<Options>,
    config: Option<PathBuf>,
    overrides: Value,
    /// The hashes of the files as they are here by all that this run did, to know whether someone else changed one.
    sent: HashMap<String, String>,
    /// Where the config here says that a run leaves something.
    leaves: Vec<PathBuf>,
    reading: Option<JoinHandle<Result<Vec<PathBuf>>>>,
    /// Variables that tests see besides those that always travel.
    given: Variables,
    /// Those that run beside the sandbox.
    services: Vec<Served>,
    tells: Option<Tells>,
    /// Where the app and the services are on this computer that tests there use.
    app: Vec<String>,
    /// What it says to them over this connection.
    pieces: Option<mpsc::Receiver<(Piece, Vec<u8>)>>,
    /// If it is one of several machines.
    part: Option<Part>,
    /// Whether it may have begun.
    is_ordered: bool,
    /// How many replies were shown.
    seen: usize,
    /// Whether nobody was told yet that a lost connection is back.
    is_lost: bool,
    finished: Option<std::result::Result<bool, String>>,
    heard: String,
    /// The path and hash of a result of which only a part came, as the connection broke.
    arriving: Option<(String, String, Draft)>,
    show: &'s Show<'s>,
    /// After how many replies its connection breaks, to see what happens then.
    breaks: &'static [usize],
}

impl<'s> Run<'s> {
    fn new(on: &str, address: &str, directory: &Path, name: String, show: &'s Show<'s>) -> Result<Self> {
        let failed = |source| Error::Io { context: format!("cannot open {}", directory.display()), source };
        let directory = directory.canonicalize().map_err(failed)?;
        let root = files::root(&directory);
        let inside = directory.strip_prefix(&root).unwrap_or(Path::new(""));
        let project = Project {
            key: hash(origin(&root)?.as_bytes())[..12].to_owned(),
            name: root.file_name().map_or_else(|| "project".to_owned(), |name| name.to_string_lossy().into_owned()),
            directory: inside.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"),
            is_bound: false,
            joins: None,
        };
        Ok(Self {
            on: on.to_owned(),
            address: address.to_owned(),
            name,
            root,
            directory,
            project,
            is_apart: false,
            is_afar: false,
            place: None,
            file: None,
            machine: None,
            link: None,
            options: None,
            config: None,
            overrides: Value::Null,
            sent: HashMap::new(),
            leaves: Vec::new(),
            reading: None,
            given: Variables::new(),
            services: Vec::new(),
            tells: None,
            app: Vec::new(),
            pieces: None,
            part: None,
            is_ordered: false,
            seen: 0,
            is_lost: false,
            finished: None,
            heard: String::new(),
            arriving: None,
            show,
            breaks: &[],
        })
    }

    async fn connect_through(&mut self, way: &Way, machine: Machine) -> Attempt<()> {
        self.link = Some(Link::through(way, &machine.name, machine.is_windows, &self.project, &self.root).await?);
        self.machine = Some(machine);
        Ok(())
    }

    async fn connect_to_first(&mut self, machines: Vec<Machine>) -> Result<()> {
        let show = self.show;
        let mut problems = Vec::new();
        let has_choice = machines.len() > 1;
        for machine in machines {
            match Link::open(&machine, self.file.as_deref(), &self.project, &self.root).await {
                Ok(link) => {
                    if has_choice {
                        problems.iter().for_each(|problem| tell(show, format!("  ! {problem}")));
                        tell(show, format!("  Running on {}", machine.name));
                    }
                    (self.machine, self.link) = (Some(machine), Some(link));
                    return Ok(());
                }
                Err(trouble) => problems.push(trouble.to_string()),
            }
        }
        Err(Error::Setup(problems.join("\n  ")))
    }

    /// Starts the services that tests in a sandbox find outside of it.
    fn start_services(&mut self) -> Starting {
        let mut starting = JoinSet::new();
        let Some(options) = &mut self.options else { return starting };
        let ground = Ground { services: mem::take(&mut options.ground.services), ..options.ground.clone() };
        for service in &ground.services {
            tell(self.show, format!("  Starting the service {}", service.name));
        }
        if !ground.services.is_empty() {
            let env = seen(&options.env, &self.given);
            starting.spawn(async move { services::start_beside(&ground, &env).await });
        }
        starting
    }

    /// Waits for them, so that the next order lets the sandbox reach them.
    async fn find_services(&mut self, starting: &mut Starting) -> Result<()> {
        if let Some(started) = starting.join_next().await {
            let (served, known) = started.map_err(|error| Error::Setup(error.to_string()))??;
            self.services = served;
            self.app = services::places(&known);
            if let Some(options) = &mut self.options {
                options.ground.known = known;
            }
        }
        Ok(())
    }

    /// Does only the setup, as a run of its own.
    async fn set_up(&mut self) -> Attempt<()> {
        let options = self.options.clone();
        if let Some(options) = &mut self.options {
            options.ground.steps = steps_to_keep(&options.ground).to_vec();
            options.only_set_up = true;
        }
        self.send_files().await?;
        self.order().await?;
        self.listen().await?;
        self.options = options;
        (self.name, self.is_ordered, self.seen) = (new_name(), false, 0);
        match self.finished.take() {
            Some(Err(problem)) => Err(Error::Setup(self.link()?.folders.home(&problem)).into()),
            _ => Ok(()),
        }
    }

    fn machine_name(&self) -> &str {
        self.machine.as_ref().map_or(&self.on, |machine| &machine.name)
    }

    async fn finish(mut self) -> Result<Ending> {
        let ending = self.end().await;
        self.let_go().await;
        ending
    }

    /// Hangs up. A sandbox ends with that.
    async fn hang_up(&mut self) {
        if let Some(link) = self.link.take()
            && link.ends.is_sandbox()
        {
            link.ends.close().await;
        }
    }

    /// The same, and ends the services.
    async fn let_go(&mut self) {
        self.hang_up().await;
        let stopping: JoinSet<()> = self.services.drain(..).map(Served::stop).collect();
        stopping.join_all().await;
    }

    async fn end(&mut self) -> Result<Ending> {
        let show = self.show;
        self.read_leaves();
        let interrupted = tokio::select! {
            ending = self.persist() => return ending,
            _ = signal::ctrl_c() => true,
        };
        let ends_with_us = self.link.as_ref().is_some_and(|link| link.ends.is_sandbox() && !link.ends.stays());
        let is_going_on = interrupted && !ends_with_us && self.is_ordered && self.finished.is_none();
        if is_going_on && self.project.joins.is_some() {
            tell(show, format!("  The run on {} goes on", self.machine_name()));
        } else if is_going_on {
            let stopped = tokio::select! {
                stopped = timeout(Duration::from_secs(15), self.stop()) => matches!(stopped, Ok(Ok(()))),
                _ = signal::ctrl_c() => false,
            };
            if !stopped {
                tell(
                    show,
                    format!(
                        "  ! {} could not be told to stop; the run may go on there. `everytest attach` shows it",
                        self.machine_name()
                    ),
                );
            }
        }
        Ok(Ending::Stopped)
    }

    /// Goes on with it, however often the connection is lost.
    async fn persist(&mut self) -> Result<Ending> {
        let show = self.show;
        let mut lost_at: Option<Instant> = None;
        let mut told = 0;
        loop {
            let why = match self.go_on().await {
                Ok(ending) => return Ok(ending),
                Err(Trouble::Final(error) | Trouble::Refused(error)) => return Err(error),
                Err(Trouble::Lost(why)) => why,
            };
            if self.link.as_ref().is_some_and(|link| link.ends.is_sandbox()) {
                return Err(Error::Setup(format!("the run did not end, as its sandbox is gone: {why}")));
            }
            let was_connected = self.link.take().is_some();
            self.is_lost |= was_connected;
            let name = self.machine_name().to_owned();
            if was_connected {
                let goes_on = if self.is_ordered { "The run should go on there" } else { "Nothing runs there yet" };
                tell(show, format!("  ! The connection to {name} is lost: {why}. {goes_on}; connecting again…"));
                (lost_at, told) = (None, 0);
                self.note(News::Away(true));
            }
            let since = *lost_at.get_or_insert_with(Instant::now);
            if since.elapsed() > PERSISTENCE {
                let problem = format!("no connection to {name} for {} minutes: {why}", PERSISTENCE.as_secs() / 60);
                if !self.is_ordered {
                    return Err(Error::Setup(problem));
                }
                let address = self.project.joins.as_ref().map(|run| format!(" --on {} {}-{run}", self.on, self.project.key));
                let address = address.unwrap_or_default();
                tell(show, format!("  ! {problem}. The run may go on there: `everytest attach{address}` picks it up"));
                return Ok(Ending::Lost);
            }
            let minutes = since.elapsed().as_secs() / 60;
            if minutes > told {
                told = minutes;
                tell(
                    show,
                    format!(
                        "  ! No connection to {name} for {minutes} min: {why}. Trying on, for up to {} min",
                        PERSISTENCE.as_secs() / 60
                    ),
                );
            }
            if !was_connected {
                sleep(Duration::from_secs(1).max(since.elapsed() / 10).min(Duration::from_secs(10))).await;
            }
        }
    }

    async fn go_on(&mut self) -> Attempt<Ending> {
        let show = self.show;
        if self.link.is_none() {
            let machine = self.machine.as_ref().ok_or_else(|| Error::Setup("there is no machine".into()))?;
            let link = Link::open(machine, self.file.as_deref(), &self.project, &self.root).await;
            // What was reached once may well be back later, whatever it says now.
            let link = link.map_err(|trouble| match trouble {
                Trouble::Final(error) if self.seen > 0 || self.options.is_some() => Trouble::Lost(error.to_string()),
                trouble => trouble,
            })?;
            if mem::take(&mut self.is_lost) {
                let to = self.part.as_ref().map(|_| format!(" to {}", self.machine_name())).unwrap_or_default();
                tell(show, format!("  Connected again{to}"));
                self.note(News::Away(false));
            }
            self.link = Some(link);
            crate::mark("connected");
        }
        if self.finished.is_none() {
            if self.is_ordered {
                self.follow().await?;
            } else {
                self.send_files().await?;
                self.order().await?;
            }
            self.listen().await?;
        }
        if self.part.as_ref().is_some_and(|part| part.is_given_up) {
            return Ok(Ending::Stopped);
        }
        let home = self.part.as_ref().map(|part| Arc::clone(&part.home));
        if let Some(home) = home {
            let mut changed = home.lock().await;
            self.sent.extend(changed.clone());
            let before = self.sent.clone();
            if let Some(part) = &mut self.part {
                part.changed.clone_from(&changed);
            }
            self.bring_home().await?;
            changed.extend(
                self.sent.iter().filter(|(path, hash)| before.get(*path) != Some(*hash)).map(|(p, h)| (p.clone(), h.clone())),
            );
        } else {
            self.bring_home().await?;
        }
        crate::mark("results here");
        let ending = match self.finished.clone() {
            Some(Ok(true)) => return Ok(Ending::Passed),
            Some(Ok(false)) => Ok(Ending::Failed),
            Some(Err(problem)) => {
                let mut problem = self.link()?.folders.home(&problem);
                // It has the paths from here, but it is the disk of the machine that is full.
                if problem.contains("(os error") {
                    problem = format!("{}: {problem}", self.machine_name());
                }
                self.heard += &problem;
                Err(Trouble::Final(Error::Setup(problem)))
            }
            None => return Err(Trouble::Lost("it ended too early".to_owned())),
        };
        self.give_hints()?;
        ending
    }

    fn note(&self, news: News) {
        if let Some(part) = &self.part {
            part.tell(news);
        }
    }

    fn link(&mut self) -> Attempt<&mut Link> {
        self.link.as_mut().ok_or_else(|| Trouble::Lost("it is gone".to_owned()))
    }

    async fn send_files(&mut self) -> Attempt<()> {
        if let Some(tells) = self.tells.clone() {
            self.link()?.send(&Order::Pack(tells), &[]).await?;
        }
        let show = self.show;
        let root = self.root.clone();
        let listing = tokio::task::spawn_blocking(move || Ok::<_, Error>((list(&root)?, scripts_that_stay(&root))));
        let (mut listing, scripts) = listing.await.map_err(|error| Error::Setup(error.to_string()))??;
        if let Some(options) = &mut self.options {
            options.kept_back = scripts;
        }
        crate::mark("files listed");
        let secrets = listing.secrets;
        for path in &listing.unnamed {
            tell(show, format!("  ! {path} stays on this computer, as its name is not UTF-8. Rename it to send it"));
        }
        if self.options.as_ref().is_some_and(|options| options.last_failed) {
            listing.entries.extend(self.last_runs());
        }
        let name = self.machine_name().to_owned();
        if let Some(why) = self.link()?.hello.room.and_then(too_little) {
            tell(show, format!("  ! {name}: {why}"));
        }
        let root = self.root.clone();
        let entries = listing.entries;
        self.sent = entries.iter().map(|entry| (entry.path.clone(), entry.hash.clone())).collect();
        let link = self.link()?;
        link.send(&Order::Files(entries.clone()), &[]).await?;
        let wants = loop {
            match link.next().await? {
                (Answer::Wants(wants), _) => break wants,
                (Answer::Waits {}, _) => {
                    tell(
                        show,
                        format!(
                            "  Waiting for another run of this project on {name}; `everytest attach` shows it, and ending this only ends the waiting"
                        ),
                    );
                }
                _ => {}
            }
        };
        crate::mark("files compared there");
        let there = link.folders.away(&root);
        if !secrets.is_empty() {
            tell(
                show,
                format!(
                    "  ! Not sent, as they look like secrets and are not in Git: {}. If tests need one, copy it to {there} on {name}",
                    some(&secrets)
                ),
            );
        }
        if wants.len() >= MANY {
            tell(show, format!("  Sending {} files to {name}", wants.len()));
        }
        for index in wants {
            let Some(entry) = entries.get(index) else { continue };
            let failed = |source| Error::Io { context: format!("cannot read {}", entry.path), source };
            let mut pieces = Pieces::of(&root, &entry.path).map_err(failed)?;
            loop {
                let (packed, is_more) = pieces.next().map_err(failed)?;
                link.add(&Order::Content { index, bytes: packed.len(), is_more }, &packed).await?;
                if !is_more {
                    break;
                }
            }
        }
        crate::mark("files written");
        Ok(())
    }

    /// What says which tests failed last, though Git ignores it.
    fn last_runs(&self) -> Vec<Entry> {
        let config = self.options.as_ref().and_then(|options| options.config.as_ref()?.parent());
        let folders = [Some(self.directory.clone()), config.map(|config| self.directory.join(config))];
        let files = folders.iter().flatten().filter_map(|folder| {
            let file = folder.join(LAST_RUN).canonicalize().ok()?;
            let parts =
                file.strip_prefix(&self.root).ok()?.components().map(|part| part.as_os_str().to_string_lossy().into_owned());
            entry(&self.root, parts.collect::<Vec<_>>().join("/")).ok()?
        });
        let mut files: Vec<_> = files.collect();
        files.dedup();
        files
    }

    async fn order(&mut self) -> Attempt<()> {
        self.open_app().await?;
        let mut options = self.options.clone().unwrap_or_default();
        options.env = seen(&options.env, &self.given);
        if !self.is_apart || self.is_afar {
            options.env.insert("EVERYTEST_ON".to_owned(), self.on.clone());
        }
        if let Some(reference) = &options.only_changed {
            options.changed = Some(changed_since(reference, &self.directory)?);
        }
        let bad = |error: serde_json::Error| Trouble::Final(Error::Setup(error.to_string()));
        let mut value = serde_json::to_value(&options).map_err(bad)?;
        let link = self.link()?;
        link.folders.value_away(&mut value);
        let options = Box::new(serde_json::from_value(value).map_err(bad)?);
        self.remember();
        if let Some(part) = &mut self.part {
            part.start_again();
        }
        // From here on it may run, even if the connection breaks right now.
        self.is_ordered = true;
        let order = Order::Run { run: self.name.clone(), from: self.seen, options, tells: self.tells.clone() };
        let sent = self.link()?.send(&order, &[]).await;
        crate::mark("run ordered");
        sent
    }

    /// Leaves for `attach` what it has to know.
    fn remember(&self) {
        if self.part.is_some() {
            return;
        }
        let begun = Begun {
            on: self.address.clone(),
            machine: self.machine_name().to_owned(),
            run: self.name.clone(),
            config: self.config.clone(),
            overrides: self.overrides.clone(),
            sent: self.sent.clone(),
        };
        if let Some(file) = begun_file(&self.directory).filter(|_| !self.is_apart) {
            let _ = file.parent().map(fs::create_dir_all);
            let _ = serde_json::to_vec(&begun).map(|text| fs::write(file, text));
        }
    }

    /// Reads the config here while the tests run there, as the word of the machine is not enough to write files.
    fn read_leaves(&mut self) {
        let directory = unprefixed(&self.directory);
        let mut options = self.options.clone().unwrap_or_else(|| Options {
            config: self.config.clone(),
            overrides: self.overrides.clone(),
            env: env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?))).collect(),
            ..Options::default()
        });
        options.env.insert("EVERYTEST_ON".to_owned(), self.on.clone());
        self.reading = Some(tokio::spawn(async move { Engine::new(directory)?.would_leave(options).await }));
    }

    /// Where a run may leave something, whatever Git says. The usual folders if the config cannot be read here.
    async fn leaves(&mut self) -> Vec<PathBuf> {
        let Some(reading) = self.reading.take() else { return self.leaves.clone() };
        let read = timeout(READING, reading).await.ok().and_then(|read| read.ok()?.ok());
        let directory = unprefixed(&self.directory);
        let mut leaves = read.unwrap_or_else(|| {
            let config = self.config.as_ref().and_then(|config| directory.join(config).parent().map(Path::to_owned));
            let folders = [Some(directory.clone()), config];
            let usual = ["test-results", "playwright-report", LAST_RUN];
            let mut usual: Vec<_> = folders.iter().flatten().flat_map(|folder| usual.map(|name| folder.join(name))).collect();
            usual.extend(self.overrides["outputDir"].as_str().map(|folder| directory.join(folder)));
            usual
        });
        // A folder with the whole project in it says nothing.
        leaves.retain(|leaf| !directory.starts_with(leaf));
        self.leaves.clone_from(&leaves);
        leaves
    }

    /// The hash of a file here.
    fn here(&self, path: &str) -> Option<String> {
        place(&self.root, path).ok().and_then(|_| entry(&self.root, path.to_owned()).ok()?).map(|here| here.hash)
    }

    /// Whether a file from there may be written: it is new, as it was sent, or from an earlier run.
    fn is_free(&self, path: &str, left: Left) -> bool {
        if !is_as_named(&self.root.join(path)) {
            tell(self.show, format!("  ! Not brought back from {}: {path} has another name here", self.machine_name()));
            return false;
        }
        let was = self.sent.get(path);
        let is_free = (left != Left::Changed && was.is_none()) || self.here(path).as_ref() == was;
        if !is_free {
            tell(self.show, format!("  ! {path} was changed here and by the tests; yours was kept"));
        }
        is_free
    }

    /// Opens the ports of the app there.
    async fn open_app(&mut self) -> Attempt<()> {
        if self.app.is_empty() {
            return Ok(());
        }
        let places: HashMap<u16, String> =
            self.app.iter().filter_map(|place| Some((place.rsplit_once(':')?.1.parse().ok()?, place.clone()))).collect();
        let (show, name, is_apart) = (self.show, self.machine_name().to_owned(), self.is_apart);
        let link = self.link()?;
        let sign = if is_apart {
            let word = new_name();
            let signed = sign(word.clone()).await;
            let (port, saying) = signed.map_err(|source| Error::Io { context: "there is no free port".to_owned(), source })?;
            link.saying = Some(saying);
            Some((port, word))
        } else {
            None
        };
        let ports: Vec<u16> = places.keys().copied().collect();
        let near = if is_apart { link.ends.reach(&ports).await } else { HashMap::new() };
        link.send(&Order::Open { ports, sign, near }, &[]).await?;
        let (sender, pieces) = mpsc::channel(16);
        let tunnel = Tunnel::new(places, sender);
        let unsure = loop {
            match link.next().await? {
                (Answer::Open(unsure), _) => break unsure,
                // Who waited for the port may be through it before the answer is.
                (Answer::App(piece), bytes) => tunnel.take(piece, bytes),
                _ => {}
            }
        };
        link.app = Some(tunnel);
        self.pieces = Some(pieces);
        for port in unsure {
            tell(
                show,
                format!(
                    "  ! [::1]:{port} on {name} was in use already, so http://localhost:{port} may be another app there. 127.0.0.1 is yours"
                ),
            );
        }
        Ok(())
    }

    /// Picks up a run that may have begun, and starts it if it never did.
    async fn follow(&mut self) -> Attempt<()> {
        if let Some(part) = &mut self.part {
            part.start_again();
        }
        self.open_app().await?;
        let order = Order::Follow { run: self.name.clone(), from: self.seen };
        self.link()?.send(&order, &[]).await
    }

    /// Shows what the run says until it is over.
    async fn listen(&mut self) -> Attempt<()> {
        while self.finished.is_none() {
            let answer = match (&mut self.part, &mut self.link, &mut self.pieces) {
                (Some(part), Some(link), _) if !part.is_given_up => {
                    if let Some(order) = part.next(&self.name) {
                        link.send(&order, &[]).await?;
                    }
                    tokio::select! {
                        answer = link.next() => answer?,
                        goes_on = part.wait() => {
                            if !goes_on {
                                link.send(&Order::Stop { run: self.name.clone() }, &[]).await?;
                            }
                            continue;
                        }
                    }
                }
                (_, Some(link), Some(pieces)) => tokio::select! {
                    answer = link.next() => answer?,
                    Some((piece, bytes)) = pieces.recv() => {
                        link.send(&Order::App(piece), &bytes).await?;
                        continue;
                    }
                },
                _ => self.link()?.next().await?,
            };
            match answer {
                (Answer::App(piece), bytes) => {
                    if let Some(tunnel) = &self.link()?.app {
                        tunnel.take(piece, bytes);
                    }
                }
                (Answer::Reply(mut reply), _) => {
                    self.link()?.folders.value_home(&mut reply);
                    self.seen += 1;
                    if self.seen == 1 {
                        crate::mark("first answer");
                    }
                    if self.breaks.contains(&self.seen) {
                        self.link()?.ends.sever();
                    }
                    match serde_json::from_value(reply) {
                        Ok(Reply::Output(output)) => {
                            if let Output::Out(text) | Output::Err(text) = &output
                                && self.heard.len() < HEARD
                            {
                                self.heard += text;
                            }
                            (self.show)(output);
                        }
                        Ok(Reply::Finished(outcome)) => {
                            crate::mark("finished");
                            self.finished = Some(outcome);
                        }
                        _ => {}
                    }
                }
                (Answer::Unknown {}, _) if self.seen == 0 && self.options.is_some() => {
                    // The order never arrived.
                    self.send_files().await?;
                    self.order().await?;
                }
                (Answer::Unknown {}, _) => {
                    let name = self.machine_name();
                    return Err(Error::Setup(format!("{name} no longer knows this run")).into());
                }
                _ => {}
            }
        }
        Ok(())
    }

    async fn stop(&mut self) -> Attempt<()> {
        if self.link.is_none() {
            let machine = self.machine.as_ref().ok_or_else(|| Error::Setup("there is no machine".into()))?;
            self.link = Some(Link::open(machine, self.file.as_deref(), &self.project, &self.root).await?);
            self.follow().await?;
        }
        let order = Order::Stop { run: self.name.clone() };
        self.link()?.send(&order, &[]).await?;
        self.listen().await
    }

    /// Fetches what the run left: reports, traces and pictures, and files that tests changed.
    async fn bring_home(&mut self) -> Attempt<()> {
        let show = self.show;
        let order = Order::Results { run: self.name.clone() };
        self.link()?.send(&order, &[]).await?;
        let results = loop {
            if let (Answer::Results(results), _) = self.link()?.next().await? {
                break results;
            }
        };
        let leaves = if results.is_empty() { Vec::new() } else { self.leaves().await };
        let root = unprefixed(&self.root);
        let (mut changed, mut others) = (Vec::new(), Vec::new());
        let runs = format!("{}/", self.project.directory).trim_start_matches('/').to_owned() + RUNS + "/";
        for result in &results {
            if let Err(error) = place(&self.root, &result.path) {
                tell(show, format!("  ! Not brought back from {}: {error}", self.machine_name()));
                continue;
            }
            if let Some((folder, _)) = record(&result.path) {
                // Several machines have one record, which is made here. That of a run to look at is with who began it.
                let is_ours = self.part.is_none() && self.project.joins.is_none();
                if is_ours && folder.rsplit_once('/').is_some_and(|(all, _)| runs.strip_suffix('/') == Some(all)) {
                    others.push((result, Left::Record));
                }
                continue;
            }
            match kind_of(&root.join(&result.path), &leaves) {
                Left::Changed => changed.push(result),
                left => others.push((result, left)),
            }
        }
        let ignored = ignored(&self.root, &changed.iter().map(|result| result.path.as_str()).collect::<Vec<_>>());
        let (stay, mut changed): (Vec<_>, Vec<_>) = changed.into_iter().partition(|result| {
            ignored.contains(&result.path) || is_private(&result.path) && !self.sent.contains_key(&result.path)
        });
        let stay: Vec<_> = stay.iter().filter(|result| result.left != Left::Changed).map(|result| result.path.clone()).collect();
        if !stay.is_empty() {
            tell(
                show,
                format!(
                    "  ! Not brought back, as Git ignores them and the config here names no such place for results: {}",
                    some(&stay)
                ),
            );
        }
        if self.project.joins.is_some() && !changed.is_empty() {
            let names: Vec<_> = changed.drain(..).map(|result| result.path.clone()).collect();
            tell(
                show,
                format!("  Tests on {} changed files, which stay as they are here: {}", self.machine_name(), some(&names)),
            );
        }
        let mut wanted = HashMap::new();
        let mut twice = Vec::new();
        for (result, left) in others.into_iter().chain(changed.into_iter().map(|result| (result, Left::Changed))) {
            if self.here(&result.path).as_ref() == Some(&result.hash) {
                continue;
            }
            match &self.part {
                // The report is made here.
                Some(_) if left == Left::Report => continue,
                Some(part) if part.changed.contains_key(&result.path) => {
                    twice.push(result.path.clone());
                    continue;
                }
                _ => {}
            }
            if self.is_free(&result.path, left) {
                wanted.insert(result.path.clone(), (left, result.hash.clone()));
            }
        }
        if !twice.is_empty() {
            let name = self.machine_name();
            tell(
                show,
                format!("  ! Not brought back from {name}, as another machine changed them differently: {}", some(&twice)),
            );
        }
        let (mut brought, mut is_known) = (Vec::new(), true);
        let mut kept = if wanted.values().any(|(left, _)| *left == Left::Record) { self.expect_record().await } else { None };
        // What had come of a record went with its arrival.
        let goes_on = |path: &str, hash: &str| wanted.get(path).is_some_and(|(left, now)| now == hash && *left != Left::Record);
        self.arriving.take_if(|(path, hash, _)| !goes_on(path, hash));
        let begun = self.arriving.as_ref().map(|(path, _, draft)| (path.clone(), draft.size()));
        let (first, from) = begun.unzip();
        let others = wanted.keys().filter(|path| Some(*path) != first.as_ref()).cloned();
        let paths = first.iter().cloned().chain(others).collect();
        self.link()?.send(&Order::Fetch { paths, from: from.unwrap_or_default() }, &[]).await?;
        let (mut came, mut size) = (Instant::now(), 0);
        while !wanted.is_empty() {
            let answer = timeout_at(came + ARRIVING, self.link()?.next()).await;
            let Ok(answer) = answer else {
                let name = self.machine_name();
                return Err(Error::Setup(format!(
                    "{name} said what the run left, and does not send it: {}",
                    some(&wanted.into_keys().collect::<Vec<_>>())
                ))
                .into());
            };
            let (Answer::Content { path, bytes: length, is_more }, bytes) = answer? else { continue };
            let Some((left, hash)) = wanted.get(&path).cloned() else { continue };
            came = Instant::now();
            if !is_more || length == 0 {
                wanted.remove(&path);
            }
            let begun = self.arriving.take().filter(|(of, ..)| *of == path).map(|(.., draft)| draft);
            if length == 0 {
                continue;
            }
            let before = begun.as_ref().map_or(0, Draft::size);
            let to = match (&kept, left) {
                (Some((arrival, _)), Left::Record) => path.replacen(&runs, &format!("{runs}{}/", arrival.name()), 1),
                (None, Left::Record) => {
                    wanted.remove(&path);
                    continue;
                }
                _ => path.clone(),
            };
            let draft =
                begun.map_or_else(|| Draft::new(&self.root, &to), Ok).and_then(|mut draft| draft.add(&bytes).map(|()| draft));
            let mut draft = match draft {
                Ok(draft) => draft,
                Err(error) => {
                    tell(show, format!("  ! cannot write {path}: {error}"));
                    wanted.remove(&path);
                    if left == Left::Record {
                        kept = None;
                    }
                    continue;
                }
            };
            size += draft.size() - before;
            if size > ALL {
                let name = self.machine_name();
                return Err(
                    Error::Setup(format!("{name} sends more than {} GB of results, so the rest stays there", ALL >> 30)).into()
                );
            }
            if is_more {
                self.arriving = Some((path, hash, draft));
                continue;
            }
            let folders = &self.link()?.folders;
            let ready = match (left, &kept) {
                (Left::Report, _) => draft.rewrite(|text| folders.file_home(text)),
                (Left::Record, Some((_, run))) if record(&path).is_some_and(|(_, file)| file == EVENTS) => {
                    draft.rewrite(|text| as_run_here(folders.file_home(text), run))
                }
                _ => Ok(()),
            };
            let hash = ready.and_then(|()| draft.hash());
            // It may have taken a while, so this is the last thing before.
            if !self.is_free(&path, left) {
                continue;
            }
            let written = hash.and_then(|hash| draft.put(kind_here(&self.root.join(&path))).map(|()| hash));
            let hash = match written {
                Ok(hash) => hash,
                Err(error) => {
                    tell(show, format!("  ! cannot write {path}: {error}"));
                    if left == Left::Record {
                        kept = None;
                    }
                    continue;
                }
            };
            if left == Left::Changed || self.sent.contains_key(&path) {
                self.sent.insert(path.clone(), hash);
                is_known = false;
            }
            if left == Left::Changed {
                brought.push(path);
            }
        }
        if let Some(Err(error)) = kept.map(|(arrival, _)| arrival.finish()) {
            tell(show, format!("  ! cannot keep the run in {RUNS}: {error}"));
        }
        if !brought.is_empty() {
            brought.sort();
            tell(
                show,
                format!("  Tests on {} changed files, and so they are changed here: {}", self.machine_name(), some(&brought)),
            );
        }
        if !is_known {
            let begun = begun_file(&self.directory).and_then(|file| serde_json::from_slice::<Begun>(&fs::read(file).ok()?).ok());
            if begun.is_some_and(|begun| begun.run == self.name) {
                self.remember();
            }
        }
        Ok(())
    }

    /// Makes room for what was kept of the run, and says what is known of it here.
    async fn expect_record(&mut self) -> Option<(Arrival, event::Run)> {
        let env = self.options.as_ref().map(|options| options.env.clone()).unwrap_or_default();
        let mut run = describe(self.directory.clone(), env).await;
        run.on = (!self.is_apart || self.is_afar).then(|| self.on.clone());
        run.place.clone_from(&self.place);
        if run.on.is_some() {
            run.machine = None;
        }
        let arrival = Arrival::begin(&self.directory, &new_name());
        arrival.map_err(|error| tell(self.show, format!("  ! cannot keep the run in {RUNS}: {error}"))).ok().map(|it| (it, run))
    }

    /// Says what tests may have missed there, if it looks as if they did.
    fn give_hints(&mut self) -> Attempt<()> {
        let show = self.show;
        if self.options.is_none() {
            return Ok(());
        }
        let name = self.machine_name().to_owned();
        let root = self.root.clone();
        let there = self.link()?.folders.away(&root);
        let known: HashSet<String> = self.link()?.hello.variables.iter().cloned().collect();
        let is_named = |path: &str| names(&self.heard, path);
        let stays = stays(&self.root);
        for path in stays.iter().filter(|path| !path.ends_with('/') && is_named(path)) {
            tell(
                show,
                format!("  ! {path} stays on this computer, as Git ignores it. If tests need it, copy it to {there} on {name}"),
            );
        }
        if let Some(packages) = stays.iter().find(|path| path.ends_with("node_modules/"))
            && ["Cannot find package", "Cannot find module"].iter().any(|text| self.heard.contains(text))
        {
            let folder = packages.trim_end_matches("node_modules/");
            if self.tells.is_some() {
                let place = "in a `node_modules` of the home directory, or in the image if they have one";
                tell(show, format!("  ! Packages are not sent. The machines of the server have to have them: {place}"));
                return Ok(());
            }
            if self.is_apart {
                tell(
                    show,
                    "  ! Packages are not copied into the sandbox; `setup` in everytest.yml can install them, like `run: npm ci`"
                        .to_owned(),
                );
                return Ok(());
            }
            tell(
                show,
                format!(
                    "  ! Packages are not sent, as those of one system do not run on another. Install them once on {name}, in {there}/{folder}"
                ),
            );
        }
        if self.heard.contains("cannot start Node") {
            tell(show, format!("  ! Node is not on {name}, or the login shell there does not find it"));
        }
        if self.heard.contains("this needs Node.js") {
            tell(
                show,
                format!(
                    "  ! That is Node on {name}. EVERYTEST_NODE is not sent: set it there, in the profile of the login shell, or install a newer one"
                ),
            );
        }
        let missing: BTreeSet<String> = self.variables_used().into_iter().filter(|variable| !known.contains(variable)).collect();
        if !missing.is_empty() {
            let missing = missing.into_iter().collect::<Vec<_>>().join(", ");
            if self.is_apart {
                tell(
                    show,
                    format!(
                        "  ! The project reads {missing}, which the sandbox does not have. `secrets` in everytest.yml lets it in"
                    ),
                );
            } else {
                tell(
                    show,
                    format!(
                        "  ! Set here and not on {name}, though the project reads it: {missing}. Variables are not sent. Set it there, in the profile of the login shell"
                    ),
                );
            }
        }
        Ok(())
    }

    /// The variables that are set here, do not travel, and are read by the project's own code.
    fn variables_used(&self) -> HashSet<String> {
        let given = self.options.as_ref().map(|options| &options.env);
        let entries = list(&self.root).map(|listing| listing.entries).unwrap_or_default();
        let is_code = |path: &str| [".ts", ".js", ".mjs", ".cjs", ".tsx", ".mts", ".cts"].iter().any(|end| path.ends_with(end));
        let mut used = HashSet::new();
        for entry in entries.iter().filter(|entry| is_code(&entry.path)) {
            let Ok(text) = fs::read_to_string(self.root.join(&entry.path)) else { continue };
            // It may be read as `process.env.NAME`, `process.env['NAME']` or `const { NAME } = process.env`.
            if text.contains("process.env") {
                let names = given.into_iter().flat_map(|given| given.keys());
                let is_new = |name: &&String| !is_told(name) && !self.given.contains_key(*name) && names_word(&text, name);
                used.extend(names.filter(is_new).cloned());
            }
        }
        used
    }
}

/// Asks for the commands of all machines at once: another one may answer the next time, and in CI nobody can be asked.
pub fn agree_to_commands(machines: &[Machine], by: &Path) -> Result<()> {
    if env::var_os("CI").is_some() {
        return Ok(());
    }
    let commands = machines.iter().filter_map(|machine| match &machine.connection {
        Connection::Command(command) => Some(Named { name: command, content: command.as_bytes(), by }),
        Connection::Plugin { .. } | Connection::Afar { .. } => None,
    });
    let commands: Vec<_> = commands.collect();
    trust::agree_to_all(&commands)?;
    commands.iter().try_for_each(|command| trust::lock(command, None))
}

/// The first of these names, and how many more there are.
fn some(names: &[String]) -> String {
    let more = names.len().saturating_sub(NAMED);
    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
    names[..names.len().min(NAMED)].join(", ") + &more
}

/// A path the way configs have it, without what Windows puts before a canonical one.
fn unprefixed(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\"))
}

/// Whether a text names a file, and not something that ends like it, as `process.env` does with `.env`.
fn names(text: &str, path: &str) -> bool {
    text.match_indices(path).any(|(at, _)| !text[..at].ends_with(|before: char| before.is_alphanumeric()))
}

/// Whether a text has this word.
fn names_word(text: &str, word: &str) -> bool {
    let is_part = |next: char| next.is_alphanumeric() || next == '_' || next == '$';
    text.match_indices(word).any(|(at, _)| !text[..at].ends_with(is_part) && !text[at + word.len()..].starts_with(is_part))
}

/// Finds out how to start programs on a machine, once the user agreed to what that runs here.
pub async fn way(machine: &Machine, file: Option<&Path>) -> Result<Way> {
    let folder = file.and_then(Path::parent).map(Path::to_owned).unwrap_or_else(|| env::current_dir().unwrap_or_default());
    match &machine.connection {
        Connection::Command(command) => {
            if let Some(by) = file {
                let named = Named { name: command, content: command.as_bytes(), by };
                trust::agree(&named)?;
                trust::lock(&named, None)?;
            }
            Ok(Way::Command(command.clone()))
        }
        Connection::Afar { plugin: name, on, file, .. } => {
            let way = Box::pin(way(on, file.as_deref())).await?;
            let plugin = start_afar(&way, on, name).await.map_err(|trouble| match trouble {
                Trouble::Lost(why) => Error::Setup(why),
                Trouble::Final(error) | Trouble::Refused(error) => error,
            })?;
            let target = accepted(&plugin, name, target(machine, Path::new("."))).await?;
            Ok(Way::Plugin { plugin: Arc::new(plugin), target: Arc::new(target), is_here: false })
        }
        Connection::Plugin { plugin: name, .. } => {
            let program =
                locate(name, &folder).ok_or_else(|| Error::Setup(format!("there is no plugin \"{name}\" to connect with")))?;
            // An address on the command line was typed by the user.
            let by = file.filter(|_| !is_ours(&program));
            let content = if by.is_some() { content(name, &folder, &program) } else { Ok(Vec::new()) };
            let content =
                content.map_err(|source| Error::Io { context: format!("cannot read {}", program.display()), source })?;
            let named = by.map(|by| Named { name, content: &content, by });
            named.as_ref().map_or(Ok(()), trust::agree)?;
            let plugin = Plugin::start(&program, name).await?;
            if !is(&plugin, KIND) {
                return Err(Error::Setup(format!("the plugin {name} is no connection: its `kinds` do not have \"{KIND}\"")));
            }
            let target = accepted(&plugin, name, target(machine, &folder)).await?;
            if let Some(named) = &named {
                trust::lock(named, Some(&plugin.manifest.version))?;
            }
            Ok(Way::Plugin { plugin: Arc::new(plugin), target: Arc::new(target), is_here: true })
        }
    }
}

/// The target as the plugin gets it, if it knows all its options.
async fn accepted(plugin: &Plugin, name: &str, mut target: Target) -> Result<Target> {
    plugin.manifest.accepts(target.options.keys()).map_err(|error| Error::Setup(format!("the plugin {name}: {error}")))?;
    // No run has begun yet, so nothing that is printed has a value in it.
    let filled = keeper::fill(&mut target.options, &env::vars().collect(), |_| {}).await;
    filled.map_err(|problem| Error::Setup(format!("the plugin {name}: {problem}")))?;
    Ok(target)
}

/// Starts the plugin `name` on the machine `on`. It ends with the connection.
async fn start_afar(way: &Way, on: &Machine, name: &str) -> Attempt<Plugin> {
    let say = |text: String| eprintln!("  {text}");
    let Agent { mut reader, stream: Stream { mut writer, told, ends, .. }, .. } =
        launch::launch(way, &on.name, on.is_windows, Act::Plugin, &say).await?;
    let lost = |said: String| {
        let said = if said.is_empty() { told.text() } else { said };
        Trouble::Lost(format!("the connection to {} is gone: {said}", on.name))
    };
    let mut answer = String::new();
    let asked = async {
        writer.write_all(format!("{name}\n").as_bytes()).await?;
        writer.flush().await?;
        reader.read_line(&mut answer).await
    };
    timeout(PATIENCE, asked).await.map_err(|_| lost("it says nothing".into()))?.map_err(|error| lost(error.to_string()))?;
    let problem = serde_json::from_str::<Option<String>>(&answer).map_err(|_| lost(String::new()))?;
    if let Some(problem) = problem {
        return Err(Error::Setup(format!("{} says: {problem}", on.name)).into());
    }
    Ok(Plugin::over(reader, writer, Held::Connection(Box::new(ends)), name).await?)
}

/// A connection to an agent.
struct Link {
    writer: Box<dyn AsyncWrite + Send + Unpin>,
    /// What waits for more, to go with it.
    unsent: Vec<u8>,
    arrives: mpsc::Receiver<(Answer, Vec<u8>)>,
    /// When anything came last.
    heard: Arc<Mutex<Instant>>,
    reading: JoinHandle<()>,
    told: crate::stream::Told,
    /// What the user calls the machine.
    name: String,
    /// The folder of the project here.
    root: PathBuf,
    folders: Folders,
    hello: Hello,
    ends: Ends,
    /// What tests there reach on this computer.
    app: Option<Tunnel>,
    /// What says to a sandbox whether it has the ports of this computer.
    saying: Option<AbortHandle>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.reading.abort();
        if let Some(saying) = &self.saying {
            saying.abort();
        }
    }
}

impl Link {
    async fn open(machine: &Machine, file: Option<&Path>, project: &Project, root: &Path) -> Attempt<Self> {
        let way = way(machine, file).await?;
        Self::through(&way, &machine.name, machine.is_windows, project, root).await
    }

    async fn through(way: &Way, name: &str, is_windows: bool, project: &Project, root: &Path) -> Attempt<Self> {
        let say = |text: String| eprintln!("  {text}");
        let Agent { reader, stream, hello } = launch::launch(way, name, is_windows, Act::Serve, &say).await?;
        let heard = Arc::new(Mutex::new(Instant::now()));
        let (sender, arrives) = mpsc::channel(16);
        let mut reader = BufReader::with_capacity(PIECE, Heard { reader, at: Arc::clone(&heard) });
        let still_heard = Arc::clone(&heard);
        let reading = tokio::spawn(async move {
            let mut line = String::new();
            while let Ok(Some(answer)) = receive::<Answer>(&mut reader, &mut line).await {
                if !matches!(answer.0, Answer::Alive {}) && sender.send(answer).await.is_err() {
                    break;
                }
                // While there was no room, nobody listened.
                *still_heard.lock().unwrap() = Instant::now();
            }
        });
        let mut link = Self {
            writer: stream.writer,
            unsent: Vec::new(),
            arrives,
            heard,
            reading,
            told: stream.told,
            name: name.to_owned(),
            root: root.to_owned(),
            folders: Folders::new(root, root),
            hello,
            ends: stream.ends,
            app: None,
            saying: None,
        };
        link.send(&Order::Project(project.clone()), &[]).await?;
        Ok(link)
    }

    async fn send(&mut self, order: &Order, bytes: &[u8]) -> Attempt<()> {
        self.add(order, bytes).await?;
        self.write(1).await?;
        self.writer.flush().await.map_err(|error| self.lost(&error.to_string()))
    }

    /// Like [`Self::send`], but it may stay here until more comes: on some ways each write is a message of its own, and many
    /// small ones take long.
    async fn add(&mut self, order: &Order, bytes: &[u8]) -> Attempt<()> {
        debug_assert_eq!(order.bytes(), bytes.len());
        serde_json::to_writer(&mut self.unsent, order).map_err(|error| Error::Setup(error.to_string()))?;
        self.unsent.push(b'\n');
        self.unsent.extend(bytes);
        self.write(PIECE).await
    }

    /// Writes what waits here, except for a rest of less than `least`.
    async fn write(&mut self, least: usize) -> Attempt<()> {
        let unsent = std::mem::take(&mut self.unsent);
        let mut pieces = unsent.chunks(PIECE).peekable();
        while let Some(piece) = pieces.next_if(|piece| piece.len() >= least) {
            match timeout(PATIENCE, self.writer.write_all(piece)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => return Err(self.lost(&error.to_string())),
                Err(_) => return Err(self.lost("nothing gets through")),
            }
        }
        self.unsent = pieces.flatten().copied().collect();
        Ok(())
    }

    async fn next(&mut self) -> Attempt<(Answer, Vec<u8>)> {
        loop {
            let deadline = *self.heard.lock().unwrap() + SILENCE;
            match timeout_at(deadline, self.arrives.recv()).await {
                Ok(Some((Answer::Problem(problem), _))) => return Err(Error::Setup(format!("{}: {problem}", self.name)).into()),
                Ok(Some((Answer::Here(there), _))) => self.folders = Folders::new(&self.root, &there),
                Ok(Some(answer)) => return Ok(answer),
                Ok(None) => {
                    sleep(Duration::from_millis(100)).await;
                    return Err(self.lost("it ended"));
                }
                // Something large may be arriving.
                Err(_) if self.heard.lock().unwrap().elapsed() < SILENCE => {}
                Err(_) => return Err(self.lost(&format!("nothing came for {} s", SILENCE.as_secs()))),
            }
        }
    }

    /// The reason, in the words of whatever connects if it has some.
    fn lost(&self, why: &str) -> Trouble {
        let told = self.told.text();
        // It goes into the middle of a sentence.
        Trouble::Lost(if told.is_empty() { why } else { &told }.trim_end_matches('.').to_owned())
    }
}

/// Notes when something arrives.
struct Heard<R> {
    reader: R,
    at: Arc<Mutex<Instant>>,
}

impl<R: AsyncRead + Unpin> AsyncRead for Heard<R> {
    fn poll_read(mut self: Pin<&mut Self>, context: &mut Context<'_>, buffer: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let read = Pin::new(&mut self.reader).poll_read(context, buffer);
        if read.is_ready() {
            *self.at.lock().unwrap() = Instant::now();
        }
        read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_a_file_or_a_variable_from_a_part_of_another() {
        assert!(names("open '.env'", ".env") && names("in /home/ci/shop/.env", ".env") && !names("process.env.URL", ".env"));
        for text in ["process.env.URL;", "process.env['URL']", "const { URL } = process.env"] {
            assert!(names_word(text, "URL"), "{text}");
        }
        assert!(!names_word("process.env.API_URL", "URL") && !names_word("process.env.URLS", "URL"));
    }
}
