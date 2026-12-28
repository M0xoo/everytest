//! A resident engine that keeps a browser and unused workers ready between runs of a directory.
//!
//! It only saves start-up time. Every run still gets fresh workers and fresh browser contexts.

use std::{
    env, fs,
    fs::{DirBuilder, File, TryLockError},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::Duration,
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
    Stop {},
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
    /// Another run is using this session.
    Busy {},
}

/// Runs in the session of `directory` and hands what it prints to `show`; `None` when there is none to use.
pub async fn run(directory: &Path, options: &Options, show: impl Fn(Output)) -> Option<Result<bool>> {
    let stream = socket::connect(&address(directory)?).await.ok()?;
    let (reader, mut writer) = tokio::io::split(stream);
    write_frame(&mut writer, &Request::Run(Box::new(options.clone()))).await.ok()?;
    let mut reader = BufReader::new(reader);
    let mut buffer = String::new();
    let mut has_begun = false;
    loop {
        match read_frame::<Reply, _>(&mut reader, &mut buffer).await {
            Ok(Some(Reply::Started {})) => has_begun = true,
            Ok(Some(Reply::Output(output))) => show(output),
            Ok(Some(Reply::Finished(outcome))) => return Some(outcome.map_err(Error::Setup)),
            Ok(Some(Reply::Busy {})) => return None,
            Ok(Some(Reply::Leaves(_))) => {}
            Ok(None) | Err(_) if !has_begun => return None,
            Ok(None) | Err(_) => return Some(Err(Error::Setup("the session stopped during the run; run it again".into()))),
        }
    }
}

/// Runs in the session of `directory` without waiting for the end. What happens is written to `log`, a line for each
/// [`Reply`]. `Ok(false)` when another run is using the session.
pub async fn run_afar(directory: &Path, options: Options, log: PathBuf) -> Result<bool> {
    ensure(directory, true).await;
    let gone = || Error::Setup("the background session did not start".into());
    let mut stream = socket::connect(&address(directory).ok_or_else(gone)?).await.map_err(|_| gone())?;
    write_frame(&mut stream, &Request::RunAfar { options: Box::new(options), log }).await.map_err(|_| gone())?;
    match read_frame::<Reply, _>(&mut BufReader::new(stream), &mut String::new()).await {
        Ok(Some(Reply::Started {})) => Ok(true),
        Ok(Some(Reply::Busy {})) => Ok(false),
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

/// Whether `directory` has a session.
pub async fn is_up(directory: &Path) -> bool {
    match address(directory) {
        Some(address) => socket::connect(&address).await.is_ok(),
        None => false,
    }
}

/// Makes sure `directory` has a session, unless that takes too long. `is_afar`: it runs tests for another computer.
pub async fn ensure(directory: &Path, is_afar: bool) {
    if is_up(directory).await {
        return;
    }
    let Ok(mut process) = start(directory, is_afar) else { return };
    let up = async {
        while !is_up(directory).await && matches!(process.try_wait(), Ok(None)) {
            sleep(Duration::from_millis(2)).await;
        }
    };
    let _ = timeout(Duration::from_secs(3), up).await;
}

fn start(directory: &Path, is_afar: bool) -> io::Result<Child> {
    let mut command = Command::new(env::current_exe()?);
    command.arg("session").args(is_afar.then_some("--afar")).current_dir(directory);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    detach(&mut command);
    command.spawn()
}

/// Keeps a process alive when this terminal closes.
#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: `setsid` is async-signal-safe.
    unsafe {
        command.pre_exec(|| if libc::setsid() < 0 { Err(io::Error::last_os_error()) } else { Ok(()) });
    }
}

/// Keeps a process alive when this console or this SSH connection closes.
#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x8;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB);
}

/// Stops the session of `directory` and whatever it runs.
pub async fn stop(directory: &Path) -> bool {
    match address(directory) {
        Some(address) => stop_at(&address).await,
        None => false,
    }
}

async fn stop_at(address: &Path) -> bool {
    let Ok(mut stream) = socket::connect(address).await else { return false };
    if write_frame(&mut stream, &Request::Stop {}).await.is_err() {
        return false;
    }
    // It hangs up when it is gone.
    let _ = timeout(Duration::from_secs(10), stream.read(&mut [0])).await;
    true
}

/// Stops every session and answers how many there were.
pub async fn stop_all() -> usize {
    let mut stopped = 0;
    let Some(entries) = folder().and_then(|folder| fs::read_dir(folder).ok()) else { return 0 };
    for entry in entries.flatten() {
        stopped += usize::from(stop_at(&entry.path()).await);
    }
    stopped
}

