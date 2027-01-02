//! A WebSocket that a browser listens at.

use std::{
    io,
    pin::Pin,
    task::{Context, Poll, ready},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use reqwest::{RequestBuilder, Response, StatusCode, Upgraded, header};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader, ReadBuf, split},
    net::TcpStream,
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

/// A connection to a program on this computer.
///
/// Node keeps an answer back until the message before it has been confirmed, which Linux leaves for 40 ms.
pub struct Near(TcpStream);

impl Near {
    /// Opens the socket at a place such as `127.0.0.1:9222` and a path. Answers what came instead if there is none, such as `404 Not Found`.
    pub async fn open(place: &str, path: &str) -> io::Result<Result<Self, String>> {
        let stream = TcpStream::connect(place).await?;
        stream.set_nodelay(true)?;
        let mut near = Self(stream);
        let key = BASE64_STANDARD.encode(rand());
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {place}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {key}\r\n\r\n"
        );
        near.write_all(request.as_bytes()).await?;
        let mut answer = Vec::new();
        // What comes after the empty line is of the socket.
        while !answer.ends_with(b"\r\n\r\n") {
            answer.push(near.read_u8().await?);
        }
        let answer = String::from_utf8_lossy(&answer);
        let status = answer.lines().next().and_then(|line| line.split_once(' ')).unwrap_or_default().1;
        Ok(if status.starts_with("101") { Ok(near) } else { Err(status.to_owned()) })
    }
}

impl AsyncRead for Near {
    fn poll_read(mut self: Pin<&mut Self>, context: &mut Context<'_>, into: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        ready!(Pin::new(&mut self.0).poll_read(context, into))?;
        // Linux forgets this after a while.
        #[cfg(target_os = "linux")]
        self.0.set_quickack(true)?;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Near {
    fn poll_write(mut self: Pin<&mut Self>, context: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(context, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(context)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(context)
    }
}

/// Sends the messages of `outgoing` until an empty one, and has `hear` take in those that come, then nothing at the end.
pub fn carry(
    socket: impl AsyncRead + AsyncWrite + Send + 'static,
    outgoing: mpsc::UnboundedReceiver<Vec<u8>>,
    hear: impl FnMut(Option<&[u8]>) + Send + 'static,
) {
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
    mut writes: impl AsyncWrite + Unpin,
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
    mut reads: BufReader<impl AsyncRead + Unpin>,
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
    reads: &mut BufReader<impl AsyncRead + Unpin>,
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

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        thread,
    };

    use super::*;

    fn serve(status: &'static str, talk: impl FnOnce(TcpStream) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let place = listener.local_addr().unwrap().to_string();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = Vec::new();
            while !asked.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                asked.extend(byte);
            }
            assert!(asked.starts_with(b"GET /it HTTP/1.1\r\n"));
            write!(stream, "HTTP/1.1 {status}\r\n\r\n").unwrap();
            talk(stream);
        });
        place
    }

    #[tokio::test]
    async fn an_answer_in_two_parts_comes_at_once() {
        const TIMES: u32 = 50;
        let place = serve("101 Switching Protocols", |mut stream| {
            for _ in 0..TIMES {
                // As Node does it: the second is kept back until the first has been confirmed.
                stream.read_exact(&mut [0; 8]).unwrap();
                stream.write_all(&[0x81, 1, b'a']).unwrap();
                stream.write_all(&[0x81, 1, b'b']).unwrap();
            }
        });
        let (say, outgoing) = mpsc::unbounded_channel();
        let (hear, mut heard) = mpsc::unbounded_channel();
        let near = Near::open(&place, "/it").await.unwrap().ok().unwrap();
        carry(near, outgoing, move |message| drop(hear.send(message.map(<[u8]>::to_vec))));
        let began = std::time::Instant::now();
        for _ in 0..TIMES {
            say.send(b"go".to_vec()).unwrap();
            assert_eq!(heard.recv().await.unwrap().unwrap(), b"a");
            assert_eq!(heard.recv().await.unwrap().unwrap(), b"b");
        }
        assert!(began.elapsed().as_millis() < 500, "{:?}", began.elapsed());
    }

    #[tokio::test]
    async fn what_is_no_socket_says_what_it_answered() {
        let place = serve("404 Not Found", drop);
        assert_eq!(Near::open(&place, "/it").await.unwrap().err().unwrap(), "404 Not Found");
    }
}
