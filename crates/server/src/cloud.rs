//! Runs tests on a machine that the server gives for them: `everytest check --on everytest`.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use everytest_engine::{Error, Options, Output, Result, describe};
use everytest_remote::{Ending, Pass, Tells, Variables};
use reqwest::Method;
use tokio::{signal, sync::watch, time::sleep};

use crate::{
    api::{Heard, JobKey, OnMachine, State},
    send::{Beat, Failed, Proof, Sending, say, send, server},
};

/// What `--on` calls the machines of the server.
pub const NAME: &str = "everytest";
/// How often it looks whether there is a machine.
const PAUSE: Duration = Duration::from_millis(100);
/// The same for a run that waits for something, which can take long.
const LONG_PAUSE: Duration = Duration::from_secs(1);
/// How long the machine may take to tell the last of a run before the command does it.
const LAST: Duration = Duration::from_secs(5);
/// How often it is tried in a row, if the server cannot be reached.
const TRIES: u32 = 10;

fn setup(failed: Failed) -> Error {
    let (Failed::Refused(reason) | Failed::Unreachable(reason)) = failed;
    Error::Setup(reason)
}

pub async fn check(
    on: &str,
    proof: Option<Proof>,
    directory: &Path,
    mut options: Options,
    given: Variables,
    show: &(dyn Fn(Output) + Sync),
) -> Result<Ending> {
    everytest_remote::mark("begin");
    let proof = proof.ok_or_else(|| {
        Error::Setup(
            "--on everytest needs a key of a project in EVERYTEST_KEY. A page of the server makes one, under its keys".into(),
        )
    })?;
    // The machine ends with the run, so nothing can wait there.
    options.keep_after = None;
    options.is_alone = true;
    options.tells_where = options.record && !options.list;
    let mut sending = Sending::new(server()?, proof, PathBuf::new());
    let run = describe(directory.to_owned(), options.env.clone()).await;
    everytest_remote::mark("described");
    let id = sending.enlist(run, 1).await.map_err(setup)?;
    everytest_remote::mark("enlisted");
    if let Some(page) = &sending.page
        && options.tells_where
    {
        eprintln!("  It can be followed at {page}");
    }
    let waited = tokio::select! {
        waited = wait(&sending, &id) => waited,
        _ = signal::ctrl_c() => Ok(false),
    };
    let ended = match waited {
        Ok(true) => match on_machine(on, &mut sending, &id, directory, options, given, show).await {
            Ok(Ending::Stopped) => Ok(Ending::Stopped),
            // The machine itself told the server how it went.
            ended => match (state(&sending, &id).await, ended) {
                (Some(State::Running), Ok(Ending::Lost)) => {
                    eprintln!("  It goes on without this computer: {}", sending.page.unwrap_or_default());
                    return Ok(Ending::Lost);
                }
                (Some(state @ (State::Passed | State::Failed)), ended @ (Ok(Ending::Lost) | Err(_))) => {
                    if let Err(error) = ended {
                        eprintln!("  ! {error}");
                    }
                    eprintln!("  The tests ended without this computer: {}", sending.page.as_deref().unwrap_or_default());
                    Ok(if state == State::Passed { Ending::Passed } else { Ending::Failed })
                }
                (_, ended) => ended,
            },
        },
        Ok(false) => Ok(Ending::Stopped),
        Err(error) => Err(error),
    };
    // Nothing changes if it is over.
    let request = sending.server.request(Method::POST, &format!("/v1/runs/{id}/stop"));
    let _ = sending.ask::<()>(request).await;
    ended
}

async fn state(sending: &Sending, id: &str) -> Option<State> {
    let request = sending.server.request(Method::POST, &format!("/v1/runs/{id}/events?from=0"));
    sending.ask::<Heard>(request).await.ok().map(|heard| heard.state)
}

/// Waits until the run has a machine. An error says why it gets none.
async fn wait(sending: &Sending, id: &str) -> Result<bool> {
    let mut told = None;
    let mut tries = 0;
    loop {
        let mut pause = LONG_PAUSE;
        let request = sending.server.request(Method::POST, &format!("/v1/runs/{id}/events?from=0"));
        match sending.ask::<Heard>(request).await {
            Ok(Heard { state: State::Running, .. }) => {
                let request = sending.server.request(Method::POST, &format!("/v1/runs/{id}/reach"));
                match sending.ask::<OnMachine>(request).await {
                    Ok(OnMachine { is_on: true, .. }) => return Ok(true),
                    Ok(OnMachine { why, .. }) => {
                        let why = why.unwrap_or_else(|| "it is not on yet".into());
                        if told.as_ref() != Some(&why) {
                            eprintln!("  Waiting for its machine: {why}");
                            told = Some(why);
                        }
                    }
                    // If it is over by now, the next answer says why.
                    _ => {}
                }
                tries = 0;
            }
            Ok(Heard { state: State::Waiting, why, .. }) => {
                if why.is_none() {
                    pause = PAUSE;
                }
                if let Some(why) = why.filter(|why| told.as_ref() != Some(why)) {
                    eprintln!("  Waiting for a machine: {why}");
                    told = Some(why);
                }
                tries = 0;
            }
            Ok(Heard { why, .. }) => {
                let why = why.unwrap_or_else(|| "the server ended this run".into());
                return Err(Error::Setup(format!("there is no machine for this run: {why}")));
            }
            Err(Failed::Unreachable(_)) if tries < TRIES => tries += 1,
            Err(failed) => return Err(setup(failed)),
        }
        sleep(pause).await;
    }
}

async fn on_machine(
    on: &str,
    sending: &mut Sending,
    id: &str,
    directory: &Path,
    options: Options,
    given: Variables,
    show: &(dyn Fn(Output) + Sync),
) -> Result<Ending> {
    everytest_remote::mark("has a machine");
    let way = Pass { server: &sending.server.address, run: id, key: sending.key.as_deref().unwrap_or_default() };
    let place = everytest_remote::of_server(on, &way, directory)?;
    let token = sending.server.request(Method::POST, &format!("/v1/runs/{id}/token"));
    let JobKey { key } = sending.ask(token).await.map_err(setup)?;
    let tells = Tells { server: sending.server.address.clone(), run: id.to_owned(), key };
    let beat = Beat::new(sending, id);
    let kept = Mutex::new(None);
    let show = |output| match output {
        Output::Kept(folder) => *kept.lock().unwrap() = Some(folder),
        output => show(output),
    };
    let ended = everytest_remote::check(on, place, directory, options, given, Some(tells), &show).await;
    everytest_remote::mark("closed");
    drop(beat);
    let since = Instant::now();
    while matches!(ended, Ok(Ending::Passed | Ending::Failed)) && since.elapsed() < LAST {
        if matches!(state(sending, id).await, Some(State::Passed | State::Failed)) {
            everytest_remote::mark("the server knows");
            say(Ok(sending.page.clone()));
            return ended;
        }
        sleep(PAUSE).await;
    }
    if let Some(folder) = kept.into_inner().unwrap().filter(|folder| folder.is_dir()) {
        sending.folder = folder;
        let (_over, is_over) = watch::channel(true);
        say(send(sending, is_over).await);
    }
    ended
}
