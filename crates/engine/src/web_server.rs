//! The servers a config asks for: started before the tests, stopped after them.

use std::{
    collections::{HashMap, VecDeque},
    error::Error as _,
    fs,
    net::IpAddr,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use reqwest::{Client, StatusCode, Url, redirect::Policy};
use serde::Deserialize;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpStream, lookup_host},
    process::{Child, Command},
    sync::mpsc,
    task::JoinSet,
    time::{Instant, sleep, timeout},
};

#[cfg(windows)]
use windows::Win32::{
    Foundation::HANDLE,
    System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
    },
};

use crate::{
    Error, Result,
    ground::Server,
    output::{Console, Output},
    starting,
};

#[derive(Debug, Clone, Default, Deserialize)]
pub struct WebServer {
    command: String,
    cwd: PathBuf,
    url: Option<String>,
    /// Whether an open port is enough. Otherwise the URL has to answer.
    by_port: bool,
    ignore_https_errors: bool,
    reuse: bool,
    timeout: u64,
    /// All variables of the server.
    env: HashMap<String, String>,
    name: Option<String>,
    prints_out: bool,
    prints_err: bool,
    /// What the server prints once it is ready, on each of its outputs.
    out_when_ready: Option<Pattern>,
    err_when_ready: Option<Pattern>,
    /// How the server is asked to end. Without it, it is ended at once.
    shutdown: Option<Shutdown>,
    /// Whether what to do about an address in use is said for `everytest.yml`.
    #[serde(skip)]
    is_of_ground: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct Shutdown {
    signal: Ending,
    /// Milliseconds until it is ended after all; 0 for never.
    timeout: u64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
enum Ending {
    #[serde(rename = "SIGINT")]
    Interrupt,
    #[serde(rename = "SIGTERM")]
    Terminate,
    #[serde(skip)]
    Kill,
}

#[derive(Debug, Clone, Deserialize)]
struct Pattern {
    source: String,
    flags: String,
}

impl Pattern {
    fn compile(&self) -> Result<regress::Regex> {
        let flags: String = self.flags.chars().filter(|flag| !matches!(flag, 'g' | 'y' | 'd')).collect();
        regress::Regex::with_flags(&self.source, flags.as_str())
            .map_err(|error| Error::Setup(format!("the `wait` of a web server: {error}")))
    }
}

/// The variables that what a server printed gives to the tests.
type Told = HashMap<String, String>;
/// The last lines of a server that nobody was shown.
type Unshown = Arc<Mutex<VecDeque<String>>>;
/// Whether a text goes to our output or to that for errors.
type Kind = fn(String) -> Output;

/// A started server; dropping it stops the whole process group.
pub struct Running {
    server: WebServer,
    process: Child,
    #[cfg(windows)]
    job: Group,
    printing: JoinSet<()>,
    address: Option<String>,
    shutdown: Option<Shutdown>,
    pub told: Told,
}

impl Drop for Running {
    fn drop(&mut self) {
        end(&self.group(), self.shutdown.as_ref().map_or(Ending::Kill, |shutdown| shutdown.signal));
    }
}

/// The shell and what it started. The id is that of the shell, as long as it runs.
#[cfg(unix)]
type Group = Option<u32>;
/// The shell and what it started. They end with the last handle, also when we are killed.
#[cfg(windows)]
type Group = Arc<OwnedHandle>;

#[cfg(unix)]
fn end(group: &Group, ending: Ending) {
    let signal = match ending {
        Ending::Interrupt => libc::SIGINT,
        Ending::Terminate => libc::SIGTERM,
        Ending::Kill => libc::SIGKILL,
    };
    if let Some(group) = group.and_then(|id| i32::try_from(id).ok()) {
        // SAFETY: signals the group a server leads, which we created for it.
        unsafe { libc::killpg(group, signal) };
    }
}

/// Windows has no way to ask programs without a window, so that all are the same.
#[cfg(windows)]
fn end(group: &Group, _: Ending) {
    // SAFETY: the job is open as long as `group` is. It fails only when all of it is already gone.
    let _ = unsafe { TerminateJobObject(HANDLE(group.as_raw_handle()), 1) };
}

/// Puts a shell in a job of its own, before it had time to start anything.
#[cfg(windows)]
fn grouped(shell: &Child) -> std::io::Result<Group> {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let process = shell.raw_handle().ok_or_else(|| std::io::Error::other("it ended at once"))?;
    // SAFETY: the new handle is ours to close, `limits` is what this kind of information is made of, and `shell` keeps
    // the handle of its process open.
    unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
        let to = HANDLE(job.as_raw_handle());
        let size = size_of_val(&limits) as u32;
        SetInformationJobObject(to, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size)?;
        // It fails only when the shell has already ended.
        let _ = AssignProcessToJobObject(to, HANDLE(process));
        Ok(Arc::new(job))
    }
}

/// Ends a process and all it started when it is dropped.
pub struct Tied(Option<Group>);

impl Tied {
    #[cfg(unix)]
    pub fn to(process: &Child) -> std::io::Result<Self> {
        Ok(Self(Some(process.id())))
    }

