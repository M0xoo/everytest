//! A resident engine that keeps a browser and unused workers ready between runs of a directory.
//!
//! It only saves start-up time. Every run still gets fresh workers and fresh browser contexts.

use std::{
    env, fs,
    fs::{DirBuilder, File, TryLockError},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use everytest_protocol::{read_frame, write_frame};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, BufReader},
    sync::{Mutex, MutexGuard, Notify, mpsc},
    time::{sleep, timeout},
};

use crate::{
    Engine, Error, Options, Output, Result, runtime,
    socket::{self, Listener},
    trust::Question,
};

/// How long an unused session keeps its processes.
const IDLE: Duration = Duration::from_secs(600);
/// The same for one that runs tests for another computer.
const IDLE_AFAR: Duration = Duration::from_secs(900);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Request {
    Run(Box<Options>),
    /// Runs to the end whether or not anyone listens, and writes the replies to a file.
    RunAfar {
        options: Box<Options>,
        log: PathBuf,
    },
    /// Ends the session if it belongs to this directory, or if none is given.
    Stop {
        directory: Option<PathBuf>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    /// The run has begun. A session that hangs up before did nothing.
    Started {},
    Output(Output),
    /// Where the run leaves files for whoever asked for it.
    Leaves(Vec<PathBuf>),
    Finished(std::result::Result<bool, String>),
    /// It did not run, as the user has to agree to a program first.
    Asks(Question),
    /// Another run is using this session.
    Busy {},
    /// The session is about to end. The next one can run it.
    Ending {},
}

/// What a session says to [`Request::Stop`].
#[derive(Serialize, Deserialize)]
struct Stopping {
    directory: PathBuf,
    /// Not when another directory was meant.
    is_ending: bool,
}

/// How a session answered a run.
enum Answer {
    Done(Result<bool>),
    Busy,
    Ending,
}

/// Runs in the session of `directory` and hands what it prints to `show`; `None` when another run is using it.
pub async fn run(directory: &Path, options: &Options, show: impl Fn(Output)) -> Result<Option<Result<bool>>> {
    let began = Instant::now();
    loop {
        // A list is not worth starting one.
        if options.list && socket::connect(&address(directory)?).await.is_err() {
            return Ok(None);
        }
        ensure(directory, false).await?;
        let patience = match ask(&address(directory)?, options, &show).await {
            Answer::Done(outcome) => return Ok(Some(outcome)),
            // It stops its servers first.
            Answer::Ending => Duration::from_secs(10),
            // It may not know yet that the run it is busy with was interrupted.
            Answer::Busy => Duration::from_millis(200),
        };
        if began.elapsed() > patience {
            return Ok(None);
        }
        sleep(Duration::from_millis(20)).await;
    }
}

async fn ask(address: &Path, options: &Options, show: impl Fn(Output)) -> Answer {
    let Ok(stream) = socket::connect(address).await else { return Answer::Ending };
    let (reader, mut writer) = tokio::io::split(stream);
    if write_frame(&mut writer, &Request::Run(Box::new(options.clone()))).await.is_err() {
        return Answer::Ending;
    }
    let mut reader = BufReader::new(reader);
    let mut buffer = String::new();
    let mut has_begun = false;
    loop {
        match read_frame::<Reply, _>(&mut reader, &mut buffer).await {
            Ok(Some(Reply::Started {})) => has_begun = true,
            Ok(Some(Reply::Output(output))) => show(output),
            Ok(Some(Reply::Finished(outcome))) => return Answer::Done(outcome.map_err(Error::Setup)),
            Ok(Some(Reply::Asks(question))) => return Answer::Done(Err(Error::Asks(question))),
            Ok(Some(Reply::Busy {})) => return Answer::Busy,
            Ok(Some(Reply::Ending {})) => return Answer::Ending,
            Ok(Some(Reply::Leaves(_))) => {}
            Ok(None) | Err(_) if !has_begun => return Answer::Ending,
            Ok(None) | Err(_) => {
                return Answer::Done(Err(Error::Setup("the session stopped during the run; run it again".into())));
            }
        }
    }
}

/// Runs in the session of `directory` without waiting for the end. What happens is written to `log`, a line for each
/// [`Reply`]. `Ok(false)` when another run is using the session, or it
/// is about to end.
pub async fn run_afar(directory: &Path, mut options: Options, log: PathBuf) -> Result<bool> {
    // Tests see this computer as it is now, as the session may be older, and of the other one what it chose to tell.
    let told = std::mem::take(&mut options.env);
    options.env =
        env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?))).collect();
    options.env.extend(told);
    ensure(directory, true).await?;
    let gone = || Error::Setup("the background session did not start".into());
    let mut stream = socket::connect(&address(directory)?).await.map_err(|_| gone())?;
    write_frame(&mut stream, &Request::RunAfar { options: Box::new(options), log }).await.map_err(|_| gone())?;
    match read_frame::<Reply, _>(&mut BufReader::new(stream), &mut String::new()).await {
        Ok(Some(Reply::Started {})) => Ok(true),
        Ok(Some(Reply::Busy {} | Reply::Ending {})) => Ok(false),
        Ok(Some(Reply::Finished(Err(problem)))) => Err(Error::Setup(problem)),
        _ => Err(gone()),
    }
}

