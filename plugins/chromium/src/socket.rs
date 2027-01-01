//! The debugging protocol over a WebSocket, for a browser that somebody else started.

use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};

use everytest_plugin_sdk::{PluginError, Result};
use everytest_web::socket::{self, Near};
use reqwest::{Client, Method};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::cdp::Cdp;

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
            let cdp = self.join().await?;
            let version: Result<Value> = cdp.request(None, "Browser.getVersion", json!({})).await;
            let is_headless =
                version.is_ok_and(|version| version["userAgent"].as_str().is_some_and(|name| name.contains("Headless")));
            cdp.has_fonts.store(!is_headless, Ordering::Relaxed);
            Ok(cdp)
        };
        let late = |_| PluginError::timeout(format!("{} did not answer in {} ms", self.address, self.timeout));
        tokio::time::timeout(limit, joining).await.map_err(late)?
    }

    async fn join(&self) -> Result<Arc<Cdp>> {
        if let Some((place, path)) = self.near() {
            let opened = Near::open(place, path).await.map_err(|error| self.refused(&error))?;
            return opened.map(speak).map_err(|answer| {
                PluginError::internal(format!("{} answered {answer} instead of opening a socket", self.address))
            });
        }
        let client = Client::builder().http1_only().no_proxy().build().map_err(|error| self.refused(&error))?;
        let socket = self.socket(&client).await?;
        self.open(&client, &socket).await
    }

    /// The place and the path of a socket on this computer that wants to hear nothing first.
    fn near(&self) -> Option<(&str, &str)> {
        let rest = self.address.strip_prefix("ws://").filter(|_| self.headers.is_empty())?;
        let (place, path) = rest.split_at(rest.find('/')?);
        place.starts_with("127.0.0.1:").then_some((place, path))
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
        let opened = socket::open(self.ask(client, address)).await.map_err(|error| self.refused(&error))?;
        let socket = opened.map_err(|answer| {
            let status = answer.status();
            PluginError::internal(format!("{} answered {status} instead of opening a socket", self.address))
        })?;
        Ok(speak(socket))
    }
}

fn speak(socket: impl AsyncRead + AsyncWrite + Send + 'static) -> Arc<Cdp> {
    let (cdp, outgoing) = Cdp::new();
    let hears = Arc::clone(&cdp);
    socket::carry(socket, outgoing, move |message| match message {
        Some(message) => hears.hear(message),
        None => hears.end(),
    });
    cdp
}