    #[cfg(windows)]
    pub fn to(process: &Child) -> std::io::Result<Self> {
        grouped(process).map(|group| Self(Some(group)))
    }

    /// Lets go of what still runs.
    pub fn leave(mut self) {
        #[cfg(windows)]
        if let Some(job) = &self.0 {
            let none = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            let size = size_of_val(&none) as u32;
            // SAFETY: the job is open as long as `self` is, and `none` is what this kind of information is made of.
            let _ = unsafe {
                let job = HANDLE(job.as_raw_handle());
                SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const none).cast(), size)
            };
        }
        self.0 = None;
    }
}

impl Drop for Tied {
    fn drop(&mut self) {
        if let Some(group) = &self.0 {
            end(group, Ending::Kill);
        }
    }
}

#[cfg(unix)]
pub fn shell(command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", command]).process_group(0);
    // A script that runs us with `&` ignores the signal for all that it starts, and a shell cannot trap it then.
    // SAFETY: `signal` is async-signal-safe.
    unsafe {
        shell.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            Ok(())
        });
    }
    shell
}

#[cfg(windows)]
pub fn shell(command: &str) -> Command {
    let mut shell = Command::new("cmd");
    // The shell has rules of its own for quotes, and takes off the outer ones.
    shell.args(["/D", "/S", "/C"]).raw_arg(format!("\"{command}\""));
    shell
}

impl Running {
    /// What to say about a server that has ended, though nobody asked it to. A command that only starts one may end.
    pub async fn complaint(&mut self) -> Option<String> {
        let status = self.process.try_wait().ok()??;
        let address = self.address.as_ref()?;
        (!accepts(address).await).then(|| format!("`{}` stopped during the run ({status})", self.server.command))
    }

    #[cfg(unix)]
    fn group(&self) -> Group {
        self.process.id()
    }

    #[cfg(windows)]
    fn group(&self) -> Group {
        Arc::clone(&self.job)
    }

    /// Stops the server and waits until its port is free again.
    pub async fn stop(mut self) {
        const PATIENCE: Duration = Duration::from_secs(5);
        // Once the leader has ended it no longer has an id, but others of its group may go on.
        let group = self.group();
        if let Some(Shutdown { signal: ending, timeout: limit }) = self.shutdown {
            end(&group, ending);
            if limit == 0 {
                self.ended().await;
                return self.printed().await;
            }
            let _ = timeout(Duration::from_millis(limit), self.ended()).await;
        }
        // Some may have closed the port and still be there.
        end(&group, Ending::Kill);
        let _ = timeout(PATIENCE, self.ended()).await;
        self.printed().await;
    }

    /// Waits for the last it printed. A process it left behind can keep the pipes open forever.
    async fn printed(&mut self) {
        let _ = timeout(Duration::from_millis(200), async { while self.printing.join_next().await.is_some() {} }).await;
    }

    /// Starts it anew, as whoever changed it expects.
    pub async fn restart(self, console: Console, color: bool) -> Result<Option<Self>> {
        let server = self.server.clone();
        self.stop().await;
        server.start(console, color, None).await
    }

    pub fn command(&self) -> &str {
        &self.server.command
    }

    pub fn is(&self, server: &WebServer) -> bool {
        self.server.command == server.command && self.server.url == server.url
    }

