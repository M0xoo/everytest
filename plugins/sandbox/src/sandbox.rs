//! The plugin: a connection to a machine that is started for it, and that ends with it.

use std::{
    sync::{Arc, Mutex as Held},
    time::Duration,
};

use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result, Setting,
    connection::{DATA, Data, ENDED as OVER, Ended, KIND, SAID as TOLD, START, Said, Start, Target, WRITE},
    from_json, to_json,
};
use serde::Deserialize;
use serde_json::value::RawValue;
use tokio::{io::WriteHalf, sync::Mutex, task::JoinHandle};

use crate::{
    machine::{self, Machine, Pipe},
    options::{ALL, Options, is_name},
    talk::{MOST, OUTPUT, SAID, ended, next_piece, send_piece},
};

/// What a sandbox has among its kinds, besides that of a connection.
const SANDBOX: &str = "sandbox";
/// Answers nothing if this computer can run a sandbox, else fails with the reason.
const CHECK: &str = "check";
/// Gets a [`Name`]. Later sandboxes with that name as `from` begin as this one is now. This one ends.
const KEEP: &str = "keep";

#[derive(Deserialize)]
struct Name {
    name: String,
}

pub struct Sandbox;

pub struct Session {
    events: Events,
    /// Until the machine is started.
    options: Held<Option<Options>>,
    machine: Arc<Mutex<Option<Machine>>>,
    /// The limit that ended it, in a sentence.
    ended_by: Arc<Held<Option<String>>>,
    clock: Held<Option<JoinHandle<()>>>,
    input: Mutex<Option<WriteHalf<Pipe>>>,
    follows: Held<Option<JoinHandle<()>>>,
}

impl Plugin for Sandbox {
    type Session = Session;

    fn name(&self) -> &str {
        "vm"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        Vec::new()
    }

    fn kinds(&self) -> Vec<String> {
        vec![KIND.to_owned(), SANDBOX.to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        Some(ALL.map(|(name, description)| Setting { name: name.to_owned(), description: description.to_owned() }).to_vec())
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Session> {
        let Target { options, .. } = from_json(config)?;
        let options = Options::read(&options).map_err(PluginError::invalid)?;
        // Said at once, so that whoever asks can go on without it.
        options.from.as_deref().map_or(Ok(()), machine::find_kept).map_err(PluginError::invalid)?;
        Ok(Session {
            events,
            options: Held::new(Some(options)),
            machine: Arc::default(),
            ended_by: Arc::default(),
            clock: Held::default(),
            input: Mutex::default(),
            follows: Held::default(),
        })
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            CHECK => machine::check().map_err(PluginError::invalid)?,
            START => session.start(&from_json::<Start>(params)?.command).await?,
            WRITE => {
                let mut input = session.input.lock().await;
                let input = input.as_mut().ok_or_else(|| PluginError::invalid("nothing was started"))?;
                for piece in from_json::<Data>(params)?.data.chunks(MOST) {
                    let sent = send_piece(input, piece).await;
                    sent.map_err(|error| PluginError::closed(format!("the sandbox is gone: {error}")))?;
                }
            }
            KEEP => {
                let Name { name } = from_json(params)?;
                if !is_name(&name) {
                    return Err(PluginError::invalid("the name of a sandbox has only letters, digits and `-`"));
                }
                let machine = session.machine.lock().await.take();
                let machine = machine.ok_or_else(|| PluginError::invalid("nothing was started, so there is nothing to keep"))?;
                machine.keep(&name).await.map_err(PluginError::internal)?;
            }
            _ => return Err(PluginError::unsupported(action)),
        }
        to_json(&())
    }

    async fn close(&self, session: &Session) -> Result<()> {
        for task in [&session.follows, &session.clock].into_iter().filter_map(|task| task.lock().unwrap().take()) {
            task.abort();
        }
        session.input.lock().await.take();
        session.machine.lock().await.take();
        Ok(())
    }
}

impl Session {
    async fn start(&self, command: &str) -> Result<()> {
        let mut machine = self.machine.lock().await;
        let options = self.options.lock().unwrap().take();
        if let Some(options) = options {
            machine::check().map_err(PluginError::invalid)?;
            let say = |text: String| emit(&self.events, TOLD, &Said { text });
            let (minutes, may_leave, events) = (options.minutes, options.may_leave, self.events.clone());
            let on_limit = Box::new(move || {
                let text = format!("The sandbox may send no more: it reached its limit, `may-leave: {may_leave}` MB");
                emit(&events, TOLD, &Said { text });
            });
            *machine = Some(Machine::open(options, on_limit, &say).await.map_err(PluginError::internal)?);
            let (runs, ended_by) = (self.machine.clone(), self.ended_by.clone());
            *self.clock.lock().unwrap() = Some(tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(minutes * 60)).await;
                let why = format!("the sandbox was stopped: it reached its limit, `minutes: {minutes}`");
                *ended_by.lock().unwrap() = Some(why);
                runs.lock().await.take();
            }));
        }
        let running = machine.as_ref().ok_or_else(|| {
            let why = self.ended_by.lock().unwrap().clone();
            PluginError::closed(why.unwrap_or_else(|| "the sandbox has ended".to_owned()))
        })?;
        let pipe = running.run(command).await.map_err(PluginError::internal)?.0;
        let (mut reader, writer) = tokio::io::split(pipe);
        *self.input.lock().await = Some(writer);
        let (events, ended_by) = (self.events.clone(), self.ended_by.clone());
        let follows = tokio::spawn(async move {
            // Said in whole lines, as whoever hears it adds the ends.
            let mut rest = Vec::new();
            let over = loop {
                let piece = match next_piece(&mut reader).await {
                    Ok(piece) => piece,
                    Err(error) => {
                        let why = ended_by.lock().unwrap().clone();
                        break Ended { code: None, lost: Some(why.unwrap_or_else(|| format!("the machine is gone: {error}"))) };
                    }
                };
                if let Some(code) = ended(&piece) {
                    break Ended { code: Some(code), lost: None };
                }
                match piece.split_first() {
                    Some((&OUTPUT, data)) => emit(&events, DATA, &Data { data: data.to_vec() }),
                    Some((&SAID, text)) => {
                        rest.extend(text);
                        if let Some(end) = rest.iter().rposition(|byte| *byte == b'\n') {
                            let lines: Vec<_> = rest.drain(..=end).collect();
                            emit(&events, TOLD, &Said { text: String::from_utf8_lossy(&lines[..end]).into_owned() });
                        }
                    }
                    _ => {}
                }
            };
            if !rest.is_empty() {
                emit(&events, TOLD, &Said { text: String::from_utf8_lossy(&rest).into_owned() });
            }
            emit(&events, OVER, &over);
        });
        *self.follows.lock().unwrap() = Some(follows);
        Ok(())
    }
}

fn emit(events: &Events, name: &str, data: &impl serde::Serialize) {
    if let Ok(data) = to_json(data) {
        events.emit(name, data);
    }
}
