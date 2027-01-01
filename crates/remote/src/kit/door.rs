//! Stands in for a server whose machine somebody wants to get to, and for that machine.

use std::{
    collections::HashMap,
    hash::{BuildHasher, RandomState},
    io,
    process::{ExitStatus, Stdio},
    time::Duration,
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_protocol::{
    connection::{Ended, Start},
    machines::{Heard, Reach},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    process::Command,
    sync::mpsc,
    time::{interval, timeout},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::Role},
};

use super::SOON;

/// The options that lead a way to a server.
pub const ASKS: [&str; 3] = ["server", "run", "key"];
const RUN: &str = "r_check";
/// The server refuses this one.
const GONE: &str = "r_gone";
const MACHINE: &str = "/machine";
/// What lets a request in at the machine.
const PASS: &str = "x-pass";
/// How often the machine says that it is there.
const PULSE: Duration = Duration::from_secs(2);

pub struct Door {
    listener: TcpListener,
    address: String,
    /// What only the way of this check knows, as others on this computer can get to the port.
    key: String,
    pass: String,
}

impl Door {
    pub async fn open() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let address = format!("http://{}", listener.local_addr()?);
        let [key, pass] = [(); 2].map(|()| {
            let random = [(); 2].map(|()| RandomState::new().hash_one(&address));
            format!("{:016x}{:016x}", random[0], random[1])
        });
        Ok(Self { listener, address, key, pass })
    }

    /// The options that lead to the run, or to one that the server does not let in.
    pub fn options(&self, is_gone: bool) -> Map<String, Value> {
        let run = if is_gone { GONE } else { RUN };
        ASKS.into_iter().zip([&*self.address, run, &*self.key]).map(|(name, value)| (name.to_owned(), value.into())).collect()
    }

    /// The machine that is this computer.
    pub fn here(&self) -> Reach {
        Reach { url: format!("{}{MACHINE}", self.address), headers: [(PASS.to_owned(), self.pass.clone())].into() }
    }

    /// Answers with what `reach` says, for as long as somebody waits for it.
    pub async fn answer(&self, reach: impl AsyncFn() -> Result<Option<Reach>, String>) {
        loop {
            let Ok((stream, _)) = self.listener.accept().await else { continue };
            // Whoever asked says what is wrong.
            let _ = self.tell(stream, &reach).await;
        }
    }

    async fn tell(&self, stream: TcpStream, reach: &impl AsyncFn() -> Result<Option<Reach>, String>) -> io::Result<()> {
        let mut stream = BufReader::new(stream);
        let (path, headers) = timeout(SOON, asked(&mut stream)).await??;
        let has = |name: &str, value: &str| headers.get(name).is_some_and(|given| given == value);
        let refusal = |error: &str| json!({ "error": error });
        let (status, answer) = if path == MACHINE {
            match headers.get("sec-websocket-key") {
                Some(key) if has(PASS, &self.pass) => {
                    let accept = BASE64_STANDARD.encode(Sha1::digest(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11")));
                    let head = format!(
                        "HTTP/1.1 101 Switching Protocols\r\nconnection: upgrade\r\nupgrade: websocket\r\nsec-websocket-accept: \
                         {accept}\r\n\r\n"
                    );
                    stream.write_all(head.as_bytes()).await?;
                    tokio::spawn(machine(stream));
                    return Ok(());
                }
                Some(_) => ("403 Forbidden", refusal("the `headers` of `reach` are not there")),
                None => ("426 Upgrade Required", refusal("this takes a WebSocket")),
            }
        } else if !has("authorization", &format!("Bearer {}", self.key)) {
            ("401 Unauthorized", refusal("the `key` is not there"))
        } else if path == format!("/v1/runs/{RUN}/reach") {
            match reach().await {
                Ok(reach) => ("200 OK", json!({ "is_on": true, "why": null, "reach": reach })),
                Err(error) => ("400 Bad Request", refusal(&error)),
            }
        } else if path == format!("/v1/runs/{RUN}/events?from=0") {
            ("200 OK", json!({ "state": "running", "why": null }))
        } else {
            ("404 Not Found", refusal("there is no such run"))
        };
        let answer = answer.to_string();
        let head = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
            answer.len()
        );
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(answer.as_bytes()).await?;
        stream.shutdown().await
    }
}