    /// The command runs in a shell, which may end before the server it started.
    async fn ended(&mut self) {
        let _ = self.process.wait().await;
        if let Some(address) = &self.address {
            while accepts(address).await {
                sleep(Duration::from_millis(5)).await;
            }
        }
    }
}

impl WebServer {
    /// What `everytest.yml` starts.
    pub fn of_ground(server: &Server, folder: &Path, env: &HashMap<String, String>) -> Self {
        let mut env = env.clone();
        env.extend(server.port.map(|port| ("PORT".to_owned(), port.to_string())));
        Self {
            command: server.run.clone(),
            cwd: folder.to_owned(),
            url: Some(server.ready.clone()),
            timeout: server.within,
            env,
            name: Some(server.name.clone()),
            prints_err: true,
            is_of_ground: true,
            ..Self::default()
        }
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// The files of the server with their time and size, leaving out what tools make and the file of the test.
    /// None if there are too many to look at.
    pub fn files(&self, test: &Path) -> Option<HashMap<PathBuf, (SystemTime, u64)>> {
        // Beyond that, looking would take longer than a restart.
        const MOST: usize = 20_000;
        let mut folders = vec![self.cwd.clone()];
        let mut found = HashMap::new();
        let mut seen = 0;
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = entry.file_name();
                if name == "node_modules" || name == "test-results" || name.to_string_lossy().starts_with('.') {
                    continue;
                }
                seen += 1;
                if seen > MOST {
                    return None;
                }
                let (path, Ok(about)) = (entry.path(), entry.metadata()) else { continue };
                if about.is_dir() {
                    folders.push(path);
                } else if path != test
                    && let Ok(modified) = about.modified()
                {
                    found.insert(path, (modified, about.len()));
                }
            }
        }
        Some(found)
    }

    /// Its `host:port`, for a server that another machine reaches through this computer.
    pub fn place(&self) -> Result<String> {
        let Some(url) = &self.url else {
            return Err(Error::Setup(format!("--app-here needs the `url` or `port` of `{}` in `webServer`", self.command)));
        };
        let place = address_of(url)?;
        let host = place.rsplit_once(':').map_or("", |(host, _)| host).trim_matches(['[', ']']);
        if host != "localhost" && !host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()) {
            return Err(Error::Setup(format!("--app-here shows only what runs on this computer, and {url} is not `localhost`")));
        }
        Ok(place)
    }

    /// Starts the server and waits until it is ready; `None` when one already runs. `on` is what the user calls this
    /// machine, if it is not their own.
    pub async fn start(self, console: Console, color: bool, on: Option<String>) -> Result<Option<Running>> {
        let address = self.url.as_deref().map(address_of).transpose()?;
        if let Some(address) = &address
            && accepts(address).await
        {
            if self.reuse {
                if let Some(on) = on {
                    let what = "tests use what answers there, which may be of another project";
                    console.error_line(format_args!(
                        "  ! {address} on {on} was in use already, so `{}` was not started: {what}",
                        self.command
                    ));
                }
                return Ok(None);
            }
            let place = on.map(|on| format!(" on {on}, perhaps by a run of another project")).unwrap_or_default();
            let help = if self.is_of_ground {
                format!(
                    "so `{}` cannot use it. Stop what runs there, or write {{port}} in place of the number, in `run` and in `ready`, for \
                     a port of its own",
                    self.command
                )
            } else {
                "if a failed test still waits there with its server, `everytest stop --all` ends it. If not, stop that server or \
                 set reuseExistingServer"
                    .to_owned()
            };
            return Err(Error::Setup(format!("{address} is already in use{place}; {help}")));
        }
        let mut command = shell(&self.command);
        command
            .current_dir(&self.cwd)
            .env_clear()
            .envs(&self.env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut process = starting::start(&mut command).map_err(Error::io(format!("cannot run `{}`", self.command)))?;
        let (ready, mut is_ready) = mpsc::unbounded_channel();
        let name = self.name.as_deref().unwrap_or("WebServer");
        let prefix = if color { format!("\x1b[2m[{name}]\x1b[22m ") } else { format!("[{name}] ") };
        let unshown = Unshown::default();
        let mut printing = JoinSet::new();
        let waits_for_text = self.out_when_ready.is_some() || self.err_when_ready.is_some();
        if let (Some(out), Some(err)) = (process.stdout.take(), process.stderr.take()) {
            let compile = |pattern: &Option<Pattern>| pattern.as_ref().map(Pattern::compile).transpose();
            let listen = |kind: fn(String) -> Output, prints: bool| {
                (kind, prints.then(|| console.clone()), prefix.clone(), ready.clone(), Arc::clone(&unshown))
            };
            printing.spawn(follow(out, compile(&self.out_when_ready)?, listen(Output::Out, self.prints_out)));
            printing.spawn(follow(err, compile(&self.err_when_ready)?, listen(Output::Err, self.prints_err)));
        }
        let mut running = Running {
            server: self.clone(),
            #[cfg(windows)]
            job: grouped(&process).map_err(Error::io(format!("cannot run `{}`", self.command)))?,
            process,
            printing,
            address: address.clone(),
            shutdown: self.shutdown.clone(),
            told: Told::new(),
        };
        if address.is_none() && !waits_for_text {
            return Ok(Some(running));
        }
        let deadline = Instant::now() + Duration::from_millis(self.timeout);
        let late = |what: &str| format!("`{}` {what} within {}ms", self.command, self.timeout);
        // Whatever comes first: that it answers, or that it says so.
        let problem = loop {
            if let Ok(told) = is_ready.try_recv() {
                running.told = told;
                return Ok(Some(running));
            }
            if let Some(address) = &address {
                match self.answers(address).await {
                    Ok(true) => return Ok(Some(running)),
                    Ok(false) => {}
                    Err(error) => {
                        let cause = error.source().map_or_else(|| error.to_string(), ToString::to_string);
                        break format!(
                            "cannot ask {} whether `{}` is ready: {cause}",
                            self.url.as_deref().unwrap_or(address),
                            self.command
                        );
                    }
                }
            }
            if let Ok(Some(status)) = running.process.try_wait() {
                break format!("`{}` stopped before it was ready ({status})", self.command);
            }
            if Instant::now() > deadline {
                break match &self.url {
                    Some(url) if !self.by_port => late(&format!("did not answer at {url}")),
                    Some(_) => late(&format!("did not listen on {}", address.unwrap_or_default())),
                    None => late("did not print what `wait` looks for"),
                };
            }
            sleep(Duration::from_millis(20)).await;
        };
        running.printed().await;
        let lines: String = unshown.lock().unwrap().iter().map(|line| format!("\n    {line}")).collect();
        Err(Error::Setup(if lines.is_empty() { problem } else { format!("{problem}. It printed:{lines}") }))
    }

    /// Whether the server is there: it listens, and its URL answers with something other than an error.
    async fn answers(&self, address: &str) -> std::result::Result<bool, reqwest::Error> {
        if self.by_port {
            return Ok(serves(address).await);
        }
        if !accepts(address).await {
            return Ok(false);
        }
        let Some(Ok(mut url)) = self.url.as_deref().map(Url::parse) else { return Ok(false) };
        let mut client =
            Client::builder().redirect(Policy::none()).no_proxy().tls_danger_accept_invalid_certs(self.ignore_https_errors);
        // A plain address needs no certificates, and a small container has none.
        if url.scheme() == "http" {
            client = client.tls_certs_only([]);
        }
        let client = client.build()?;
        // A server may take its time for the first page, while it could also end or say that it is ready.
        let ask = async |url: &Url| {
            let answer = timeout(Duration::from_secs(5), client.get(url.clone()).send()).await;
            answer.ok()?.ok().map(|answer| answer.status())
        };
        let mut status = ask(&url).await;
        if status == Some(StatusCode::NOT_FOUND) && url.path() == "/" {
            url.set_path("/index.html");
            status = ask(&url).await;
        }
        Ok(status.is_some_and(|status| (200..404).contains(&status.as_u16())))
    }
}

