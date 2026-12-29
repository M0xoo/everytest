//! The way to a machine that takes a connection itself: a WebSocket for each program.

use std::time::Duration;

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{
    Events, PluginError, Result,
    connection::{DATA, Data, ENDED, SAID, Said, Start},
    machines::{Heard, Reach},
    to_json,
};
use futures_util::{
    SinkExt, StreamExt,
    stream::{SplitSink, SplitStream},
};
use reqwest::{Client, StatusCode, Upgraded, redirect::Policy};
use tokio::{sync::mpsc, time::timeout};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::Role},
};

use crate::{PATIENCE, SILENCE, tell_lost};

type Socket = WebSocketStream<Upgraded>;

fn lost(error: impl std::fmt::Display) -> PluginError {
    PluginError::closed(format!("the connection to the machine is gone: {error}"))
}

pub async fn open(reach: Reach, start: &Start) -> Result<Socket> {
    let http = Client::builder().connect_timeout(PATIENCE).redirect(Policy::none()).http1_only().build();
    let mut key = [0; 16];
    getrandom::fill(&mut key).map_err(PluginError::internal)?;
    let mut request = http.map_err(PluginError::internal)?.get(reach.url);
    for (name, value) in [
        ("connection", "upgrade"),
        ("upgrade", "websocket"),
        ("sec-websocket-version", "13"),
        ("sec-websocket-key", &BASE64_STANDARD.encode(key)),
    ] {
        request = request.header(name, value);
    }
    for (name, value) in reach.headers {
        request = request.header(name, value);
    }
    let answer = timeout(PATIENCE, request.send()).await.map_err(lost)?.map_err(|error| lost(error.without_url()))?;
    if answer.status() != StatusCode::SWITCHING_PROTOCOLS {
        return Err(lost(format!("it answered {}", answer.status())));
    }
    let upgraded = answer.upgrade().await.map_err(|error| lost(error.without_url()))?;
    let mut socket = WebSocketStream::from_raw_socket(upgraded, Role::Client, None).await;
    let start = serde_json::to_string(start).map_err(PluginError::internal)?;
    socket.send(Message::text(start)).await.map_err(lost)?;
    Ok(socket)
}

pub async fn pass_down(mut socket: SplitStream<Socket>, events: Events) {
    let why = loop {
        let heard = match timeout(SILENCE, socket.next()).await {
            Ok(Some(Ok(Message::Binary(data)))) => {
                if let Ok(data) = to_json(&Data { data: data.into() }) {
                    events.emit(DATA, data);
                }
                continue;
            }
            Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<Heard>(&text).unwrap_or_default(),
            Ok(Some(Ok(Message::Close(_))) | None) => break "the machine ended the connection".to_owned(),
            Ok(Some(Ok(_))) => continue,
            Ok(Some(Err(error))) => break lost(error).message,
            Err(_) => break "nothing comes from the machine any more".to_owned(),
        };
        if let Some(Ok(said)) = heard.said.map(|text| to_json(&Said { text })) {
            events.emit(SAID, said);
        }
        if let Some(Ok(ended)) = heard.ended.map(|ended| to_json(&ended)) {
            return events.emit(ENDED, ended);
        }
    };
    tell_lost(&events, why);
}

pub async fn pass_up(mut socket: SplitSink<Socket, Message>, mut parts: mpsc::Receiver<Vec<u8>>) {
    while let Some(bytes) = parts.recv().await {
        // Whoever reads from it tells why it is gone.
        if socket.send(Message::binary(bytes)).await.is_err() {
            return;
        }
    }
}
