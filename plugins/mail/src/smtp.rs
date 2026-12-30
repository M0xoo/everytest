//! A mail server that delivers nothing, and keeps what it gets for the tests.

use std::{
    io,
    sync::{Arc, Mutex, Weak},
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_service_sdk::PAUSE;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::watch,
    task::{JoinHandle, JoinSet},
    time::sleep,
};

use crate::mail::Mail;

/// What came while a test ran.
#[derive(Default)]
pub struct Inbox {
    pub mails: Mutex<Vec<Mail>>,
    pub told: watch::Sender<()>,
}

type Inboxes = Arc<Mutex<Vec<Weak<Inbox>>>>;

pub struct Server {
    pub port: u16,
    inboxes: Inboxes,
    task: JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Server {
    /// Listens at `port`, or at any that is free if that is 0.
    pub async fn start(port: u16) -> Result<Self> {
        let failed = |error: io::Error| PluginError::invalid(format!("cannot listen at port {port}: {error}"));
        let listener = TcpListener::bind(("127.0.0.1", port)).await.map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let inboxes = Inboxes::default();
        let task = tokio::spawn(accept(listener, Arc::clone(&inboxes)));
        Ok(Self { port, inboxes, task })
    }

    /// Gets a copy of every mail from now on, until it is dropped.
    pub fn inbox(&self) -> Arc<Inbox> {
        let inbox = Arc::default();
        self.inboxes.lock().unwrap().push(Arc::downgrade(&inbox));
        inbox
    }
}

async fn accept(listener: TcpListener, inboxes: Inboxes) {
    let mut open = JoinSet::new();
    loop {
        match listener.accept().await {
            Ok((stream, _)) => drop(open.spawn(talk(stream, Arc::clone(&inboxes)))),
            // Too many are open.
            Err(_) => sleep(PAUSE).await,
        }
        while open.try_join_next().is_some() {}
    }
}

fn deliver(mail: &Mail, inboxes: &Inboxes) {
    inboxes.lock().unwrap().retain(|inbox| {
        let Some(inbox) = inbox.upgrade() else { return false };
        inbox.mails.lock().unwrap().push(mail.clone());
        inbox.told.send_replace(());
        true
    });
}

/// Speaks SMTP with an app, which can sign in with any name and password.
async fn talk(stream: TcpStream, inboxes: Inboxes) -> io::Result<()> {
    let mut stream = BufReader::new(stream);
    stream.write_all(b"220 everytest ESMTP\r\n").await?;
    let mut from = None;
    let mut to = Vec::new();
    while let Some(line) = line(&mut stream).await? {
        let text = String::from_utf8_lossy(&line);
        let mut words = text.split_whitespace();
        let command = words.next().unwrap_or_default().to_ascii_uppercase();
        let answer = match &*command {
            "EHLO" => "250-everytest\r\n250-PIPELINING\r\n250-8BITMIME\r\n250-SMTPUTF8\r\n250 AUTH PLAIN LOGIN",
            "HELO" | "NOOP" => "250 OK",
            "AUTH" => {
                let is_login = words.next().is_some_and(|kind| kind.eq_ignore_ascii_case("LOGIN"));
                let mut asks = if is_login { vec!["334 VXNlcm5hbWU6\r\n", "334 UGFzc3dvcmQ6\r\n"] } else { vec!["334 \r\n"] };
                if words.next().is_some() {
                    asks.remove(0);
                }
                for ask in asks {
                    stream.write_all(ask.as_bytes()).await?;
                    self::line(&mut stream).await?;
                }
                "235 OK"
            }
            "MAIL" => {
                from = Some(address(&text));
                to.clear();
                "250 OK"
            }
            "RCPT" if from.is_some() => {
                to.push(address(&text));
                "250 OK"
            }
            "DATA" if !to.is_empty() => {
                stream.write_all(b"354 Go on\r\n").await?;
                let Some(data) = data(&mut stream).await? else { break };
                deliver(&Mail::new(&from.take().unwrap_or_default(), std::mem::take(&mut to), &data), &inboxes);
                "250 OK"
            }
            "RCPT" | "DATA" => "503 Not yet",
            "RSET" => {
                from = None;
                to.clear();
                "250 OK"
            }
            "QUIT" => {
                stream.write_all(b"221 Bye\r\n").await?;
                break;
            }
            _ => "502 Unknown",
        };
        stream.write_all(format!("{answer}\r\n").as_bytes()).await?;
    }
    Ok(())
}

async fn line(stream: &mut BufReader<TcpStream>) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    stream.read_until(b'\n', &mut line).await?;
    Ok(line.ends_with(b"\n").then_some(line))
}

/// A mail, up to the line that is only a dot. Another line that begins with one was sent with one more.
async fn data(stream: &mut BufReader<TcpStream>) -> io::Result<Option<Vec<u8>>> {
    let mut data = Vec::new();
    while let Some(line) = line(stream).await? {
        if line == b".\r\n" || line == b".\n" {
            return Ok(Some(data));
        }
        data.extend_from_slice(line.strip_prefix(b".").unwrap_or(&line));
    }
    Ok(None)
}

/// The address in `MAIL FROM:<ada@example.com>`.
fn address(line: &str) -> String {
    let address = line.split_once(':').map_or("", |(_, rest)| rest.trim());
    let inside = address.strip_prefix('<').and_then(|rest| rest.split_once('>'));
    inside.map_or_else(|| address.split(' ').next().unwrap_or_default(), |(address, _)| address).to_owned()
}