/// Serves runs of `directory` until nobody has asked for one in a while.
pub async fn serve(directory: PathBuf, is_afar: bool) -> Result<()> {
    let address = address(&directory).ok_or_else(|| Error::Setup("there is no home directory for sessions".into()))?;
    if socket::connect(&address).await.is_ok() {
        return Ok(());
    }
    let failed = || Error::io(format!("cannot listen on {}", address.display()));
    if let Some(folder) = address.parent() {
        create_private(folder).map_err(failed())?;
    }
    let engine = Engine::new(directory)?;
    let mut listener = Listener::bind(&address).map_err(failed())?;
    let idle = if is_afar { IDLE_AFAR } else { IDLE };
    let (engine, stop, halted) = (Arc::new(Mutex::new(engine)), Arc::new(Notify::new()), Arc::new(Notify::new()));
    let turn = Arc::new(Mutex::new(false));
    loop {
        let accepted = tokio::select! {
            () = stop.notified() => break,
            accepted = timeout(idle, listener.accept()) => accepted,
        };
        match accepted {
            Ok(Ok(stream)) => {
                let (engine, stop) = (Arc::clone(&engine), Arc::clone(&stop));
                let (turn, halted) = (Arc::clone(&turn), Arc::clone(&halted));
                tokio::spawn(async move {
                    if !answer(stream, &engine, &turn, &halted).await {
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
    let_go(&engine).await;
    Ok(())
}

/// Creates a folder that only this user can open, such as that of the sessions: whoever can connect runs code as this user.
pub fn create_private(folder: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(folder)
}

/// Cleans up after a kept test, unless a run is going on. Right after one the engine is busy for a moment.
async fn let_go(engine: &Mutex<Engine>) {
    if let Ok(mut engine) = timeout(Duration::from_secs(1), engine.lock()).await {
        engine.let_go().await;
    }
}

/// Handles one connection and answers whether the session can go on. A run has the `turn` until its caller
/// knows how it ended; the engine is busy for a moment longer, getting ready for the next one. The `turn` says
/// whether the session is ending, and takes no more runs. A run ends early when it is `halted`.
async fn answer(
    stream: impl AsyncRead + AsyncWrite + Send + 'static,
    engine: &Mutex<Engine>,
    turn: &Mutex<bool>,
    halted: &Notify,
) -> bool {
    let (reader, mut writer) = tokio::io::split(stream);
    let mut reader = BufReader::new(reader);
    let (options, log) = match read_frame(&mut reader, &mut String::new()).await {
        Ok(Some(Request::Run(options))) => (options, None),
        Ok(Some(Request::RunAfar { options, log })) => (options, Some(log)),
        Ok(Some(Request::Stop {})) => {
            // Only a run that goes on hears this. It stops its servers before it gives the turn away.
            halted.notify_waiters();
            let _turn = timeout(Duration::from_secs(8), turn.lock()).await;
            let_go(engine).await;
            return false;
        }
        Ok(None) | Err(_) => return true,
    };
    let Some(mut is_ending) = turn.try_lock().ok().filter(|is_ending| !**is_ending) else {
        let _ = write_frame(&mut writer, &Reply::Busy {}).await;
        return true;
    };
    if let Some(log) = log {
        return answer_afar(*options, &log, writer, engine, is_ending, halted).await;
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
        () = async { tokio::select! { _ = reader.read(&mut unread) => {}, () = halted.notified() => {} } } => {
            *is_ending = true;
            // The next run may need the ports of its servers.
            engine.abandon().await;
            return false;
        }
    };
    let Ok(mut writer) = relay.await else { return false };
    drop(is_ending);
    let finished = Reply::Finished(outcome.map_err(|error| error.to_string()));
    let _ = write_frame(&mut writer, &finished).await;
    engine.prepare_again().is_ok()
}

/// Runs for another computer, which reads the log for as long as it is connected.
async fn answer_afar(
    mut options: Options,
    log: &Path,
    mut writer: impl AsyncWrite + Unpin,
    engine: &Mutex<Engine>,
    mut is_ending: MutexGuard<'_, bool>,
    halted: &Notify,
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
    // Tests see this computer, and of the other one what it chose to tell.
    let told = std::mem::take(&mut options.env);
    options.env =
        env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?))).collect();
    options.env.extend(told);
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
        () = halted.notified() => {
            *is_ending = true;
            engine.abandon().await;
            return false;
        }
    };
    let Ok(mut file) = write.await else { return false };
    let _ = record(&mut file, &Reply::Leaves(engine.leaves().to_vec()));
    let _ = record(&mut file, &Reply::Finished(outcome.map_err(|error| error.to_string())));
    drop((mark, is_ending));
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
fn address(directory: &Path) -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    let mut hasher = DefaultHasher::new();
    directory.hash(&mut hasher);
    fs::metadata(&executable).ok()?.modified().ok()?.hash(&mut hasher);
    executable.hash(&mut hasher);
    let mut settings: Vec<_> = env::vars_os()
        .filter(|(name, _)| {
            let is_known = ["PATH", "NODE_OPTIONS", "PLAYWRIGHT_BROWSERS_PATH"].iter().any(|known| name == known);
            is_known || name.to_string_lossy().starts_with("EVERYTEST_")
        })
        .collect();
    settings.sort_unstable();
    settings.hash(&mut hasher);
    Some(folder()?.join(format!("{:016x}", hasher.finish())))
}

fn folder() -> Option<PathBuf> {
    Some(runtime::cache()?.join("sessions"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_run_waits_for_an_engine_that_gets_ready_but_not_for_another_run() {
        let engine = Mutex::new(Engine::new(env::temp_dir()).unwrap());
        let turn = Mutex::new(false);
        let halted = Notify::new();
        let _getting_ready = engine.lock().await;
        let reply = async || {
            let (mut caller, session) = tokio::io::duplex(1024);
            write_frame(&mut caller, &Request::Run(Box::default())).await.unwrap();
            let (mut reader, mut buffer) = (BufReader::new(caller), String::new());
            tokio::select! {
                _ = answer(session, &engine, &turn, &halted) => {}
                () = sleep(Duration::from_millis(200)) => return None,
            }
            read_frame::<Reply, _>(&mut reader, &mut buffer).await.unwrap()
        };
        assert!(reply().await.is_none());
        let mut running = turn.lock().await;
        assert!(matches!(reply().await, Some(Reply::Busy {})));
        *running = true;
        drop(running);
        assert!(matches!(reply().await, Some(Reply::Busy {})), "it is about to end");
    }
}
