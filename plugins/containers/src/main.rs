//! Gives each run of a server a container of its own, with the Docker of the computer that the server runs on.
//!
//! Docker itself knows which are on, so nothing is kept here, and it does not matter if the server is started again.

mod way;

use std::{
    process::Stdio,
    sync::{Arc, Mutex},
};

use everytest_plugin_sdk::{
    Action, Events, Json, Plugin, PluginError, Result, Setting,
    connection::{self, Data, Target, WRITE},
    from_json,
    machines::{self, LIST, List, OFFER, Offer, START, STOP, Start, Started, Stop, Stopped, Wants},
    serve, to_json,
};
use serde::Deserialize;
use serde_json::{Value, value::RawValue};
use tokio::process::Command;
use way::Way;

/// What each container has besides its name, so that no other is ever touched.
const OWNER: &str = "everytest.owner";
const NAME: &str = "everytest.name";
/// All of them are in this network, in which none reaches another.
const NETWORK: &str = "everytest-machines";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    image: String,
    #[serde(default = "two", deserialize_with = "number")]
    processors: u32,
    #[serde(default = "four", deserialize_with = "number")]
    memory: u32,
    machine: Option<String>,
}

fn two() -> u32 {
    2
}

fn four() -> u32 {
    4
}

/// Also takes it as text, as a command has it.
fn number<'de, D: serde::Deserializer<'de>>(given: D) -> std::result::Result<u32, D::Error> {
    let given = Value::deserialize(given)?;
    let number = given.as_u64().or_else(|| given.as_str()?.parse().ok()).and_then(|number| u32::try_from(number).ok());
    number.filter(|number| *number > 0).ok_or_else(|| serde::de::Error::custom(format!("{given} is no whole number above 0")))
}

/// How far the image is.
enum Image {
    Unknown,
    Coming,
    There,
    Failed(PluginError),
}

struct Containers {
    image: Arc<Mutex<Image>>,
}

enum Session {
    Way(Way),
    Place(Options),
}

/// Has Docker do something, and answers what it printed.
async fn docker(words: &[&str]) -> Result<String> {
    let output = Command::new("docker").args(words).stdin(Stdio::null()).kill_on_drop(true).output().await;
    let output = output.map_err(|error| PluginError::internal(format!("cannot run `docker`: {error}")))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(PluginError::internal(format!("docker {}: {}", words.first().unwrap_or(&""), said.trim())))
}

/// What keeps containers from starting.
async fn problem(image: &str) -> Option<String> {
    if let Err(error) = docker(&["version", "--format", "{{.Server.Version}}"]).await {
        let is_denied = error.message.contains("permission denied");
        let allow = ". Let the user of the server use Docker: sudo usermod --append --groups docker everytest";
        return Some(format!("{}{}", error.message, if is_denied { allow } else { "" }));
    }
    let is_there = docker(&["image", "inspect", "--format", "{{.Id}}", image]).await.is_ok();
    (!is_there).then(|| format!("the image {image} is not on this computer yet. `docker pull {image}` gets it, or says why not"))
}

/// What Docker calls the machine `name`.
fn called(name: &str) -> Result<String> {
    let is_plain = !name.is_empty() && name.chars().all(|letter| letter.is_ascii_alphanumeric() || "_-.".contains(letter));
    is_plain
        .then(|| format!("everytest-{name}"))
        .ok_or_else(|| PluginError::invalid(format!("{name:?} is no name for a machine")))
}

impl Containers {
    /// Whether the image is there. If not, it is on its way, which can take longer than a server waits for an answer.
    async fn has(&self, image: &str) -> Result<bool> {
        let is_first = {
            let mut known = self.image.lock().unwrap();
            match std::mem::replace(&mut *known, Image::Coming) {
                Image::Unknown => true,
                Image::Coming => return Ok(false),
                Image::There => {
                    *known = Image::There;
                    false
                }
                // The next one who asks tries again.
                Image::Failed(error) => {
                    *known = Image::Unknown;
                    return Err(error);
                }
            }
        };
        if !is_first {
            return Ok(true);
        }
        if docker(&["image", "inspect", "--format", "{{.Id}}", image]).await.is_ok() {
            *self.image.lock().unwrap() = Image::There;
            return Ok(true);
        }
        let (known, image) = (self.image.clone(), image.to_owned());
        tokio::spawn(async move {
            let pulled = docker(&["pull", "--quiet", &image]).await;
            *known.lock().unwrap() = pulled.map_or_else(Image::Failed, |_| Image::There);
        });
        Ok(false)
    }

