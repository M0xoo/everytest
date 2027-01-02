//! A program on another machine as a stream of bytes, whichever connection carries it.

use std::{
    collections::HashMap,
    env,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};

use everytest_engine::{Error, Result, Tied};
use everytest_protocol::{
    ErrorCode, Method, PluginError, SessionId,
    connection::{DATA, Data, ENDED, Ended, SAID, START, Said, Start, Target, WRITE},
    from_json,
};
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream},
    process::{Child, Command},
    sync::mpsc,
    time::timeout,
};

use crate::{
    client::{Attempt, Trouble},
    machines::{Connection, Machine},
    plugin::{Event, Plugin, apart},
};

/// What a plugin for sandboxes has among its `kinds`.
pub const SANDBOX: &str = "sandbox";
/// Later sandboxes with the name it gets as their option `from` begin as this one is now.
const KEEP: &str = "keep";
/// Says whether there can be a sandbox at all.
const CHECK: &str = "check";
/// How long a sandbox may take to end.
const LAST_WORDS: Duration = Duration::from_secs(5);
/// How much is on its way inside of this process.
const ROOM: usize = 64 * 1024;
/// How much of what a connection says is worth keeping.
const SAID_LINES: usize = 12;

/// What the connection, or the program over there, told people.
#[derive(Clone, Default)]
pub struct Told(Arc<Mutex<Lines>>);

#[derive(Default)]
struct Lines {
    all: Vec<String>,
    /// How many of the last ones nobody has asked for yet.
    new: usize,
}

impl Told {
    pub fn add(&self, line: &str) {
        let mut lines = self.0.lock().unwrap();
        if !line.trim().is_empty() {
            lines.all.push(line.trim_end().to_owned());
            lines.new += 1;
        }
        let extra = lines.all.len().saturating_sub(SAID_LINES);
        lines.all.drain(..extra);
    }

    fn replace(&self, line: String) {
        *self.0.lock().unwrap() = Lines { all: vec![line], new: 1 };
    }

    pub fn text(&self) -> String {
        self.0.lock().unwrap().all.join("\n    ")
    }

    /// What came since this was asked last.
    pub fn news(&self) -> String {
        let mut lines = self.0.lock().unwrap();
        let from = lines.all.len().saturating_sub(std::mem::take(&mut lines.new));
        lines.all[from..].join("\n    ")
    }
}

pub struct Stream {
    pub reader: Box<dyn AsyncRead + Send + Unpin>,
    pub writer: Box<dyn AsyncWrite + Send + Unpin>,
    pub told: Told,
    pub ends: Ends,
}

/// Ends the program when it is dropped.
pub enum Ends {
    /// What it started ends with it, but for the agent of this computer: its session goes on.
    Process {
        _tied: Option<Tied>,
        _process: Child,
    },
    Session {
        plugin: Arc<Plugin>,
        session: SessionId,
    },
}

impl Ends {
    /// Whether the machine was started for this connection, and ends with it.
    pub fn is_sandbox(&self) -> bool {
        matches!(self, Self::Session { plugin, .. } if plugin.manifest.kinds.iter().any(|kind| kind == SANDBOX))
    }

    /// Why there can be no sandbox, if its plugin knows.
    pub async fn check(&self) -> Option<String> {
        let Self::Session { plugin, session } = self else { return None };
        let checked = plugin.ask(Method::Call, Some(*session), Some(CHECK), &()).await;
        checked.err().filter(|error| error.code != ErrorCode::Unsupported).map(|error| error.message)
    }

    /// Keeps the sandbox under a name, which ends it. Answers whether its plugin can do that.
    pub async fn keep(&self, name: &str) -> Result<bool> {
        let Self::Session { plugin, session } = self else { return Ok(false) };
        match plugin.ask(Method::Call, Some(*session), Some(KEEP), &json!({ "name": name })).await {
            Ok(_) => Ok(true),
            Err(error) if error.code == ErrorCode::Unsupported => Ok(false),
            Err(error) => Err(Error::Setup(error.message)),
        }
    }

    /// Ends the sandbox and waits until nothing of it is left, which a plugin that is killed could not see to.
    pub async fn close(&self) {
        if let Self::Session { plugin, session } = self {
            let _ = timeout(LAST_WORDS, plugin.ask(Method::Close, Some(*session), None, &())).await;
        }
    }

    /// Breaks the connection the way a crash does.
    pub fn sever(&self) {
        if let Self::Session { plugin, .. } = self {
            plugin.kill();
        }
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        if let Self::Session { plugin, session } = self {
            plugin.tell(Method::Close, *session);
        }
    }
}

/// What starts programs on a machine.
#[derive(Clone)]
pub enum Way {
    Command(String),
    /// Starts the agent on this computer, with only these variables.
    Here(HashMap<String, String>),
    Plugin {
        plugin: Arc<Plugin>,
        target: Arc<Target>,
    },
}

