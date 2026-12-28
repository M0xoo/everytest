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
    sync::Arc,
    time::Duration,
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
    Stop {},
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
}

/// Runs in the session of `directory` and hands what it prints to `show`; `None` when there is none to use.
pub async fn run(directory: &Path, options: &Options, show: impl Fn(Output)) -> Option<Result<bool>> {
    let stream = UnixStream::connect(address(directory).ok()?).await.ok()?;
    let (reader, mut writer) = stream.into_split();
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
            Ok(None) | Err(_) if !has_begun => return None,
            Ok(None) | Err(_) => return Some(Err(Error::Setup("the session stopped during the run; run it again".into()))),
        }
    }
}

/// Makes sure `directory` has a session.
pub async fn ensure(directory: &Path) -> Result<()> {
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

/// Stops every session and answers how many there were.
pub async fn stop_all() -> usize {
    let mut stopped = 0;
    let Some(entries) = folder().ok().and_then(|folder| fs::read_dir(folder).ok()) else { return 0 };
    for entry in entries.flatten() {
        if let Ok(mut stream) = UnixStream::connect(entry.path()).await
            && write_frame(&mut stream, &Request::Stop {}).await.is_ok()
        {
            // It hangs up when it is gone.
            let _ = timeout(Duration::from_secs(10), stream.read(&mut [0])).await;
            stopped += 1;
        }
    }
    stopped
}

/// Serves runs of `directory` until nobody has asked for one in a while.
pub async fn serve(directory: PathBuf) -> Result<()> {
    let address = address(&directory)?;
    if UnixStream::connect(&address).await.is_ok() {
        return Ok(());
    }
    let failed = || Error::io(format!("cannot listen on {}", address.display()));
    let _ = fs::remove_file(&address);
    let engine = Engine::new(directory)?;
    let listener = UnixListener::bind(&address).map_err(failed())?;
    // Whoever started it reads until here.
    let nothing = fs::File::options().write(true).open("/dev/null").map_err(failed())?;
    // SAFETY: both are open files of ours.
    unsafe { libc::dup2(nothing.as_raw_fd(), libc::STDERR_FILENO) };
    let (engine, stop) = (Arc::new(Mutex::new(engine)), Arc::new(Notify::new()));
    let turn = Arc::new(Mutex::new(false));
    loop {
        let accepted = tokio::select! {
            () = stop.notified() => break,
            accepted = timeout(IDLE, listener.accept()) => accepted,
        };
        match accepted {
            Ok(Ok((stream, _))) => {
                let (engine, stop, turn) = (Arc::clone(&engine), Arc::clone(&stop), Arc::clone(&turn));
                tokio::spawn(async move {
                    if !answer(stream, &engine, &turn).await {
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

/// Handles one connection and answers whether the session can go on. A run has the `turn` until its caller
/// knows how it ended; the engine is busy for a moment longer, getting ready for the next one. The `turn` says
/// whether the session is ending, and takes no more runs.
async fn answer(stream: UnixStream, engine: &Mutex<Engine>, turn: &Mutex<bool>) -> bool {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let options = match read_frame(&mut reader, &mut String::new()).await {
        Ok(Some(Request::Run(options))) => options,
        Ok(Some(Request::Stop {})) => {
            let _turn = turn.try_lock();
            let_go(engine).await;
            return false;
        }
        Ok(None) | Err(_) => return true,
    };
    let Some(mut is_ending) = turn.try_lock().ok().filter(|is_ending| !**is_ending) else {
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
        .filter(|(name, _)| name == "PATH" || name == "NODE_OPTIONS" || name.to_string_lossy().starts_with("EVERYTEST_"))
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
        let turn = Mutex::new(false);
        let _getting_ready = engine.lock().await;
        let reply = async || {
            let (mut caller, session) = UnixStream::pair().unwrap();
            write_frame(&mut caller, &Request::Run(Box::default())).await.unwrap();
            let (mut reader, mut buffer) = (BufReader::new(caller), String::new());
            tokio::select! {
                _ = answer(session, &engine, &turn) => {}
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
