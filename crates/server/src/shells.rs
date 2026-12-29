//! Passes bytes between a command and a program that it started on the machine of its run.
//!
//! Down they go as the body of one long answer, up as one request after the other, so that every proxy takes them.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_protocol::{
    ErrorCode, PluginError, SessionId,
    connection::{DATA, ENDED, KIND, SAID},
};
use everytest_remote::plugin::Event;
use futures_util::{Stream, stream::unfold};
use tokio::{
    sync::mpsc::{self, Sender, UnboundedReceiver},
    time::{sleep, timeout},
};

use crate::{
    accounts::Accounts,
    api::{KeyFor, State},
    http::Refused,
    machines::Machines,
    runs::Kept,
    secret::random,
};

/// How often something goes down, so that the other side notices when nothing comes any more.
const BEAT: Duration = Duration::from_secs(5);
/// How much may wait for somebody who reads too slowly, in parts of at most 64 KB.
const MOST: usize = 512;
const PAUSE: Duration = Duration::from_millis(200);

#[derive(Default)]
pub struct Shells {
    /// Runs whose machine is not on yet.
    starting: Arc<Mutex<HashSet<String>>>,
    open: Mutex<HashMap<String, Shell>>,
}

struct Shell {
    run: String,
    session: SessionId,
}

/// The machine of a run is starting for as long as this is there.
pub struct Starting {
    all: Arc<Mutex<HashSet<String>>>,
    run: String,
}

impl Drop for Starting {
    fn drop(&mut self) {
        self.all.lock().unwrap().remove(&self.run);
    }
}

impl Shells {
    pub fn starting(&self, run: &str) -> Starting {
        self.starting.lock().unwrap().insert(run.to_owned());
        Starting { all: Arc::clone(&self.starting), run: run.to_owned() }
    }

    fn is_starting(&self, run: &str) -> bool {
        self.starting.lock().unwrap().contains(run)
    }
}

/// Ends a program when whoever started it is gone.
struct Open {
    accounts: Arc<Accounts>,
    name: String,
    session: SessionId,
}

impl Drop for Open {
    fn drop(&mut self) {
        if let Some(machines) = &self.accounts.machines {
            machines.shells.open.lock().unwrap().remove(&self.name);
            machines.opened.disconnect(self.session);
        }
    }
}

fn refused(error: PluginError) -> Refused {
    match error.code {
        ErrorCode::Invalid => Refused::invalid(error.message),
        _ => Refused::unavailable(format!("the machine cannot be reached: {}", error.message)),
    }
}

impl Accounts {
    /// The machines, if the run `id` has one of them.
    async fn machine_of(&self, key: &KeyFor, id: &str) -> Result<&Machines, Refused> {
        let run: Kept = self.own(key, id).await?.run.value;
        match (run.state(), &self.machines) {
            (State::Running, Some(machines)) if run.is_on => Ok(machines),
            (State::Waiting, _) => Err(Refused::conflict("this run has no machine yet")),
            (State::Running, _) => Err(Refused::conflict("this run has no machine")),
            _ => Err(Refused::conflict(run.why.unwrap_or_else(|| "this run is over".into()))),
        }
    }

    /// Starts `command` on the machine of a run, and answers the lines that tell what it does. The first one has the name under
    /// which it takes bytes.
    pub async fn shell(
        self: &Arc<Self>,
        key: &KeyFor,
        id: &str,
        command: String,
    ) -> Result<impl Stream<Item = String> + Send + use<>, Refused> {
        let machines = loop {
            let machines = self.machine_of(key, id).await?;
            if !machines.shells.is_starting(id) {
                break machines;
            }
            sleep(PAUSE).await;
        };
        if !machines.opened.is_also(KIND) {
            return Err(Refused::invalid("the machines of this server cannot be reached: their plugin is no `connection`"));
        }
        let (session, events) = machines.opened.connect(id, command).await.map_err(refused)?;
        let name = random()?;
        let open = Open { accounts: Arc::clone(self), name: name.clone(), session };
        machines.shells.open.lock().unwrap().insert(name.clone(), Shell { run: id.to_owned(), session });
        let (sender, lines) = mpsc::channel(1);
        tokio::spawn(async move {
            pass_down(name, events, sender).await;
            drop(open);
        });
        Ok(unfold(lines, async |mut lines| Some((lines.recv().await?, lines))))
    }

    pub async fn write_to_shell(&self, key: &KeyFor, id: &str, name: &str, bytes: Vec<u8>) -> Result<(), Refused> {
        let machines = self.machine_of(key, id).await?;
        let session = machines.shells.open.lock().unwrap().get(name).filter(|shell| shell.run == id).map(|shell| shell.session);
        let session = session.ok_or_else(|| Refused::not_found("the connection to this machine is over"))?;
        machines.opened.pass_on(session, bytes).await.map_err(refused)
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