/// Reads what a server prints, which it could not go on without, and looks for the sign that it is ready.
async fn follow(
    from: impl AsyncRead + Unpin,
    mut pattern: Option<regress::Regex>,
    (kind, console, prefix, ready, unshown): (Kind, Option<Console>, String, mpsc::UnboundedSender<Told>, Unshown),
) {
    const KEPT: usize = 20;
    // Text without an end of line may be all it says.
    const PAUSE: Duration = Duration::from_millis(50);
    let mut reader = BufReader::new(from);
    let (mut line, mut all) = (Vec::new(), String::new());
    loop {
        let read = match &pattern {
            Some(_) => timeout(PAUSE, reader.read_until(b'\n', &mut line)).await,
            None => Ok(reader.read_until(b'\n', &mut line).await),
        };
        let is_over = matches!(read, Ok(Ok(0) | Err(_)));
        if let Some(wanted) = &pattern {
            let seen = all.len();
            all.push_str(&without_colors(&String::from_utf8_lossy(&line)));
            if let Some(found) = wanted.find(&all) {
                let named = found.named_groups().filter_map(|(name, range)| Some((name.to_uppercase(), all[range?].to_owned())));
                let _ = ready.send(named.collect());
                pattern = None;
            } else if read.is_err() {
                all.truncate(seen);
            }
        }
        if read.is_ok() && !line.is_empty() {
            let text = String::from_utf8_lossy(&line);
            let text = text.trim_end_matches(['\r', '\n']);
            if let Some(console) = &console {
                console.told(kind(format!("{prefix}{text}\n")));
            } else {
                let mut unshown = unshown.lock().unwrap();
                unshown.push_back(text.to_owned());
                if unshown.len() > KEPT {
                    unshown.pop_front();
                }
            }
            line.clear();
        }
        if is_over {
            return;
        }
    }
}