/// The path and the headers of a request, once all of it was read.
async fn asked(stream: &mut BufReader<TcpStream>) -> io::Result<(String, HashMap<String, String>)> {
    let mut first = String::new();
    stream.read_line(&mut first).await?;
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let length = headers.get("content-length").and_then(|length| length.parse().ok()).unwrap_or(0);
    stream.take(length).read_to_end(&mut Vec::new()).await?;
    Ok((first.split(' ').nth(1).unwrap_or_default().to_owned(), headers))
}

/// Runs one program on this computer, for whoever is at the other end.
async fn machine(stream: BufReader<TcpStream>) -> Option<()> {
    let (mut up, mut down) = WebSocketStream::from_raw_socket(stream, Role::Server, None).await.split();
    let Message::Text(start) = down.next().await?.ok()? else { return None };
    let Start { command, .. } = serde_json::from_str(&start).ok()?;
    let mut program = shell(&command);
    program.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut program = program.spawn().ok()?;
    let mut input = program.stdin.take()?;
    let (says, mut said) = mpsc::channel(16);
    let output = tokio::spawn(pass(program.stdout.take()?, says.clone(), |bytes| Message::binary(bytes.to_vec())));
    let errors = tokio::spawn(pass(program.stderr.take()?, says.clone(), |bytes| {
        heard(&Heard { said: Some(String::from_utf8_lossy(bytes).into_owned()), ended: None })
    }));
    let pulse = says.clone();
    tokio::spawn(async move {
        let mut pulses = interval(PULSE);
        while pulse.send(heard(&Heard::default())).await.is_ok() {
            pulses.tick().await;
        }
    });
    let hears = async {
        while let Some(Ok(message)) = down.next().await {
            if let Message::Binary(bytes) = message {
                let _ = input.write_all(&bytes).await;
            }
        }
    };
    let tells = async {
        while let Some(message) = said.recv().await {
            let is_last = matches!(&message, Message::Text(text) if text.contains("\"ended\""));
            if up.send(message).await.is_err() || is_last {
                break;
            }
        }
    };
    let ends = async {
        let status = program.wait().await;
        // Something that it started may still hold them open.
        let _ = timeout(Duration::from_secs(1), async { (output.await, errors.await) }).await;
        let ended = Ended { code: status.ok().and_then(code), lost: None };
        let _ = says.send(heard(&Heard { said: None, ended: Some(ended) })).await;
        std::future::pending::<()>().await;
    };
    // Whichever is over first, the program ends with it.
    tokio::select! {
        () = hears => {}
        () = tells => {}
        () = ends => {}
    }
    // What was not read when it is dropped would take the last words along.
    let _ = timeout(Duration::from_secs(1), async {
        let _ = up.close().await;
        while let Some(Ok(_)) = down.next().await {}
    })
    .await;
    Some(())
}

fn heard(heard: &Heard) -> Message {
    Message::text(serde_json::to_string(heard).unwrap_or_default())
}

async fn pass(mut from: impl AsyncRead + Unpin, to: mpsc::Sender<Message>, message: fn(&[u8]) -> Message) {
    let mut bytes = vec![0; 64 << 10];
    while let Ok(length @ 1..) = from.read(&mut bytes).await {
        if to.send(message(&bytes[..length])).await.is_err() {
            return;
        }
    }
}

#[cfg(unix)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("sh");
    shell.args(["-c", command]);
    shell
}

#[cfg(windows)]
fn shell(command: &str) -> Command {
    let mut shell = Command::new("cmd");
    shell.raw_arg(format!("/D /S /C \"{command}\""));
    shell
}

#[cfg(unix)]
fn code(status: ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.code().or_else(|| status.signal().map(|signal| 128 + signal))
}

#[cfg(windows)]
fn code(status: ExitStatus) -> Option<i32> {
    status.code()
}
