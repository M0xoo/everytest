//! What a server answers to those who want to get to a machine without it.

use std::io;

use everytest_protocol::machines::Reach;
use serde_json::{Map, Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

use super::SOON;

const RUN: &str = "r_check";
/// Nobody looks at it: only the way of this check knows the port.
const PASS: &str = "check";

pub struct Door {
    listener: TcpListener,
}

impl Door {
    pub async fn open() -> io::Result<Self> {
        Ok(Self { listener: TcpListener::bind("127.0.0.1:0").await? })
    }

    /// The options that lead our own way to this door.
    pub fn options(&self) -> io::Result<Map<String, Value>> {
        let server = format!("http://{}", self.listener.local_addr()?);
        Ok([("server", server.as_str()), ("run", RUN), ("key", PASS)]
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value.into()))
            .collect())
    }

    /// Answers with what `reach` says, for as long as somebody waits for it.
    pub async fn answer(&self, reach: impl AsyncFn() -> Result<Option<Reach>, String>) {
        loop {
            let Ok((stream, _)) = self.listener.accept().await else { continue };
            // Whoever asked says what is wrong.
            let _ = tell(stream, &reach).await;
        }
    }
}

async fn tell(stream: TcpStream, reach: &impl AsyncFn() -> Result<Option<Reach>, String>) -> io::Result<()> {
    let mut stream = BufReader::new(stream);
    let path = timeout(SOON, asked(&mut stream)).await??;
    let (status, answer) = if path == format!("/v1/runs/{RUN}/reach") {
        match reach().await {
            Ok(reach) => ("200 OK", json!({ "is_on": true, "why": null, "reach": reach })),
            Err(error) => ("400 Bad Request", json!({ "error": error })),
        }
    } else if path.starts_with(&format!("/v1/runs/{RUN}/events")) {
        ("200 OK", json!({ "state": "running", "why": null }))
    } else {
        ("400 Bad Request", json!({ "error": format!("the address of `reach` was not used, but {path}") }))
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

/// The path of a request, once all of it was read.
async fn asked(stream: &mut BufReader<TcpStream>) -> io::Result<String> {
    let mut first = String::new();
    stream.read_line(&mut first).await?;
    let mut length = 0;
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    stream.read_exact(&mut vec![0; length]).await?;
    Ok(first.split(' ').nth(1).unwrap_or_default().to_owned())
}
