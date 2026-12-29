//! The debugging protocol over a WebSocket, for a browser that somebody else started.

use std::{collections::BTreeMap, io, sync::Arc, time::Duration};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{PluginError, Result};
use reqwest::{Client, Method, Upgraded, header};
use serde::Deserialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf, split},
    sync::mpsc,
};

use crate::cdp::Cdp;

const TEXT: u8 = 1;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

/// A running browser and what it wants to hear before it lets us in.
#[derive(Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remote {
    /// Of its socket, or of the site that knows where that is.
    address: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    timeout: u64,
}

impl Remote {
    /// A socket that wants to hear nothing first.
    pub fn at(address: String, timeout: u64) -> Self {
        Self { address, headers: BTreeMap::new(), timeout }
    }

    pub async fn connect(&self) -> Result<Arc<Cdp>> {
        let limit = Duration::from_millis(self.timeout);
        let joining = async {
            let client = Client::builder().http1_only().no_proxy().build().map_err(|error| self.refused(&error))?;
            let socket = self.socket(&client).await?;
            self.open(&client, &socket).await
        };
        let late = |_| PluginError::timeout(format!("{} did not answer in {} ms", self.address, self.timeout));
        tokio::time::timeout(limit, joining).await.map_err(late)?
    }

    fn refused(&self, error: &(dyn std::error::Error + 'static)) -> PluginError {
        let mut root = error;
        while let Some(source) = root.source() {
            root = source;
        }
        let is_refused = root.downcast_ref::<io::Error>().is_some_and(|error| error.kind() == io::ErrorKind::ConnectionRefused);
        let code = if is_refused { "ECONNREFUSED: " } else { "" };
        PluginError::internal(format!("cannot connect to {}: {code}{root}", self.address))
    }

    fn ask(&self, client: &Client, address: &str) -> reqwest::RequestBuilder {
        self.headers.iter().fold(client.request(Method::GET, address), |request, (name, value)| request.header(name, value))
    }

    /// Where the socket is, as a web address.
    async fn socket(&self, client: &Client) -> Result<String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Version {
            web_socket_debugger_url: String,
        }
        if let Some(rest) = self.address.strip_prefix("ws") {
            return Ok(format!("http{rest}"));
        }
        let (site, query) =
            self.address.split_once('?').map_or((self.address.as_str(), None), |(site, query)| (site, Some(query)));
        let query = query.map(|query| format!("?{query}")).unwrap_or_default();
        let address = format!("{}/json/version/{query}", site.trim_end_matches('/'));
        let answer = self.ask(client, &address).send().await.map_err(|error| self.refused(&error))?;
        if !answer.status().is_success() {
            return Err(PluginError::internal(format!("{address} answered {}, which is no browser", answer.status())));
        }
        let answer = answer.bytes().await.map_err(|error| self.refused(&error))?;
        let version: Version = serde_json::from_slice(&answer)
            .map_err(|error| PluginError::internal(format!("{address} does not say where the browser is: {error}")))?;
        Ok(version.web_socket_debugger_url.replacen("ws", "http", 1))
    }

    async fn open(&self, client: &Client, address: &str) -> Result<Arc<Cdp>> {
        let key = BASE64_STANDARD.encode(rand());
        let request = self
            .ask(client, address)
            .header(header::CONNECTION, "Upgrade")
            .header(header::UPGRADE, "websocket")
            .header(header::SEC_WEBSOCKET_VERSION, "13")
            .header(header::SEC_WEBSOCKET_KEY, key);
        let answer = request.send().await.map_err(|error| self.refused(&error))?;
        if answer.status() != reqwest::StatusCode::SWITCHING_PROTOCOLS {
            return Err(PluginError::internal(format!(
                "{} answered {} instead of opening a socket",
                self.address,
                answer.status()
            )));
        }
        let (reads, writes) = split(answer.upgrade().await.map_err(|error| self.refused(&error))?);
        let (cdp, outgoing) = Cdp::new();
        let (pongs, asked) = mpsc::unbounded_channel();
        tokio::spawn(write(writes, outgoing, asked));
        tokio::spawn(read(Arc::clone(&cdp), BufReader::with_capacity(256 * 1024, reads), pongs));
        Ok(cdp)
    }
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
    // A mask of zeros, which leaves everything as it is.
    frame.extend([0; 4]);
    frame.extend(content);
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

async fn read(cdp: Arc<Cdp>, mut reads: BufReader<ReadHalf<Upgraded>>, pongs: mpsc::UnboundedSender<Vec<u8>>) {
    let mut message = Vec::new();
    while let Ok(Some(is_last)) = next(&mut reads, &mut message, &pongs).await {
        if is_last {
            cdp.hear(&message);
            message.clear();
        }
    }
    cdp.end();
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
