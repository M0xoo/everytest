//! A program on another machine as a stream of bytes, whichever connection carries it.

use std::{
    collections::HashMap,
    env,
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use everytest_engine::{Error, Result, Tied};
use everytest_protocol::{
    ErrorCode, Method, PluginError, SessionId,
    connection::{DATA, Data, ENDED, Ended, Ports, REACH, Reached, SAID, SANDBOX, START, STAYS, Said, Start, Target, WRITE},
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
    plugin::{Event, Plugin, apart, received},
};

/// Later sandboxes with the name it gets as their option `from` begin as this one is now.
const KEEP: &str = "keep";
/// Says whether there can be a sandbox at all.
const CHECK: &str = "check";
/// How long a sandbox may take to end.
pub const LAST_WORDS: Duration = Duration::from_secs(5);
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
    /// What it started ends with it.
    Process {
        _tied: Tied,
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
        matches!(self, Self::Session { plugin, .. } if is(plugin, SANDBOX))
    }

    /// Whether a program there may go on without it.
    pub fn stays(&self) -> bool {
        matches!(self, Self::Session { plugin, .. } if is(plugin, STAYS))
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

    /// Where the sandbox reaches these ports of this computer itself. Its plugin need not know.
    pub async fn reach(&self, ports: &[u16]) -> HashMap<u16, String> {
        let Self::Session { plugin, session } = self else { return HashMap::new() };
        let asked = Ports { ports: ports.to_vec() };
        let answer = timeout(LAST_WORDS, plugin.ask(Method::Call, Some(*session), Some(REACH), &asked)).await;
        let reached = answer.ok().and_then(|answer| answer.ok()).and_then(|answer| from_json::<Reached>(answer.as_deref()).ok());
        reached.unwrap_or_default().places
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
    Plugin {
        plugin: Arc<Plugin>,
        target: Arc<Target>,
        /// Whether it runs on this computer.
        is_here: bool,
    },
}

impl Way {
    /// Starts `command`, a line for the shell of the machine that starts the agent `act`. What is said until then is in `told` at
    /// once.
    pub async fn start(&self, command: &str, act: &str, told: Told) -> Attempt<Stream> {
        match self {
            Self::Command(way) => Ok(through_process(shell(way, command), way, told)?),
            Self::Plugin { plugin, target, is_here } => {
                let (ends, session, events) = open(plugin, target).await.map_err(refused)?;
                let stream = through_plugin(plugin, session, events, ends, told);
                let here = if *is_here && is(plugin, SANDBOX) { agent(act)? } else { Vec::new() };
                let start = Start { command: command.to_owned(), here };
                plugin.ask(Method::Call, Some(session), Some(START), &start).await.map_err(refused)?;
                Ok(stream)
            }
        }
    }
}

/// Whether a plugin has `kind` among its `kinds`.
pub fn is(plugin: &Plugin, kind: &str) -> bool {
    plugin.manifest.kinds.iter().any(|known| known == kind)
}

/// The agent as a program of this computer, and its arguments.
fn agent(act: &str) -> Result<Vec<String>> {
    let program = env::current_exe().map_err(|source| Error::Io { context: "cannot tell where EveryTest is".into(), source })?;
    // A plugin that gets no such program still has the line for the shell.
    let Ok(program) = program.into_os_string().into_string() else { return Ok(Vec::new()) };
    Ok(vec![program, "agent".to_owned(), act.to_owned()])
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
        Connection::Command(_) => serde_json::Map::new(),
    };
    Target { directory: directory.to_owned(), options }
}

fn through_process(mut shell: Command, way: &str, told: Told) -> Result<Stream> {
    shell.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    apart(&mut shell);
    let failed = |source| Error::Io { context: format!("cannot run `{way}`"), source };
    let mut process = shell.spawn().map_err(failed)?;
    let tied = Tied::to(&process).map_err(failed)?;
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
    plugin: &Arc<Plugin>,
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
    tokio::spawn(pass_on(leaves, Arc::downgrade(plugin), session));
    Stream { reader: Box::new(reader), writer: Box::new(writer), told, ends }
}

/// Does not hold on to the plugin: EveryTest would end without waiting for it to clean up.
async fn pass_on(mut leaves: DuplexStream, plugin: Weak<Plugin>, session: SessionId) {
    let mut buffer = vec![0; ROOM];
    while let Ok(count @ 1..) = leaves.read(&mut buffer).await {
        let data = Data { data: buffer[..count].to_vec() };
        let Some(asked) = plugin.upgrade().map(|plugin| plugin.send(Method::Call, Some(session), Some(WRITE), &data)) else {
            break;
        };
        let Ok(answer) = asked else { break };
        if received(answer.await).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use everytest_protocol::{PROTOCOL_VERSION, Request, read_frame, write_frame};
    use tokio::io::{duplex, split};

    use super::*;
    use crate::plugin::Held;

    /// Nothing else runs between the two looks at it, as when Ctrl-C comes while a sandbox starts.
    #[tokio::test]
    async fn nobody_needs_a_plugin_once_its_stream_is_dropped() {
        let (ours, theirs) = duplex(ROOM);
        let (output, input) = split(ours);
        let answers = tokio::spawn(async move {
            let (heard, mut said) = split(theirs);
            let (mut heard, mut line) = (BufReader::new(heard), String::new());
            while let Ok(Some(Request { id, method, .. })) = read_frame(&mut heard, &mut line).await {
                let result = match method {
                    Method::Hello => {
                        json!({ "name": "room", "version": "1.0.0", "protocol": PROTOCOL_VERSION, "kinds": [SANDBOX] })
                    }
                    _ => json!(1),
                };
                write_frame(&mut said, &json!({ "id": id, "result": result })).await.unwrap();
            }
        });
        let plugin = Arc::new(Plugin::over(output, input, Held::Connection(Box::new(answers)), "room").await.unwrap());
        let needed = Arc::downgrade(&plugin);
        let target = Arc::new(Target { directory: "/".into(), options: serde_json::Map::new() });
        let way = Way::Plugin { plugin, target, is_here: false };
        let stream = way.start("true", "serve", Told::default()).await.ok().unwrap();
        assert!(needed.upgrade().is_some());
        drop((stream, way));
        assert!(needed.upgrade().is_none());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn what_a_command_started_ends_with_it() {
        let way = "ping -n 60 127.0.0.1 &rem";
        let Stream { mut reader, writer, ends, .. } = through_process(shell(way, ""), way, Told::default()).unwrap();
        reader.read_u8().await.unwrap();
        drop((writer, ends));
        timeout(Duration::from_secs(10), reader.read_to_end(&mut Vec::new())).await.expect("ping lives on").unwrap();
    }
}