/// What a session holds for as long as it writes a log.
pub fn mark(log: &Path) -> PathBuf {
    log.with_extension("lock")
}

/// Whether the run with this log is not over, and there is still someone who writes it.
pub fn is_going_on(log: &Path) -> bool {
    File::open(mark(log)).is_ok_and(|mark| matches!(mark.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

/// Makes sure `directory` has a session. `is_afar`: it runs tests for another computer.
pub async fn ensure(directory: &Path, is_afar: bool) -> Result<()> {
    const PATIENCE: Duration = Duration::from_secs(3);
    let failed = |reason: &str| Error::Setup(format!("no session could start, so nothing is kept for the next run: {reason}"));
    let address = address(directory).map_err(|error| failed(&error.to_string()))?;
    let is_up = async || socket::connect(&address).await.is_ok();
    if is_up().await {
        return Ok(());
    }
    let mut process = start(directory, is_afar).map_err(|error| failed(&error.to_string()))?;
    let up = async {
        while !is_up().await {
            if !matches!(process.try_wait(), Ok(None)) {
                return false;
            }
            sleep(Duration::from_millis(2)).await;
        }
        true
    };
    match timeout(PATIENCE, up).await {
        Ok(true) => Ok(()),
        // Another one may have been quicker.
        Ok(false) if is_up().await => Ok(()),
        Ok(false) => {
            let mut said = String::new();
            let _ = process.stderr.take().map(|mut errors| errors.read_to_string(&mut said));
            Err(failed(said.trim().trim_start_matches("Error: ")))
        }
        Err(_) => Err(failed(&format!("it was not ready after {}s", PATIENCE.as_secs()))),
    }
}

fn start(directory: &Path, is_afar: bool) -> io::Result<Child> {
    let mut command = Command::new(env::current_exe()?);
    command.arg("session").args(is_afar.then_some("--afar")).current_dir(directory);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    detached(&mut command)
}

/// Starts a process that stays alive when this terminal closes.
#[cfg(unix)]
pub fn detached(command: &mut Command) -> io::Result<Child> {
    use std::os::unix::process::CommandExt;
    // SAFETY: `setsid` is async-signal-safe.
    unsafe {
        command.pre_exec(|| if libc::setsid() < 0 { Err(io::Error::last_os_error()) } else { Ok(()) });
    }
    command.spawn()
}

/// Starts a process that stays alive when this console or this SSH connection closes. It has a console of its own that nobody
/// sees: without one, Windows makes new ones for the programs it starts, which takes time.
#[cfg(windows)]
pub fn detached(command: &mut Command) -> io::Result<Child> {
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const HANDLE_FLAG_INHERIT: u32 = 1;
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetProcessHandleCount(process: *mut c_void, count: *mut u32) -> i32;
        fn GetHandleInformation(handle: *mut c_void, flags: *mut u32) -> i32;
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }
    // Windows would hand it all that we were given, and whoever reads our output would wait for the session to end. That is not
    // only what we write to: Windows PowerShell 5.1 gives us its own output too, beside the pipe it reads from us.
    let mut left = 0;
    // SAFETY: only counts our own handles.
    unsafe { GetProcessHandleCount(GetCurrentProcess(), &raw mut left) };
    // Handles are multiples of four.
    for handle in (4..0x10_0000_usize).step_by(4).map(std::ptr::without_provenance_mut) {
        if left == 0 {
            break;
        }
        let mut flags = 0;
        // SAFETY: only says that new processes do not get it. Rust makes copies of those that should.
        unsafe {
            if GetHandleInformation(handle, &raw mut flags) != 0 {
                left -= 1;
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
    let flags = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
    match command.creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB).spawn() {
        // Some jobs let nobody leave, such as those around the steps of a GitHub runner. It ends with the job then.
        Err(error) if error.raw_os_error() == Some(ERROR_ACCESS_DENIED) => command.creation_flags(flags).spawn(),
        started => started,
    }
}

/// The folders of sessions, by what `everytest stop` did.
#[derive(Default)]
pub struct Stopped {
    pub ended: Vec<PathBuf>,
    pub left: Vec<PathBuf>,
}

/// Stops the sessions of `directory`, or of every folder.
pub async fn stop(directory: Option<&Path>) -> Result<Stopped> {
    let folder = folder()?;
    let mut stopped = Stopped::default();
    for entry in fs::read_dir(&folder).map_err(Error::io(format!("cannot read {}", folder.display())))?.flatten() {
        let Ok(mut stream) = socket::connect(&entry.path()).await else { continue };
        if write_frame(&mut stream, &Request::Stop { directory: directory.map(ToOwned::to_owned) }).await.is_err() {
            continue;
        }
        let mut reader = BufReader::new(stream);
        let Ok(Some(answer)) = read_frame::<Stopping, _>(&mut reader, &mut String::new()).await else { continue };
        if answer.is_ending {
            // It hangs up when it is gone.
            let _ = timeout(Duration::from_secs(10), reader.read(&mut [0])).await;
            stopped.ended.push(answer.directory);
        } else {
            stopped.left.push(answer.directory);
        }
    }
    stopped.ended.sort_unstable();
    Ok(stopped)
}

/// Listens at `address`, unless another session does. Two that start at once would both find nobody there, and the second would
/// take the address from the first.
async fn listen(address: &Path) -> io::Result<Option<Listener>> {
    let turn = File::create(address.with_extension("lock"))?;
    turn.lock()?;
    if socket::connect(address).await.is_ok() {
        return Ok(None);
    }
    Listener::bind(address).map(Some)
}

/// Serves runs of `directory` until nobody has asked for one in a while.
pub async fn serve(directory: PathBuf, is_afar: bool) -> Result<()> {
    let address = address(&directory)?;
    let failed = || Error::io(format!("cannot listen on {}", address.display()));
    let engine = Engine::new(directory.clone())?;
    engine.write_before_the_end();
    let Some(mut listener) = listen(&address).await.map_err(failed())? else { return Ok(()) };
    // Whoever started it reads until here.
    hush().map_err(failed())?;
    let idle = if is_afar { IDLE_AFAR } else { IDLE };
    let (engine, stop) = (Arc::new(Mutex::new(engine)), Arc::new(Notify::new()));
    let (turn, directory) = (Arc::new(Turn::default()), Arc::new(directory));
    loop {
        let accepted = tokio::select! {
            () = stop.notified() => break,
            accepted = timeout(idle, listener.accept()) => accepted,
        };
        match accepted {
            Ok(Ok(stream)) => {
                let (engine, stop, turn) = (Arc::clone(&engine), Arc::clone(&stop), Arc::clone(&turn));
                let directory = Arc::clone(&directory);
                tokio::spawn(async move {
                    if !answer(stream, &directory, &engine, &turn).await {
                        stop.notify_one();
                    }
                });
            }
            Ok(Err(_)) => break,
            Err(_) if engine.try_lock().is_ok() => break,
            Err(_) => {}
        }
    }
    let _ = fs::remove_file(&address);
    end(&engine).await;
    Ok(())
}

/// Lets go of stderr, which nobody reads any more.
#[cfg(unix)]
fn hush() -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let nothing = File::options().write(true).open("/dev/null")?;
    // SAFETY: both are open files of ours.
    unsafe { libc::dup2(nothing.as_raw_fd(), libc::STDERR_FILENO) };
    Ok(())
}

/// Lets go of stderr, which nobody reads any more. Rust drops what is printed to none.
#[cfg(windows)]
fn hush() -> io::Result<()> {
    const STD_ERROR_HANDLE: u32 = -12_i32 as u32;
    unsafe extern "system" {
        fn SetStdHandle(which: u32, handle: *mut std::ffi::c_void) -> i32;
    }
    // SAFETY: only changes what later calls of this process get as its stderr.
    unsafe { SetStdHandle(STD_ERROR_HANDLE, std::ptr::null_mut()) };
    Ok(())
}

/// Creates a folder that only this user can open.
pub fn create_private(folder: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(folder)
}

/// Ends what the engine keeps, unless a run is going on. Right after one the engine is busy for a moment.
async fn end(engine: &Mutex<Engine>) {
    if let Ok(mut engine) = timeout(Duration::from_secs(1), engine.lock()).await {
        engine.let_go().await;
        engine.end().await;
    }
}

/// Whose run it is.
#[derive(Default)]
struct Turn {
    /// A run has it until its caller knows how it ended; the engine is busy for a moment longer, getting ready for
    /// the next one.
    taken: Mutex<()>,
    /// The session takes no more runs.
    is_ending: AtomicBool,
    /// Tells a run to end early.
    halted: Notify,
}

/// Handles one connection and answers whether the session can go on.
async fn answer(
    stream: impl AsyncRead + AsyncWrite + Send + 'static,
    directory: &Path,
    engine: &Mutex<Engine>,
    turn: &Turn,
) -> bool {
    let (reader, mut writer) = tokio::io::split(stream);
    let mut reader = BufReader::new(reader);
    let (options, log) = match read_frame(&mut reader, &mut String::new()).await {
        Ok(Some(Request::Run(options))) => (options, None),
        Ok(Some(Request::RunAfar { options, log })) => (options, Some(log)),
        Ok(Some(Request::Stop { directory: wanted })) => {
            let is_ending = wanted.is_none_or(|wanted| wanted == directory);
            let _ = write_frame(&mut writer, &Stopping { directory: directory.to_owned(), is_ending }).await;
            if !is_ending {
                return true;
            }
            turn.is_ending.store(true, Ordering::Relaxed);
            // Only a run that goes on hears this. It stops its servers before it gives the turn away.
            turn.halted.notify_waiters();
            let _taken = timeout(Duration::from_secs(8), turn.taken.lock()).await;
            end(engine).await;
            // Only the end of this process hangs up. Until then Windows lets nobody delete its folder.
            std::mem::forget((reader, writer));
            return false;
        }
        Ok(None) | Err(_) => return true,
    };
    let taken = turn.taken.try_lock();
    if turn.is_ending.load(Ordering::Relaxed) {
        let _ = write_frame(&mut writer, &Reply::Ending {}).await;
        return true;
    }
    let Ok(taken) = taken else {
        let _ = write_frame(&mut writer, &Reply::Busy {}).await;
        return true;
    };
    if let Some(log) = log {
        return answer_afar(*options, &log, writer, engine, turn, taken).await;
    }
    // Running elsewhere instead would find the server of a kept test in its way.
    let mut engine = engine.lock().await;
    let _ = write_frame(&mut writer, &Reply::Started {}).await;
    let (sender, output) = mpsc::unbounded_channel();
    let relay = tokio::spawn(relay(output, writer));
    let mut unread = [0];
    let outcome = tokio::select! {
        outcome = engine.run(*options, sender) => outcome,
        // The caller was interrupted. Starting over is the safest way to end whatever was running.
        () = async { tokio::select! { _ = reader.read(&mut unread) => {}, () = turn.halted.notified() => {} } } => {
            turn.is_ending.store(true, Ordering::Relaxed);
            // The next run may need the ports of its servers.
            engine.abandon().await;
            return false;
        }
    };
    let Ok(mut writer) = relay.await else { return false };
    drop(taken);
    let finished = match outcome {
        Err(Error::Asks(question)) => Reply::Asks(question),
        outcome => Reply::Finished(outcome.map_err(|error| error.to_string())),
    };
    let _ = write_frame(&mut writer, &finished).await;
    engine.prepare_again().is_ok()
}

/// Runs for another computer, which reads the log for as long as it is connected.
async fn answer_afar(
    options: Options,
    log: &Path,
    mut writer: impl AsyncWrite + Unpin,
    engine: &Mutex<Engine>,
    turn: &Turn,
    taken: MutexGuard<'_, ()>,
) -> bool {
    let begun =
        File::create(mark(log)).and_then(|mark| mark.lock().map(|()| mark)).and_then(|mark| Ok((mark, File::create_new(log)?)));
    let (mark, mut file) = match begun {
        Ok(begun) => begun,
        Err(error) => {
            let problem = format!("cannot write {}: {error}", log.display());
            let _ = write_frame(&mut writer, &Reply::Finished(Err(problem))).await;
            return true;
        }
    };
    let _ = write_frame(&mut writer, &Reply::Started {}).await;
    drop(writer);
    let mut engine = engine.lock().await;
    let (sender, mut output) = mpsc::unbounded_channel();
    let write = tokio::spawn(async move {
        while let Some(output) = output.recv().await {
            let _ = record(&mut file, &Reply::Output(output));
        }
        file
    });
    let outcome = tokio::select! {
        outcome = engine.run(options, sender) => outcome,
        () = turn.halted.notified() => {
            turn.is_ending.store(true, Ordering::Relaxed);
            engine.abandon().await;
            return false;
        }
    };
    let Ok(mut file) = write.await else { return false };
    let _ = record(&mut file, &Reply::Leaves(engine.leaves().to_vec()));
    let _ = record(&mut file, &Reply::Finished(outcome.map_err(|error| error.to_string())));
    drop((mark, taken));
    engine.prepare_again().is_ok()
}

/// Adds one line to a log, in one piece, as it is read at the same time.
pub fn record(file: &mut File, reply: &Reply) -> io::Result<()> {
    let mut line = serde_json::to_vec(reply)?;
    line.push(b'\n');
    file.write_all(&line)
}

async fn relay<W: AsyncWrite + Unpin>(mut output: mpsc::UnboundedReceiver<Output>, mut writer: W) -> W {
    while let Some(output) = output.recv().await {
        let _ = write_frame(&mut writer, &Reply::Output(output)).await;
    }
    writer
}

/// A session belongs to a directory, to one build of EveryTest, and to what decides how processes start.
fn address(directory: &Path) -> Result<PathBuf> {
    let failed = || Error::io("cannot tell which build this is".to_owned());
    let executable = env::current_exe().map_err(failed())?;
    let mut hasher = DefaultHasher::new();
    directory.hash(&mut hasher);
    fs::metadata(&executable).and_then(|found| found.modified()).map_err(failed())?.hash(&mut hasher);
    executable.hash(&mut hasher);
    let mut settings: Vec<_> = env::vars_os()
        .filter(|(name, _)| {
            let is_known = ["PATH", "NODE_OPTIONS", "PLAYWRIGHT_BROWSERS_PATH"].iter().any(|known| name == known);
            is_known || name.to_string_lossy().starts_with("EVERYTEST_")
        })
        .collect();
    settings.sort_unstable();
    settings.hash(&mut hasher);
    Ok(folder()?.join(format!("{:016x}", hasher.finish())))
}

/// Where the sockets are. Whoever can connect runs code as this user, and whoever listens is told our environment.
///
/// Their paths may have 104 bytes on a Mac, so they are not in the cache, whose path can be long. Each cache still has its own.
#[cfg(unix)]
fn folder() -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let mut hasher = DefaultHasher::new();
    cache()?.hash(&mut hasher);
    // SAFETY: only asks who we are.
    let user = unsafe { libc::getuid() };
    let ours = PathBuf::from(format!("/tmp/everytest-sessions-{user}"));
    let folder = ours.join(format!("{:016x}", hasher.finish()));
    create_private(&folder).map_err(Error::io(format!("cannot create {}", folder.display())))?;
    let found = fs::symlink_metadata(&ours).map_err(Error::io(format!("cannot look at {}", ours.display())))?;
    if !found.is_dir() || found.uid() != user || found.mode() & 0o077 != 0 {
        return Err(Error::Setup(format!("others can use {}", ours.display())));
    }
    Ok(folder)
}

/// Where the files are that stand for pipes.
#[cfg(windows)]
fn folder() -> Result<PathBuf> {
    let folder = cache()?.join("sessions");
    create_private(&folder).map_err(Error::io(format!("cannot create {}", folder.display())))?;
    Ok(folder)
}

fn cache() -> Result<PathBuf> {
    runtime::cache().ok_or_else(|| Error::Setup("there is no home directory".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn one_of_two_sessions_that_start_at_once_listens() {
        let folder = folder().unwrap();
        for round in 0..100 {
            let address = folder.join(format!("two-{}-{round}", std::process::id()));
            let [one, other] =
                [address.clone(), address.clone()].map(|address| tokio::spawn(async move { listen(&address).await }));
            let listening = [one.await.unwrap().unwrap(), other.await.unwrap().unwrap()];
            assert_eq!(listening.iter().flatten().count(), 1, "round {round}");
            let _ = fs::remove_file(&address);
            let _ = fs::remove_file(address.with_extension("lock"));
        }
    }

    #[tokio::test]
    async fn a_run_waits_for_an_engine_that_gets_ready_but_not_for_another_run() {
        let engine = Mutex::new(Engine::new(env::temp_dir()).unwrap());
        let turn = Turn::default();
        let _getting_ready = engine.lock().await;
        let reply = async || {
            let (mut caller, session) = tokio::io::duplex(1024);
            write_frame(&mut caller, &Request::Run(Box::default())).await.unwrap();
            let (mut reader, mut buffer) = (BufReader::new(caller), String::new());
            tokio::select! {
                _ = answer(session, Path::new("/"), &engine, &turn) => {}
                () = sleep(Duration::from_millis(200)) => return None,
            }
            read_frame::<Reply, _>(&mut reader, &mut buffer).await.unwrap()
        };
        assert!(reply().await.is_none());
        let running = turn.taken.lock().await;
        assert!(matches!(reply().await, Some(Reply::Busy {})));
        turn.is_ending.store(true, Ordering::Relaxed);
        assert!(matches!(reply().await, Some(Reply::Ending {})));
        drop(running);
        assert!(matches!(reply().await, Some(Reply::Ending {})));
    }
}
