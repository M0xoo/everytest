//! Passes bytes between a command and a program that it started on the machine of its run.
//!
//! Down they go as the body of one long answer, up as one request after the other, so that every proxy takes them.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_engine::plugin::Event;
use everytest_protocol::{
    ErrorCode, PluginError,
    connection::{DATA, ENDED, KIND, SAID},
};
use futures_util::{Stream, stream::unfold};
use tokio::{
    sync::mpsc::{self, Sender, UnboundedReceiver},
    time::{sleep, timeout},
};

use crate::{
    accounts::Accounts,
    api::{KeyFor, OnMachine, State},
    http::Refused,
    machines::Machines,
    runs::Kept,
    secret::random,
    store::Joined,
};

/// How often something goes down, so that the other side notices when nothing comes any more.
const BEAT: Duration = Duration::from_secs(5);
/// How much may wait for somebody who reads too slowly, in parts of at most 64 KB.
const MOST: usize = 512;
const PAUSE: Duration = Duration::from_millis(200);

#[derive(Default)]
pub struct Shells {
    open: Mutex<HashMap<String, Shell>>,
}

struct Shell {
    run: String,
    program: Joined,
}

/// Ends a program when whoever started it is gone.
struct Open {
    accounts: Arc<Accounts>,
    name: String,
    program: Joined,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(machines) = &self.accounts.machines {
            machines.shells.open.lock().unwrap().remove(&self.name);
        }
        self.program.end();
    }
}

fn refused(plugin: &str, error: PluginError) -> Refused {
    match error.code {
        ErrorCode::Invalid => Refused::invalid(format!("the plugin {plugin} says: {}", error.message)),
        _ => {
            eprintln!("  ! machines: {error}");
            Refused::unavailable("the machine cannot be reached, and the log of the server says why")
        }
    }
}

impl Accounts {
    /// The machines, and which of them the run `id` has.
    async fn machine_of(&self, key: &KeyFor, id: &str) -> Result<(&Machines, String), Refused> {
        let run: Kept = self.own(key, id).await?.run.value;
        let its = run.machines.first().cloned();
        match (run.state(), &self.machines, its) {
            // What the tests left there can be fetched when they are over.
            (State::Running | State::Passed | State::Failed, Some(machines), Some(name)) if !run.is_let_go => {
                Ok((machines, name))
            }
            (State::Waiting, ..) => Err(Refused::conflict("this run has no machine yet")),
            (State::Running, ..) => Err(Refused::conflict("this run has no machine")),
            _ => Err(Refused::conflict(run.why.unwrap_or_else(|| "this run is over".into()))),
        }
    }

    /// How to get onto the machine of a run.
    pub async fn reach(&self, key: &KeyFor, id: &str) -> Result<OnMachine, Refused> {
        self.step().await;
        let (machines, name) = self.machine_of(key, id).await?;
        let (is_on, why) = self.going(&name).await?.map_or((false, None), |going| (going.is_on, going.why));
        let reach =
            if is_on { machines.reach(name).await.map_err(|error| refused(&machines.opened.title, error))? } else { None };
        Ok(OnMachine { is_on, why, reach })
    }

    /// Starts `command` on the machine of a run, and answers the lines that tell what it does. The first one has the name under
    /// which it takes bytes.
    pub async fn shell(
        self: &Arc<Self>,
        key: &KeyFor,
        id: &str,
        command: String,
    ) -> Result<impl Stream<Item = String> + Send + use<>, Refused> {
        let (machines, machine) = loop {
            let (machines, name) = self.machine_of(key, id).await?;
            if self.going(&name).await?.is_some_and(|going| going.is_on) {
                break (machines, name);
            }
            sleep(PAUSE).await;
        };
        if !machines.opened.is_also(KIND) {
            return Err(Refused::invalid("the machines of this server cannot be reached: their plugin is no `connection`"));
        }
        let (program, events) =
            machines.opened.connect(&machine, command).await.map_err(|error| refused(&machines.opened.title, error))?;
        let name = random()?;
        let open = Open { accounts: Arc::clone(self), name: name.clone(), program: program.clone() };
        machines.shells.open.lock().unwrap().insert(name.clone(), Shell { run: id.to_owned(), program });
        let (sender, lines) = mpsc::channel(1);
        tokio::spawn(async move {
            pass_down(name, events, sender).await;
            drop(open);
        });
        Ok(unfold(lines, async |mut lines| Some((lines.recv().await?, lines))))
    }

    pub async fn write_to_shell(&self, key: &KeyFor, id: &str, name: &str, bytes: Vec<u8>) -> Result<(), Refused> {
        let (machines, _) = self.machine_of(key, id).await?;
        let program =
            machines.shells.open.lock().unwrap().get(name).filter(|shell| shell.run == id).map(|shell| shell.program.clone());
        let program = program.ok_or_else(|| Refused::not_found("the connection to this machine is over"))?;
        program.pass_on(bytes).await.map_err(|error| refused(&machines.opened.title, error))
    }
}

async fn pass_down(name: String, mut events: UnboundedReceiver<Event>, lines: Sender<String>) {
    let mut line = format!("{}\n", serde_json::json!({ "shell": name }));
    loop {
        let is_last = line.starts_with(&format!("{{\"event\":\"{ENDED}\""));
        let mut sending = std::pin::pin!(lines.send(line));
        loop {
            tokio::select! {
                sent = &mut sending => match sent {
                    Ok(()) => break,
                    Err(_) => return,
                },
                () = sleep(PAUSE) => if events.len() > MOST { return },
            }
        }
        if is_last {
            return;
        }
        line = tokio::select! {
            () = lines.closed() => return,
            event = timeout(BEAT, events.recv()) => match event {
                Ok(Some((event, data))) if [DATA, SAID, ENDED].contains(&event.as_str()) => {
                    format!("{{\"event\":\"{event}\",\"data\":{}}}\n", data.as_deref().map_or("null", |data| data.get()))
                }
                Ok(None) => return,
                Ok(Some(_)) | Err(_) => "\n".to_owned(),
            },
        };
    }
}