    async fn start(&self, options: &Options, start: Start) -> Result<Started> {
        let Start { owner, name, seconds, wants: Wants { system, processor, memory, region, labels } } = start;
        if region.is_some() || !labels.is_empty() {
            return Err(PluginError::invalid("nobody can choose a region or labels here"));
        }
        if system.is_some_and(|system| system != "linux") {
            return Err(PluginError::invalid("containers have Linux"));
        }
        if memory.is_some_and(|memory| memory > options.memory) {
            return Err(PluginError::invalid(format!("each container has {} GB", options.memory)));
        }
        if let Some(processor) = processor {
            let has = docker(&["version", "--format", "{{.Server.Arch}}"]).await?.replace("amd64", "x64");
            if processor != has {
                return Err(PluginError::invalid(format!("this computer has {has}")));
            }
        }
        let called = called(&name)?;
        if !self.has(&options.image).await? {
            return Ok(Started {
                is_on: false,
                why: Some(format!("the image {} is on its way to the computer of the server", options.image)),
            });
        }
        // It fails if there is one already.
        let no_talk = "com.docker.network.bridge.enable_icc=false";
        let made = docker(&["network", "create", "--driver", "bridge", "--opt", no_talk, NETWORK]).await;
        let (is_its, is_named) = (format!("{OWNER}={owner}"), format!("{NAME}={name}"));
        let (processors, memory, seconds) = (options.processors.to_string(), format!("{}g", options.memory), seconds.to_string());
        let run = [
            "run",
            "--detach",
            "--rm",
            "--init",
            "--pull",
            "never",
            "--name",
            &called,
            "--label",
            &is_its,
            "--label",
            &is_named,
            "--network",
            NETWORK,
            "--cpus",
            &processors,
            "--memory",
            &memory,
            "--memory-swap",
            &memory,
            "--pids-limit",
            "4096",
            // A browser needs more than the 64 MB that Docker gives.
            "--shm-size",
            "1g",
            // No program gets more rights than it began with, or can pretend to be another container.
            "--security-opt",
            "no-new-privileges",
            "--cap-drop",
            "NET_RAW",
            // It ends with its first program, so by itself when the time is over.
            "--entrypoint",
            "sleep",
            &options.image,
            &seconds,
        ];
        let Err(error) = docker(&run).await else { return Ok(Started { is_on: true, why: None }) };
        if self.list(&List { owner }).await?.contains(&name) {
            return Ok(Started { is_on: true, why: None });
        }
        // Docker leaves one that it made and could not start.
        let _ = docker(&["rm", "--force", "--volumes", &called]).await;
        made.and(Err(error))
    }

    async fn stop(&self, Stop { owner, name }: Stop) -> Result<()> {
        if self.list(&List { owner }).await?.contains(&name) {
            let gone = docker(&["rm", "--force", "--volumes", &called(&name)?]).await;
            // It may have ended by itself in the meantime.
            gone.map(drop).or_else(|error| if error.message.contains("No such container") { Ok(()) } else { Err(error) })?;
        }
        Ok(())
    }

    async fn list(&self, List { owner }: &List) -> Result<Vec<String>> {
        let (filter, format) = (format!("label={OWNER}={owner}"), format!("{{{{.Label \"{NAME}\"}}}}"));
        let names = docker(&["ps", "--filter", &filter, "--format", &format]).await?;
        Ok(names.lines().map(str::to_owned).collect())
    }
}

impl Plugin for Containers {
    type Session = Session;

    fn name(&self) -> &str {
        "containers"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        Vec::new()
    }

    fn kinds(&self) -> Vec<String> {
        vec![machines::KIND.to_owned(), connection::KIND.to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        let setting = |name: &str, description: &str| Setting { name: name.to_owned(), description: description.to_owned() };
        Some(vec![
            setting("image", "The image of each container, with all that tests need, such as browsers"),
            setting("processors", "How many processors each can use; 2 if you say nothing"),
            setting("memory", "How many GB of memory each can use; 4 if you say nothing"),
            setting("machine", "The machine to connect to, which the server fills in"),
        ])
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Session> {
        let Target { options, .. } = from_json(config)?;
        let options: Options = serde_json::from_value(Value::Object(options))
            .map_err(|error| PluginError::invalid(format!("containers: {error}")))?;
        let Some(name) = &options.machine else {
            // So that the first run does not wait for it, if there is time until then.
            let _ = self.has(&options.image).await;
            return Ok(Session::Place(options));
        };
        let called = called(name)?;
        let is_on = docker(&["ps", "--quiet", "--filter", &format!("label={NAME}={name}")]).await?;
        if is_on.is_empty() {
            return Err(PluginError::invalid(format!("there is no machine {name}")));
        }
        Ok(Session::Way(Way::new(called, events)))
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match session {
            Session::Way(way) => match action {
                connection::START => to_json(&way.start(&from_json::<connection::Start>(params)?.command).await?),
                WRITE => to_json(&way.write(&from_json::<Data>(params)?.data).await?),
                _ => Err(PluginError::unsupported(action)),
            },
            Session::Place(options) => match action {
                OFFER => {
                    let (processors, memory) = (options.processors, options.memory);
                    let problems = problem(&options.image).await.into_iter().collect();
                    to_json(&Offer { processors, memory, start: 0.0, minute: 0.0, least: 0, problems })
                }
                START => to_json(&self.start(options, from_json(params)?).await?),
                STOP => {
                    self.stop(from_json(params)?).await?;
                    to_json(&Stopped::default())
                }
                LIST => to_json(&self.list(&from_json(params)?).await?),
                _ => Err(PluginError::unsupported(action)),
            },
        }
    }

    async fn close(&self, session: &Session) -> Result<()> {
        if let Session::Way(way) = session {
            way.end();
        }
        Ok(())
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    serve(Containers { image: Arc::new(Mutex::new(Image::Unknown)) }).await
}
