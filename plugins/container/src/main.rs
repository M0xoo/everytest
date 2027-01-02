//! Runs tests in a container of Docker or Podman that is started for them alone. It shares its kernel with this computer.

mod engine;
mod options;

use std::{
    collections::HashMap,
    io,
    sync::{
        Arc, Mutex as Held,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result, Setting,
    connection::{Data, ENDED, Ended, KIND, Ports, REACH, Reached, SAID, SANDBOX, START, Said, Start, Target, WRITE},
    from_json,
    program::{emit, follow},
    serve, to_json,
};
use serde::Deserialize;
use serde_json::value::RawValue;
use tokio::{io::AsyncWriteExt, process::ChildStdin, sync::Mutex, task::JoinHandle, time::sleep};

use crate::{
    engine::Container,
    options::{ALL, Options, is_name},
};

/// Answers nothing if this computer can run a container, else fails with the reason.
const CHECK: &str = "check";
/// Gets a [`Name`]. Later containers with that name as `from` begin with the files that this one has now. This one ends.
const KEEP: &str = "keep";

#[derive(Deserialize)]
struct Name {
    name: String,
}

struct Containers;

struct Session {
    events: Events,
    options: Options,
    container: Arc<Mutex<Option<Container>>>,
    /// Whether it ran for as long as it may.
    is_late: Arc<AtomicBool>,
    input: Mutex<Option<ChildStdin>>,
    tasks: Held<Vec<JoinHandle<()>>>,
}

impl Plugin for Containers {
    type Session = Session;

    fn name(&self) -> &str {
        "container"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn about(&self) -> &str {
        "a container started for this run alone. It has the kernel of its computer, so run no code in it that means harm."
    }

    fn actions(&self) -> Vec<Action> {
        Vec::new()
    }

    fn kinds(&self) -> Vec<String> {
        [KIND, SANDBOX].map(str::to_owned).to_vec()
    }

    fn options(&self) -> Option<Vec<Setting>> {
        Some(ALL.map(|(name, description)| Setting { name: name.to_owned(), description: description.to_owned() }).to_vec())
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Session> {
        let Target { options, .. } = from_json(config)?;
        let options = Options::read(&options).map_err(PluginError::invalid)?;
        // Said at once, so that whoever asks can go on without it.
        if let Some(from) = &options.from {
            engine::find_kept(from).await.map_err(PluginError::invalid)?;
        }
        Ok(Session {
            events,
            options,
            container: Arc::default(),
            is_late: Arc::default(),
            input: Mutex::default(),
            tasks: Held::default(),
        })
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            CHECK => engine::check().await.map_err(PluginError::invalid)?,
            START => session.start(&from_json::<Start>(params)?.command).await?,
            WRITE => {
                let mut input = session.input.lock().await;
                let input = input.as_mut().ok_or_else(|| PluginError::invalid("nothing was started"))?;
                let written = input.write_all(&from_json::<Data>(params)?.data).await;
                written.map_err(|error| PluginError::closed(format!("the program has ended: {error}")))?;
            }
            KEEP => {
                let Name { name } = from_json(params)?;
                if !is_name(&name) {
                    return Err(PluginError::invalid("the name of a sandbox has only letters, digits and `-`"));
                }
                let container = session.container.lock().await.take();
                let container = container.ok_or_else(|| PluginError::invalid("nothing runs, so there is nothing to keep"))?;
                container.keep(&name).await.map_err(PluginError::internal)?;
            }
            REACH => {
                let Ports { ports } = from_json(params)?;
                let container = session.container.lock().await;
                let places = match container.as_ref() {
                    Some(container) => container.reach(&ports).await.map_err(PluginError::internal)?,
                    None => HashMap::new(),
                };
                return to_json(&Reached { places });
            }
            _ => return Err(PluginError::unsupported(action)),
        }
        to_json(&())
    }

    async fn close(&self, session: &Session) -> Result<()> {
        session.tasks.lock().unwrap().drain(..).for_each(|task| task.abort());
        session.input.lock().await.take();
        let container = session.container.lock().await.take();
        if let Some(container) = container {
            container.end().await;
        }
        Ok(())
    }
}

impl Session {
    async fn start(&self, command: &str) -> Result<()> {
        let mut container = self.container.lock().await;
        if container.is_none() {
            let say = |text: String| emit(&self.events, SAID, &Said { text });
            *container = Some(Container::open(&self.options, &say).await.map_err(PluginError::internal)?);
            let (runs, is_late, minutes) = (Arc::clone(&self.container), Arc::clone(&self.is_late), self.options.minutes);
            self.tasks.lock().unwrap().push(tokio::spawn(async move {
                sleep(Duration::from_secs(minutes * 60)).await;
                is_late.store(true, Ordering::Relaxed);
                let container = runs.lock().await.take();
                if let Some(container) = container {
                    container.end().await;
                }
            }));
        }
        let running = container.as_ref().ok_or_else(|| PluginError::closed("the container has ended"))?;
        let mut process = running.run(command).map_err(PluginError::internal)?;
        *self.input.lock().await = process.stdin.take();
        let (events, runs, is_late) = (self.events.clone(), Arc::clone(&self.container), Arc::clone(&self.is_late));
        let minutes = self.options.minutes;
        self.tasks.lock().unwrap().push(tokio::spawn(async move {
            let code = follow(process, &events).await;
            let lost = if is_late.load(Ordering::Relaxed) {
                Some(format!("the container was stopped: it reached its limit, `minutes: {minutes}`"))
            } else {
                let is_on = match &*runs.lock().await {
                    Some(container) => container.is_on().await,
                    None => true,
                };
                (!is_on).then(|| "the container has ended".to_owned())
            };
            emit(&events, ENDED, &Ended { code: code.filter(|_| lost.is_none()), lost });
        }));
        Ok(())
    }
}

#[tokio::main]
async fn main() -> io::Result<()> {
    serve(Containers).await
}
