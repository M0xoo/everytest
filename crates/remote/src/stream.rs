//! A program on another machine as a stream of bytes, whichever connection carries it.

use std::{
    path::Path,
    process::Stdio,
    sync::{Arc, Mutex},
};

use everytest_engine::{Error, Result};
use everytest_protocol::{
    ErrorCode, Method, PluginError, SessionId,
    connection::{DATA, Data, ENDED, Ended, SAID, START, Said, Start, Target, WRITE},
    from_json,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, DuplexStream},
    process::{Child, Command},
    sync::mpsc,
};

use crate::{
    client::{Attempt, Trouble},
    machines::{Connection, Machine},
    plugin::{Event, Plugin},
    together::Together,
};

/// How much is on its way inside of this process.
const ROOM: usize = 64 * 1024;
/// How much of what a connection says is worth keeping.
const SAID_LINES: usize = 12;

/// What the connection, or the program over there, told people.
#[derive(Clone, Default)]
pub struct Told(Arc<Mutex<Vec<String>>>);

impl Told {
    fn add(&self, line: &str) {
        let mut lines = self.0.lock().unwrap();
        if !line.trim().is_empty() {
            lines.push(line.trim_end().to_owned());
        }
        let extra = lines.len().saturating_sub(SAID_LINES);
        lines.drain(..extra);
    }

    fn replace(&self, line: String) {
        *self.0.lock().unwrap() = vec![line];
    }

    pub fn text(&self) -> String {
        self.0.lock().unwrap().join("\n    ")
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
    Process { process: Box<Child>, _together: Together },
    Session { plugin: Arc<Plugin>, session: SessionId },
}

impl Ends {
    /// Breaks the connection the way a crash does.
    pub fn sever(&self) {
        if let Self::Session { plugin, .. } = self {
            plugin.kill();
        }
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        match self {
            Self::Process { process, .. } => end(process),
            Self::Session { plugin, session } => plugin.tell(Method::Close, *session),
        }
    }
}

/// What starts programs on a machine.
#[derive(Clone)]
pub enum Way {
    Command(String),
    Plugin { plugin: Arc<Plugin>, target: Arc<Target> },
}

impl Way {
    /// Starts `command`, a line for the shell of the machine.
    pub async fn start(&self, command: &str) -> Attempt<Stream> {
        match self {
            Self::Command(way) => Ok(through_command(way, command)?),
            Self::Plugin { plugin, target } => {
                let failed = |error: PluginError| Error::Setup(error.message);
                let (session, events) = plugin.open(&**target).await.map_err(|error| match error.code {
                    ErrorCode::Invalid => Trouble::Refused(failed(error)),
                    _ => Trouble::Final(failed(error)),
                })?;
                let ends = Ends::Session { plugin: Arc::clone(plugin), session };
                let start = Start { command: command.to_owned() };
                plugin.ask(Method::Call, Some(session), Some(START), &start).await.map_err(failed)?;
                Ok(through_plugin(Arc::clone(plugin), session, events, ends))
            }
        }
    }
}

/// How `machine` is reached; `directory` is where its file is.
pub fn target(machine: &Machine, directory: &Path) -> Target {
    let options = match &machine.connection {
        Connection::Plugin { options, .. } => options.clone(),
        Connection::Command(_) => serde_json::Map::new(),
    };
    Target { directory: directory.to_owned(), options }
}

fn through_command(way: &str, command: &str) -> Result<Stream> {
    let mut shell = shell(way, command);
    shell.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    apart(&mut shell);
    let failed = |source| Error::Io { context: format!("cannot run `{way}`"), source };
    let mut process = shell.spawn().map_err(failed)?;
    let together = Together::with(&process).map_err(failed)?;
    let (Some(input), Some(output), Some(errors)) = (process.stdin.take(), process.stdout.take(), process.stderr.take()) else {
        return Err(Error::Setup(format!("`{way}` has no stdin or stdout")));
    };
    let told = Told::default();
    let listener = told.clone();
    tokio::spawn(async move {
        let mut lines = BufReader::new(errors).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            listener.add(&line);
        }
    });
    Ok(Stream {
        reader: Box::new(output),
        writer: Box::new(input),
        told,
        ends: Ends::Process { process: Box::new(process), _together: together },
    })
}

/// Keeps Ctrl-C from a program that connects: the terminal would tell it as well, and the machine has yet to hear of it.
pub fn apart(command: &mut Command) {
    #[cfg(unix)]
    command.process_group(0);
    #[cfg(windows)]
    command.creation_flags(0x200); // CREATE_NEW_PROCESS_GROUP
}

/// Ends a program that was started [`apart`], and what it started itself, such as the `ssh` to a jump host.
pub fn end(process: &mut Child) {
    #[cfg(unix)]
    if let Some(id) = process.id().and_then(|id| i32::try_from(id).ok()) {
        // SAFETY: only sends a signal. Nobody waited for the process yet, so the number is still its own.
        unsafe { libc::kill(-id, libc::SIGKILL) };
    }
    let _ = process.start_kill();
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

fn through_plugin(plugin: Arc<Plugin>, session: SessionId, mut events: mpsc::UnboundedReceiver<Event>, ends: Ends) -> Stream {
    let told = Told::default();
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
        let Stream { mut reader, writer, ends, .. } = through_command("ping -n 60 127.0.0.1 &rem", "").unwrap();
        reader.read_u8().await.unwrap();
        drop((writer, ends));
        timeout(Duration::from_secs(10), reader.read_to_end(&mut Vec::new())).await.expect("ping lives on").unwrap();
    }
}