/// Text without the sequences that color it.
fn without_colors(text: &str) -> String {
    let mut plain = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("\u{1b}[") {
        plain.push_str(before);
        rest = after.trim_start_matches(|character: char| !character.is_ascii_alphabetic());
        rest = rest.get(1..).unwrap_or_default();
    }
    plain + rest
}

async fn accepts(address: &str) -> bool {
    connect(address).await.is_some()
}

/// A name can stand for several places, of which the server may use only one.
pub async fn connect(address: &str) -> Option<TcpStream> {
    let mut tries = JoinSet::new();
    for place in lookup_host(address).await.ok()? {
        // Windows takes two seconds to find that a port of this computer is closed, and no time if it is open.
        let is_told_at_once = cfg!(windows) && place.ip().is_loopback();
        let patience = Duration::from_millis(if is_told_at_once { 100 } else { 1000 });
        tries.spawn(async move { timeout(patience, TcpStream::connect(place)).await.ok()?.ok() });
    }
    while let Some(tried) = tries.join_next().await {
        if let Ok(Some(stream)) = tried {
            return Some(stream);
        }
    }
    None
}

/// Whether somebody is behind the port. A program that only looks whether it is free opens it for a moment, too, and
/// all connections of that moment break. Servers end theirs at once when we end ours; few keep them.
async fn serves(address: &str) -> bool {
    let Some(mut stream) = connect(address).await else { return false };
    stream.shutdown().await.is_ok() && !matches!(timeout(Duration::from_secs(1), stream.read(&mut [0])).await, Ok(Err(_)))
}

