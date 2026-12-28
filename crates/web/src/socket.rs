//! A WebSocket that a browser listens at.

use std::io;

use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::{RequestBuilder, Response, StatusCode, Upgraded, header};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf, split},
    sync::mpsc,
};

const TEXT: u8 = 1;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;
const MASK: u8 = 1;

/// Asks for the page at `request` to become a socket. Answers what came instead if it does not.
pub async fn open(request: RequestBuilder) -> reqwest::Result<Result<Upgraded, Response>> {
    let request = request
        .header(header::CONNECTION, "Upgrade")
        .header(header::UPGRADE, "websocket")
        .header(header::SEC_WEBSOCKET_VERSION, "13")
        .header(header::SEC_WEBSOCKET_KEY, BASE64_STANDARD.encode(rand()));
    let answer = request.send().await?;
    if answer.status() != StatusCode::SWITCHING_PROTOCOLS {
        return Ok(Err(answer));
    }
    answer.upgrade().await.map(Ok)
}

/// Sends the messages of `outgoing` until an empty one, and has `hear` take in those that come, then nothing at the end.
pub fn carry(socket: Upgraded, outgoing: mpsc::UnboundedReceiver<Vec<u8>>, hear: impl FnMut(Option<&[u8]>) + Send + 'static) {
    let (reads, writes) = split(socket);
    let (pongs, asked) = mpsc::unbounded_channel();
    tokio::spawn(write(writes, outgoing, asked));
    tokio::spawn(read(BufReader::with_capacity(256 * 1024, reads), pongs, hear));
}

/// Bytes that nobody can guess are of no use here: they keep caches on the way from mixing up connections.
fn rand() -> [u8; 16] {
    use std::hash::{BuildHasher, RandomState};
    let [first, second] = [0, 1].map(|half: u8| RandomState::new().hash_one(half).to_ne_bytes());
    std::array::from_fn(|at| if at < 8 { first[at] } else { second[at - 8] })
}

fn frame(kind: u8, content: &[u8]) -> Vec<u8> {
    const MASKED: u8 = 0x80;
    let mut frame = vec![0x80 | kind];
    match content.len() {
        length @ 0..=125 => frame.push(MASKED | length as u8),
        length @ 126..=0xffff => {
            frame.push(MASKED | 126);
            frame.extend((length as u16).to_be_bytes());
        }
        length => {
            frame.push(MASKED | 127);
            frame.extend((length as u64).to_be_bytes());
        }
    }
    // Firefox hangs up at a mask of zeros.
    frame.extend([MASK; 4]);
    frame.extend(content.iter().map(|byte| byte ^ MASK));
    frame
}

async fn write(
    mut writes: WriteHalf<Upgraded>,
    mut outgoing: mpsc::UnboundedReceiver<Vec<u8>>,
    mut pongs: mpsc::UnboundedReceiver<Vec<u8>>,
) {
    loop {
        let bytes = tokio::select! {
            message = outgoing.recv() => match message {
                Some(message) if !message.is_empty() => frame(TEXT, &message),
                _ => break,
            },
            Some(asked) = pongs.recv() => frame(PONG, &asked),
        };
        if writes.write_all(&bytes).await.is_err() || writes.flush().await.is_err() {
            return;
        }
    }
    // It is over either way.
    let _ = writes.write_all(&frame(CLOSE, &[])).await;
    let _ = writes.shutdown().await;
}

async fn read(
    mut reads: BufReader<ReadHalf<Upgraded>>,
    pongs: mpsc::UnboundedSender<Vec<u8>>,
    mut hear: impl FnMut(Option<&[u8]>),
) {
    let mut message = Vec::new();
    while let Ok(Some(is_last)) = next(&mut reads, &mut message, &pongs).await {
        if is_last {
            hear(Some(&message));
            message.clear();
        }
    }
    hear(None);
}

/// Adds the content of the next frame to `message` and answers whether that is all of it, or nothing at the end.
async fn next(
    reads: &mut BufReader<ReadHalf<Upgraded>>,
    message: &mut Vec<u8>,
    pongs: &mpsc::UnboundedSender<Vec<u8>>,
) -> io::Result<Option<bool>> {
    let [first, second] = reads.read_u16().await?.to_be_bytes();
    let length = match second & 0x7f {
        126 => reads.read_u16().await?.into(),
        127 => reads.read_u64().await?,
        length => length.into(),
    };
    let (kind, is_last) = (first & 0x0f, first & 0x80 != 0);
    let is_control = kind >= CLOSE;
    let mut control = Vec::new();
    let into = if is_control { &mut control } else { &mut *message };
    if reads.take(length).read_to_end(into).await? as u64 != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    match kind {
        CLOSE => return Ok(None),
        PING => drop(pongs.send(control)),
        _ => {}
    }
    Ok(Some(is_last && !is_control))
}
