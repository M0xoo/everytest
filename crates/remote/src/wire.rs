//! What a computer and the agent on another machine say to each other: lines of JSON, some followed by bytes.

use std::{collections::HashMap, io, path::PathBuf};

use everytest_engine::{Options, parts::Line};
use everytest_protocol::{read_frame, write_frame};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncBufRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::tunnel::Piece;

/// What the first line of an agent starts with, as shells may print before it.
pub const GREETING: &str = "everytest-agent ";
/// The same when there is no EveryTest yet; the system and the processor follow.
pub const WANTS: &str = "everytest-wants ";

/// How long a message may be: a project of a million files has room.
const LONGEST: u64 = 256 << 20;
/// How many bytes may follow a message.
const MOST: usize = 8 << 20;

#[derive(Debug, Serialize, Deserialize)]
pub struct Hello {
    /// The names of the variables tests see there.
    pub variables: Vec<String>,
    /// How many bytes are free there.
    #[serde(default)]
    pub room: Option<u64>,
}

/// Whose files are meant.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    /// Different for every folder of every computer.
    pub key: String,
    /// What the folder is called.
    pub name: String,
    /// Where in it tests run, separated by `/`.
    pub directory: String,
    /// Whether a run ends when whoever started it is gone.
    #[serde(default)]
    pub is_bound: bool,
    /// The run to look at, if another computer began it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joins: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// From the folder of the project, separated by `/`.
    pub path: String,
    pub hash: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    File,
    Program,
    Link,
}

/// The server that gets to know what happens in a run.
#[derive(Clone, Serialize, Deserialize)]
pub struct Tells {
    pub server: String,
    /// What the run is called there.
    pub run: String,
    pub key: String,
}

impl std::fmt::Debug for Tells {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{} at {}", self.run, self.server)
    }
}

/// What the program gets that carries the pack of a project between its server and `folder`.
#[derive(Serialize, Deserialize)]
pub struct Packing {
    pub tells: Tells,
    pub folder: PathBuf,
    /// Whether the server gets it from here.
    pub keeps: bool,
}

/// What the program gets on its stdin that tells about a run.
#[derive(Serialize, Deserialize)]
pub struct Telling {
    pub tells: Tells,
    /// Where the session writes what the run says.
    pub log: PathBuf,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// Comes first.
    Project(Project),
    /// Comes before the files, if a server may have those of the last run. Nothing answers it.
    Pack(Tells),
    /// All files of the project. Answered with [`Answer::Wants`] once no run uses them.
    Files(Vec<Entry>),
    /// The content of one of them follows, or a piece of it, compressed.
    Content {
        index: usize,
        bytes: usize,
        is_more: bool,
    },
    /// Opens these ports there, on the machine alone. Answered with [`Answer::Open`].
    Open {
        ports: Vec<u16>,
        /// A port of the other computer and the word it says. Whoever hears it there has the same ports anyway.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sign: Option<(u16, String)>,
        /// Where some of them are reached from there without the other computer.
        #[serde(default, skip_serializing_if = "HashMap::is_empty")]
        near: HashMap<u16, String>,
    },
    /// Something of a connection to one of them.
    App(Piece),
    /// Starts a run, unless it was started already, and tells about it from the reply with this number.
    Run {
        run: String,
        from: usize,
        options: Box<Options>,
        /// Who gets to know what happens in it, also when nobody here follows it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tells: Option<Tells>,
    },
    /// Adds to the list of what a run does, unless these lines came before. The first of them has the number `from`.
    Tests {
        run: String,
        from: usize,
        lines: Vec<Line>,
    },
    /// Tells about a run that was started.
    Follow {
        run: String,
        from: usize,
    },
    Stop {
        run: String,
    },
    /// Answered with [`Answer::Results`].
    Results {
        run: String,
    },
    /// Answered with [`Answer::Content`] for each. Of the first, this many bytes came before.
    Fetch {
        paths: Vec<String>,
        from: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Left {
    /// What a reporter or the run itself wrote.
    Report,
    /// Something in a folder for results.
    Artifact,
    /// A part of what is kept of a run.
    Record,
    /// Another file that is new or not as it was sent.
    Changed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Result {
    pub path: String,
    pub hash: String,
    pub left: Left,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// Comes all the time, so that silence means that the connection is gone.
    Alive {},
    /// Where the project is.
    Here(PathBuf),
    /// Another run uses the files.
    Waits {},
    /// The ports are open, but `localhost` is something else for these, as its newer address was in use.
    Open(Vec<u16>),
    /// Something of a connection to one of them.
    App(Piece),
    /// Which of the files are not there yet.
    Wants(Vec<usize>),
    /// The next [`everytest_engine::session::Reply`] of the run.
    Reply(serde_json::Value),
    /// Nobody knows this run.
    Unknown {},
    Results(Vec<Result>),
    /// The content of a file follows, or a piece of it, compressed. Nothing follows if the file is gone.
    Content {
        path: String,
        bytes: usize,
        is_more: bool,
    },
    Problem(String),
}

/// A message that says how many bytes follow it.
pub trait Frame: Serialize + DeserializeOwned {
    fn bytes(&self) -> usize;
}

impl Frame for Order {
    fn bytes(&self) -> usize {
        match self {
            Self::Content { bytes, .. } | Self::App(Piece::Said { bytes, .. }) => *bytes,
            _ => 0,
        }
    }
}

impl Frame for Answer {
    fn bytes(&self) -> usize {
        match self {
            Self::Content { bytes, .. } | Self::App(Piece::Said { bytes, .. }) => *bytes,
            _ => 0,
        }
    }
}

/// Reads a message and what follows it; `None` when the other side is gone.
pub async fn receive<T: Frame>(reader: &mut (impl AsyncBufRead + Unpin), line: &mut String) -> io::Result<Option<(T, Vec<u8>)>> {
    let Some(frame) = read_frame::<T, _>(&mut (&mut *reader).take(LONGEST), line).await? else { return Ok(None) };
    if frame.bytes() > MOST {
        return Err(io::Error::other("more follows than ever is sent at once"));
    }
    let mut bytes = vec![0; frame.bytes()];
    match reader.read_exact(&mut bytes).await {
        Ok(_) => Ok(Some((frame, bytes))),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
        Err(error) => Err(error),
    }
}

pub async fn send<T: Frame>(writer: &mut (impl AsyncWrite + Unpin), frame: &T, bytes: &[u8]) -> io::Result<()> {
    write_frame(writer, frame).await?;
    writer.write_all(bytes).await?;
    writer.flush().await
}