impl Way {
    /// Starts `command`, a line for the shell of the machine. What is said until then is in `told` at once.
    pub async fn start(&self, command: &str, told: Told) -> Attempt<Stream> {
        match self {
            Self::Command(way) => Ok(through_process(shell(way, command), way, true, told)?),
            Self::Here(variables) => {
                let program = env::current_exe()
                    .map_err(|source| Error::Io { context: "cannot tell where EveryTest is".into(), source })?;
                let mut agent = Command::new(program);
                agent.arg("agent").env_clear().envs(variables);
                Ok(through_process(agent, "everytest agent", false, told)?)
            }
            Self::Plugin { plugin, target } => {
                let (ends, session, events) = open(plugin, target).await.map_err(refused)?;
                let stream = through_plugin(Arc::clone(plugin), session, events, ends, told);
                let start = Start { command: command.to_owned() };
                plugin.ask(Method::Call, Some(session), Some(START), &start).await.map_err(refused)?;
                Ok(stream)
            }
        }
    }
}

/// Opens a session, which ends when what is answered first is dropped.
pub async fn open(
    plugin: &Arc<Plugin>,
    target: &Target,
) -> std::result::Result<(Ends, SessionId, mpsc::UnboundedReceiver<Event>), PluginError> {
    let (session, events) = plugin.open(target).await?;
    Ok((Ends::Session { plugin: Arc::clone(plugin), session }, session, events))
}

fn refused(error: PluginError) -> Trouble {
    let said = Error::Setup(error.message);
    if error.code == ErrorCode::Invalid { Trouble::Refused(said) } else { Trouble::Final(said) }
}

/// How `machine` is reached; `directory` is where its file is.
pub fn target(machine: &Machine, directory: &Path) -> Target {
    let options = match &machine.connection {
        Connection::Plugin { options, .. } | Connection::Afar { options, .. } => options.clone(),
        Connection::Command(_) | Connection::Here(_) => serde_json::Map::new(),
    };
    Target { directory: directory.to_owned(), options }
}

fn through_process(mut shell: Command, way: &str, is_tied: bool, told: Told) -> Result<Stream> {
    shell.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    apart(&mut shell);
    let failed = |source| Error::Io { context: format!("cannot run `{way}`"), source };
    let mut process = shell.spawn().map_err(failed)?;
    let tied = if is_tied { Some(Tied::to(&process).map_err(failed)?) } else { None };
    let (Some(input), Some(output), Some(errors)) = (process.stdin.take(), process.stdout.take(), process.stderr.take()) else {
        return Err(Error::Setup(format!("`{way}` has no stdin or stdout")));
    };
    let listener = told.clone();
    tokio::spawn(async move {
        let mut lines = BufReader::new(errors).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            listener.add(&line);
        }
    });
    Ok(Stream { reader: Box::new(output), writer: Box::new(input), told, ends: Ends::Process { _tied: tied, _process: process } })
}

#[cfg(unix)]
fn shell(way: &str, command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", &format!("exec {way} \"$1\""), "sh", command]);
    shell
}

#[cfg(windows)]
fn shell(way: &str, command: &str) -> Command {
    let mut shell = Command::new("cmd");
    shell.raw_arg(format!("/D /S /C \"{way} \"{}\"\"", command.replace('"', "\\\"")));
    shell
}

fn through_plugin(
    plugin: Arc<Plugin>,
    session: SessionId,
    mut events: mpsc::UnboundedReceiver<Event>,
    ends: Ends,
    told: Told,
) -> Stream {
    let (reader, mut arrives) = tokio::io::duplex(ROOM);
    let (writer, leaves) = tokio::io::duplex(ROOM);
    let listener = told.clone();
    tokio::spawn(async move {
        while let Some((event, data)) = events.recv().await {
            let data = data.as_deref();
            match event.as_str() {
                DATA => match from_json::<Data>(data) {
                    Ok(Data { data }) if arrives.write_all(&data).await.is_ok() => {}
                    Ok(_) => break,
                    Err(error) => {
                        listener.replace(format!("the plugin sent data that is not in base64: {}", error.message));
                        break;
                    }
                },
                SAID => from_json::<Said>(data).iter().flat_map(|said| said.text.lines()).for_each(|line| listener.add(line)),
                ENDED => {
                    if let Ok(Ended { lost: Some(why), .. }) = from_json(data) {
                        listener.replace(why);
                    }
                    break;
                }
                _ => {}
            }
        }
    });
    tokio::spawn(pass_on(leaves, plugin, session));
    Stream { reader: Box::new(reader), writer: Box::new(writer), told, ends }
}

async fn pass_on(mut leaves: DuplexStream, plugin: Arc<Plugin>, session: SessionId) {
    let mut buffer = vec![0; ROOM];
    while let Ok(count @ 1..) = leaves.read(&mut buffer).await {
        let data = Data { data: buffer[..count].to_vec() };
        if plugin.ask(Method::Call, Some(session), Some(WRITE), &data).await.is_err() {
            break;
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::time::Duration;

    use tokio::time::timeout;

    use super::*;

    #[tokio::test]
    async fn what_a_command_started_ends_with_it() {
        let way = "ping -n 60 127.0.0.1 &rem";
        let Stream { mut reader, writer, ends, .. } = through_process(shell(way, ""), way, true, Told::default()).unwrap();
        reader.read_u8().await.unwrap();
        drop((writer, ends));
        timeout(Duration::from_secs(10), reader.read_to_end(&mut Vec::new())).await.expect("ping lives on").unwrap();
    }
}