/// `host:port` of a URL.
fn address_of(url: &str) -> Result<String> {
    let invalid = || Error::Setup(format!("{url} is not a web server address"));
    let (scheme, rest) = url.split_once("://").ok_or_else(invalid)?;
    let host = rest.split(['/', '?', '#']).next().filter(|host| !host.is_empty()).ok_or_else(invalid)?;
    let has_port = host.rsplit_once(':').is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    Ok(match (has_port, scheme) {
        (true, _) => host.to_owned(),
        (false, "https") => format!("{host}:443"),
        (false, _) => format!("{host}:80"),
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    #[cfg(unix)]
    use tokio::time::sleep;

    #[cfg(unix)]
    use super::{Ending, Shutdown};
    use super::{Pattern, WebServer, accepts, address_of, without_colors};
    use crate::output::Console;

    #[cfg(unix)]
    #[tokio::test]
    async fn waits_for_what_the_server_prints() {
        let server = WebServer {
            command: "printf 'starting\\n'; sleep 0.2; printf '\\033[32mready\\033[0m on port 4711'; sleep 30".to_owned(),
            cwd: std::env::temp_dir(),
            timeout: 10_000,
            env: std::env::vars().collect(),
            out_when_ready: Some(Pattern { source: r"ready on port (?<my_port>\d+)".to_owned(), flags: "i".to_owned() }),
            ..WebServer::default()
        };
        let running = server.start(Console::default(), false, None).await.unwrap().unwrap();
        assert_eq!(running.told["MY_PORT"], "4711");
        running.stop().await;
    }

    #[test]
    fn leaves_out_colors() {
        assert_eq!(without_colors("\u{1b}[1;32mready\u{1b}[0m in 3s"), "ready in 3s");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn waits_for_what_the_shell_started() {
        // The shell ends at once; the server takes its time.
        let server = "import os, signal, socket, time
def leave(*_):
    time.sleep(0.3)
    os._exit(0)
signal.signal(signal.SIGTERM, leave)
listener = socket.create_server(('127.0.0.1', 47319))
while True: listener.accept()";
        let server = WebServer {
            command: format!("python3 -c \"{server}\" & wait"),
            cwd: std::env::temp_dir(),
            url: Some("http://127.0.0.1:47319".to_owned()),
            by_port: true,
            timeout: 10_000,
            env: std::env::vars().collect(),
            shutdown: Some(Shutdown { signal: Ending::Terminate, timeout: 0 }),
            ..WebServer::default()
        };
        server.start(Console::default(), false, None).await.unwrap().unwrap().stop().await;
        assert!(!accepts("127.0.0.1:47319").await);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn leaves_nobody_behind() {
        let folder = std::env::temp_dir().join(format!("everytest-behind-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let server = WebServer {
            command: "(trap '' TERM; while :; do echo here >> alive; sleep 0.05; done) & printf ready; wait".to_owned(),
            cwd: folder.clone(),
            timeout: 10_000,
            env: std::env::vars().collect(),
            out_when_ready: Some(Pattern { source: "ready".to_owned(), flags: String::new() }),
            ..WebServer::default()
        };
        server.start(Console::default(), false, None).await.unwrap().unwrap().stop().await;
        let size = || std::fs::metadata(folder.join("alive")).map_or(0, |file| file.len());
        sleep(Duration::from_millis(100)).await;
        let before = size();
        sleep(Duration::from_millis(300)).await;
        assert_eq!(size(), before);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn asks_a_server_to_end_only_if_the_config_says_so() {
        // As in a script that runs us with `&`.
        // SAFETY: only changes what this process does with the signal.
        let before = unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
        for (shutdown, said) in [(None, ""), (Some(Shutdown { signal: Ending::Interrupt, timeout: 5000 }), "bye")] {
            let kind = if shutdown.is_some() { "asked" } else { "ended" };
            let file = std::env::temp_dir().join(format!("everytest-{kind}-{}", std::process::id()));
            std::fs::write(&file, "").unwrap();
            let server = WebServer {
                command: format!("trap 'printf bye > {}; exit' INT; printf ready; while :; do sleep 0.05; done", file.display()),
                cwd: std::env::temp_dir(),
                timeout: 10_000,
                env: std::env::vars().collect(),
                out_when_ready: Some(Pattern { source: "ready".to_owned(), flags: String::new() }),
                shutdown,
                ..WebServer::default()
            };
            server.start(Console::default(), false, None).await.unwrap().unwrap().stop().await;
            assert_eq!(std::fs::read_to_string(&file).unwrap(), said);
            std::fs::remove_file(&file).unwrap();
        }
        // SAFETY: as above.
        unsafe { libc::signal(libc::SIGINT, before) };
    }

    /// The server of the next test, which runs this program again.
    #[test]
    #[ignore = "it only ends when it is ended"]
    fn listens() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        println!("port {}", listener.local_addr().unwrap().port());
        std::thread::sleep(Duration::from_secs(60));
    }

    fn listening() -> WebServer {
        let program = std::env::current_exe().unwrap();
        WebServer {
            command: format!("\"{}\" --exact web_server::tests::listens --ignored --nocapture", program.display()),
            cwd: std::env::temp_dir(),
            timeout: 20_000,
            env: std::env::vars().collect(),
            out_when_ready: Some(Pattern { source: r"port (?<port>\d+)".to_owned(), flags: String::new() }),
            ..WebServer::default()
        }
    }

    #[tokio::test]
    async fn ends_what_the_shell_started() {
        let mut running = listening().start(Console::default(), false, None).await.unwrap().unwrap();
        let address = format!("127.0.0.1:{}", running.told["PORT"]);
        assert!(accepts(&address).await);
        running.address = Some(address.clone());
        running.stop().await;
        assert!(!accepts(&address).await);
    }

    #[tokio::test]
    async fn a_restart_ends_what_the_shell_started() {
        let mut running = listening().start(Console::default(), false, None).await.unwrap().unwrap();
        let before = format!("127.0.0.1:{}", running.told["PORT"]);
        running.address = Some(before.clone());
        let again = running.restart(Console::default(), false).await.unwrap().unwrap();
        let after = format!("127.0.0.1:{}", again.told["PORT"]);
        assert_ne!(before, after);
        assert!(!accepts(&before).await && accepts(&after).await);
        again.stop().await;
    }

    #[tokio::test]
    async fn says_what_a_server_printed_that_did_not_start() {
        let server = WebServer {
            command: "echo no licence&& exit 3".to_owned(),
            cwd: std::env::temp_dir(),
            timeout: 20_000,
            env: std::env::vars().collect(),
            out_when_ready: Some(Pattern { source: "ready".to_owned(), flags: String::new() }),
            ..WebServer::default()
        };
        let Err(error) = server.start(Console::default(), false, None).await else { panic!("it started") };
        let error = error.to_string();
        assert!(error.contains("stopped before it was ready") && error.ends_with("It printed:\n    no licence"), "{error}");
    }

    #[tokio::test]
    async fn finds_a_server_in_one_of_the_places_of_its_name() {
        use super::accepts;

        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("localhost:{}", server.local_addr().unwrap().port());
        assert!(accepts(&address).await);

        // A port that nobody gets by chance.
        let asked = std::time::Instant::now();
        assert!(!accepts("localhost:1").await);
        assert!(asked.elapsed().as_millis() < 500, "{:?}", asked.elapsed());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn ends_what_the_shell_starts_meanwhile() {
        use tokio::time::{sleep, timeout};

        let folder = std::env::temp_dir().join(format!("everytest-early-{}", std::process::id()));
        for delay in (100..300).step_by(20) {
            std::fs::create_dir_all(&folder).unwrap();
            let server = WebServer {
                command: "for /L %i in (1,1,200) do start /b ping -n 60 127.0.0.119".to_owned(),
                cwd: folder.clone(),
                timeout: 20_000,
                env: std::env::vars().collect(),
                out_when_ready: Some(Pattern { source: "never".to_owned(), flags: String::new() }),
                ..WebServer::default()
            };
            let _ = timeout(Duration::from_millis(delay), server.start(Console::default(), false, None)).await;
            // Nobody can delete the folder that a program is in.
            let gone = async {
                while std::fs::remove_dir(&folder).is_err() {
                    sleep(Duration::from_millis(20)).await;
                }
            };
            assert!(timeout(Duration::from_secs(10), gone).await.is_ok(), "still there when stopped after {delay} ms");
        }
    }

    #[test]
    fn shows_another_machine_only_what_is_here() {
        let place = |url: Option<&str>| WebServer { url: url.map(ToOwned::to_owned), ..WebServer::default() }.place();
        assert_eq!(place(Some("http://localhost:3000/health")).unwrap(), "localhost:3000");
        assert_eq!(place(Some("https://[::1]:3001")).unwrap(), "[::1]:3001");
        for url in [None, Some("http://192.168.1.1:80"), Some("http://localhost.example.com:80")] {
            assert!(place(url).is_err(), "{url:?}");
        }
    }

    #[test]
    fn reads_addresses() {
        assert_eq!(address_of("http://localhost:3000/health").unwrap(), "localhost:3000");
        assert_eq!(address_of("https://example.com").unwrap(), "example.com:443");
        assert_eq!(address_of("http://[::1]:80/").unwrap(), "[::1]:80");
        assert!(address_of("localhost").is_err());
    }
}
