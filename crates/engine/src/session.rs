//! A resident engine that keeps a browser and unused workers ready between runs of a directory.
//!
//! It only saves start-up time. Every run still gets fresh workers and fresh browser contexts.

use std::{
    env, fs,
    fs::DirBuilder,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{DirBuilderExt, MetadataExt},
            process::CommandExt,
        },
    },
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
    io::{AsyncReadExt, BufReader},
    net::{UnixListener, UnixStream, unix::OwnedWriteHalf},
    sync::{Mutex, Notify, mpsc},
    time::{sleep, timeout},
};

use crate::{Engine, Error, Options, Output, Result, runtime};

/// How long an unused session keeps its processes.
const IDLE: Duration = Duration::from_secs(600);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Request {
    Run(Box<Options>),
    /// Ends the session if it belongs to this directory, or if none is given.
    Stop {
        directory: Option<PathBuf>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reply {
    /// The run has begun. A session that hangs up before did nothing.
    Started {},
    Output(Output),
    Finished(std::result::Result<bool, String>),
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
        if options.list && UnixStream::connect(address(directory)?).await.is_err() {
            return Ok(None);
        }
        ensure(directory).await?;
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
    let Ok(stream) = UnixStream::connect(address).await else { return Answer::Ending };
    let (reader, mut writer) = stream.into_split();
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
            Ok(Some(Reply::Busy {})) => return Answer::Busy,
            Ok(Some(Reply::Ending {})) => return Answer::Ending,
            Ok(None) | Err(_) if !has_begun => return Answer::Ending,
            Ok(None) | Err(_) => {
                return Answer::Done(Err(Error::Setup("the session stopped during the run; run it again".into())));
            }
        }
    }
}

/// Makes sure `directory` has a session.
async fn ensure(directory: &Path) -> Result<()> {
    const PATIENCE: Duration = Duration::from_secs(3);
    let failed = |reason: &str| Error::Setup(format!("no session could start, so nothing is kept for the next run: {reason}"));
    let address = address(directory).map_err(|error| failed(&error.to_string()))?;
    let is_up = async || UnixStream::connect(&address).await.is_ok();
    if is_up().await {
        return Ok(());
    }
    let mut process = start(directory).map_err(|error| failed(&error.to_string()))?;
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

fn start(directory: &Path) -> io::Result<Child> {
    let mut command = Command::new(env::current_exe()?);
    command.arg("session").current_dir(directory).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    // SAFETY: `setsid` is async-signal-safe. It keeps the session alive when this terminal closes.
    unsafe {
        command.pre_exec(|| if libc::setsid() < 0 { Err(io::Error::last_os_error()) } else { Ok(()) });
    }
    command.spawn()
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
        let Ok(mut stream) = UnixStream::connect(entry.path()).await else { continue };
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

/// Serves runs of `directory` until nobody has asked for one in a while.
pub async fn serve(directory: PathBuf) -> Result<()> {
    let address = address(&directory)?;
    if UnixStream::connect(&address).await.is_ok() {
        return Ok(());
    }
    let failed = || Error::io(format!("cannot listen on {}", address.display()));
    let _ = fs::remove_file(&address);
    let engine = Engine::new(directory.clone())?;
    let listener = UnixListener::bind(&address).map_err(failed())?;
    // Whoever started it reads until here.
    let nothing = fs::File::options().write(true).open("/dev/null").map_err(failed())?;
    // SAFETY: both are open files of ours.
    unsafe { libc::dup2(nothing.as_raw_fd(), libc::STDERR_FILENO) };
    let (engine, stop) = (Arc::new(Mutex::new(engine)), Arc::new(Notify::new()));
    let (turn, directory) = (Arc::new(Turn::default()), Arc::new(directory));
    loop {
        let accepted = tokio::select! {
            () = stop.notified() => break,
            accepted = timeout(IDLE, listener.accept()) => accepted,
        };
        match accepted {
            Ok(Ok((stream, _))) => {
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
    let_go(&engine).await;
    Ok(())
}

/// Cleans up after a kept test, unless a run is going on. Right after one the engine is busy for a moment.
async fn let_go(engine: &Mutex<Engine>) {
    if let Ok(mut engine) = timeout(Duration::from_secs(1), engine.lock()).await {
        engine.let_go().await;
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
}

/// Handles one connection and answers whether the session can go on.
async fn answer(stream: UnixStream, directory: &Path, engine: &Mutex<Engine>, turn: &Turn) -> bool {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let options = match read_frame(&mut reader, &mut String::new()).await {
        Ok(Some(Request::Run(options))) => options,
        Ok(Some(Request::Stop { directory: wanted })) => {
            let is_ending = wanted.is_none_or(|wanted| wanted == directory);
            let _ = write_frame(&mut writer, &Stopping { directory: directory.to_owned(), is_ending }).await;
            if !is_ending {
                return true;
            }
            turn.is_ending.store(true, Ordering::Relaxed);
            let _taken = turn.taken.try_lock();
            let_go(engine).await;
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
    // Running elsewhere instead would find the server of a kept test in its way.
    let mut engine = engine.lock().await;
    let _ = write_frame(&mut writer, &Reply::Started {}).await;
    let (sender, output) = mpsc::unbounded_channel();
    let relay = tokio::spawn(relay(output, writer));
    let mut unread = [0];
    let outcome = tokio::select! {
        outcome = engine.run(*options, sender) => outcome,
        // The caller was interrupted. Starting over is the safest way to end whatever was running.
        _ = reader.read(&mut unread) => {
            turn.is_ending.store(true, Ordering::Relaxed);
            // The next run may need the ports of its servers.
            engine.abandon().await;
            return false;
        }
    };
    let Ok(mut writer) = relay.await else { return false };
    drop(taken);
    let finished = Reply::Finished(outcome.map_err(|error| error.to_string()));
    let _ = write_frame(&mut writer, &finished).await;
    engine.prepare_again().is_ok()
}

async fn relay(mut output: mpsc::UnboundedReceiver<Output>, mut writer: OwnedWriteHalf) -> OwnedWriteHalf {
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

/// Where the sockets are. Their paths may have 104 bytes on a Mac, so they are not in the cache, whose path can be
/// long. Each cache still has its own.
fn folder() -> Result<PathBuf> {
    let cache = runtime::cache().ok_or_else(|| Error::Setup("there is no home directory".into()))?;
    let mut hasher = DefaultHasher::new();
    cache.hash(&mut hasher);
    // SAFETY: only asks who we are.
    let user = unsafe { libc::getuid() };
    let ours = PathBuf::from(format!("/tmp/everytest-sessions-{user}"));
    let folder = ours.join(format!("{:016x}", hasher.finish()));
    // Whoever can connect runs code as this user, and whoever listens is told our environment.
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder)
        .map_err(Error::io(format!("cannot create {}", folder.display())))?;
    let found = fs::symlink_metadata(&ours).map_err(Error::io(format!("cannot look at {}", ours.display())))?;
    if !found.is_dir() || found.uid() != user || found.mode() & 0o077 != 0 {
        return Err(Error::Setup(format!("others can use {}", ours.display())));
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_run_waits_for_an_engine_that_gets_ready_but_not_for_another_run() {
        let engine = Mutex::new(Engine::new(env::temp_dir()).unwrap());
        let turn = Turn::default();
        let _getting_ready = engine.lock().await;
        let reply = async || {
            let (mut caller, session) = UnixStream::pair().unwrap();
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
