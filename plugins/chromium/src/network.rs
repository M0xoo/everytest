//! What a page asks of the network, told to the test and changed by it.

use std::collections::BTreeSet;

use everytest_plugin_sdk::{Json, PluginError, Result, from_json, to_json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{cdp::Event, page::Page, settings::Credentials};

/// Kinds of events a test can ask for. Each costs messages, so none is on from the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Topic {
    Network,
    Sockets,
    Console,
    Dialog,
    FileChooser,
    Lifecycle,
}

/// How a held request goes on.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Continue {
        #[serde(flatten)]
        changes: serde_json::Map<String, Value>,
    },
    Fulfill {
        #[serde(flatten)]
        answer: serde_json::Map<String, Value>,
    },
    Abort {
        reason: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Request {
    url: String,
    method: String,
    headers: Value,
    post_data: Option<Json>,
    #[serde(default)]
    post_data_entries: Vec<PostData>,
    #[serde(default)]
    has_post_data: bool,
}

#[derive(Serialize, Deserialize)]
struct PostData {
    bytes: Option<String>,
}

impl Request {
    /// Bodies are pieces of base64, or plain text when they are small.
    fn describe(self) -> Value {
        let pieces: Vec<_> = self.post_data_entries.into_iter().filter_map(|piece| piece.bytes).collect();
        // Files can hold halves of characters, which are no text here.
        let text = self.post_data.and_then(|text| from_json::<String>(Some(&*text)).ok());
        json!({
            "url": self.url, "method": self.method, "headers": self.headers, "has_body": self.has_post_data,
            "body": pieces, "text": text,
        })
    }
}

/// Where requests stop when somebody has to decide about them.
#[derive(Default)]
pub struct Gate {
    credentials: Option<Credentials>,
    /// For the proxy on the way.
    at_proxy: Option<Credentials>,
    /// The test decides about requests that match these; without any they only stop here to be able to sign in.
    patterns: Vec<String>,
    /// Requests that were given the credentials; asking again means they are wrong.
    signed_in: BTreeSet<(String, bool)>,
}

impl Gate {
    /// The command that answers `event`, unless the test is to be asked.
    pub fn answer(&mut self, event: &Event) -> Option<(&'static str, Value)> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Stopped {
            request_id: String,
            auth_challenge: Option<Challenge>,
        }
        #[derive(Deserialize)]
        struct Challenge {
            origin: String,
            source: Option<String>,
        }
        match event.method.as_str() {
            "Fetch.requestPaused" if self.patterns.is_empty() => {
                let Stopped { request_id, .. } = event.parse().ok()?;
                Some(("Fetch.continueRequest", json!({ "requestId": request_id })))
            }
            "Fetch.authRequired" => {
                let Stopped { request_id, auth_challenge } = event.parse().ok()?;
                let challenge = auth_challenge?;
                let is_proxy = challenge.source.as_deref() == Some("Proxy");
                let known = if is_proxy { &self.at_proxy } else { &self.credentials };
                let known = known
                    .as_ref()
                    .filter(|known| known.origin.as_ref().is_none_or(|origin| origin.eq_ignore_ascii_case(&challenge.origin)));
                let response = match known {
                    Some(Credentials { username, password, .. }) if self.signed_in.insert((request_id.clone(), is_proxy)) => {
                        json!({ "response": "ProvideCredentials", "username": username, "password": password })
                    }
                    Some(_) => json!({ "response": "CancelAuth" }),
                    None => json!({ "response": "Default" }),
                };
                Some(("Fetch.continueWithAuth", json!({ "requestId": request_id, "authChallengeResponse": response })))
            }
            _ => None,
        }
    }
}

/// The event a test hears for one from the browser, unless it did not ask or it says nothing new.
pub fn translate(event: &Event, topics: &BTreeSet<Topic>) -> Option<(&'static str, Value)> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct WillBeSent {
        request_id: String,
        loader_id: String,
        frame_id: Option<String>,
        request: Request,
        r#type: Option<String>,
        timestamp: f64,
        wall_time: f64,
        redirect_response: Option<Response>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Received {
        request_id: String,
        response: Response,
    }
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Response {
        url: String,
        status: u16,
        status_text: String,
        headers: Value,
        #[serde(default)]
        from_service_worker: bool,
        /// How long each part of it took.
        timing: Option<Json>,
        #[serde(rename = "remoteIPAddress")]
        address: Option<String>,
        #[serde(rename = "remotePort")]
        port: Option<u32>,
        protocol: Option<String>,
        security_details: Option<Json>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Extra {
        request_id: String,
        headers: Value,
        headers_text: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Ended {
        request_id: String,
        timestamp: f64,
        encoded_data_length: Option<f64>,
        #[serde(default)]
        error_text: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Paused {
        request_id: String,
        frame_id: String,
        request: Request,
        resource_type: String,
    }

    let method = event.method.as_str();
    match method {
        // Held requests wait for an answer, so they are always told.
        "Fetch.requestPaused" => {
            let paused: Paused = event.parse().ok()?;
            let request = paused.request.describe();
            let kind = paused.resource_type.to_lowercase();
            Some(("route", json!({ "id": paused.request_id, "request": request, "kind": kind, "frame": paused.frame_id })))
        }
        "Page.javascriptDialogClosed" if topics.contains(&Topic::Dialog) => Some(("dialog_closed", Value::Null)),
        "Page.javascriptDialogOpening" if topics.contains(&Topic::Dialog) => Some(("dialog", event.parse().ok()?)),
        // Only sent once intercepted.
        "Page.fileChooserOpened" => Some(("file_chooser", event.parse().ok()?)),
        "Runtime.consoleAPICalled" if topics.contains(&Topic::Console) => Some(("console", event.parse().ok()?)),
        "Runtime.exceptionThrown" if topics.contains(&Topic::Console) => Some(("exception", event.parse().ok()?)),
        _ if method.starts_with("Network.webSocket") && topics.contains(&Topic::Sockets) => {
            Some(("socket", over_socket(method, &event.parse().ok()?)?))
        }
        _ if !method.starts_with("Network.") || !topics.contains(&Topic::Network) => None,
        "Network.requestWillBeSent" => {
            let sent: WillBeSent = event.parse().ok()?;
            let kind = sent.r#type.unwrap_or_default().to_lowercase();
            let navigation = kind == "document" && sent.request_id == sent.loader_id;
            Some((
                "request",
                json!({
                    "id": sent.request_id, "request": sent.request.describe(), "kind": kind, "navigation": navigation,
                    "redirected": sent.redirect_response, "frame": sent.frame_id, "at": sent.timestamp, "wall": sent.wall_time,
                }),
            ))
        }
        "Network.responseReceived" => {
            let Received { request_id, response } = event.parse().ok()?;
            Some(("response", json!({ "id": request_id, "response": response })))
        }
        "Network.requestWillBeSentExtraInfo" | "Network.responseReceivedExtraInfo" => {
            let Extra { request_id, headers, headers_text } = event.parse().ok()?;
            let of = if method.starts_with("Network.request") { "request" } else { "response" };
            Some((
                "headers",
                json!({ "id": request_id, "of": of, "headers": headers, "size": headers_text.map(|text| text.len()) }),
            ))
        }
        "Network.loadingFinished" | "Network.loadingFailed" => {
            let Ended { request_id, timestamp, encoded_data_length, error_text } = event.parse().ok()?;
            Some((
                "request_ended",
                json!({ "id": request_id, "error": error_text, "at": timestamp, "length": encoded_data_length }),
            ))
        }
        _ => None,
    }
}

/// The command that ends a held request which cannot be told to the test: nobody else would answer it.
pub fn refuse(event: &Event) -> Option<(&'static str, Value)> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Held {
        request_id: String,
    }
    if event.method != "Fetch.requestPaused" {
        return None;
    }
    let Held { request_id } = event.parse().ok()?;
    Some(("Fetch.failRequest", json!({ "requestId": request_id, "errorReason": "Failed" })))
}

/// What an event says about a web socket.
fn over_socket(method: &str, event: &Value) -> Option<Value> {
    let response = &event["response"];
    let mut news = match method.strip_prefix("Network.webSocket")? {
        "Created" => json!({ "news": "opened", "url": event["url"] }),
        "HandshakeResponseReceived" => {
            let status = response["status"].as_u64().filter(|status| *status >= 400)?;
            json!({ "news": "failed", "error": format!("{}: {status}", response["statusText"].as_str().unwrap_or_default()) })
        }
        way @ ("FrameSent" | "FrameReceived") => {
            // The others are pings and the like.
            let is_binary = match response["opcode"].as_u64()? {
                1 => false,
                2 => true,
                _ => return None,
            };
            let text = response["payloadData"].as_str().filter(|text| !text.is_empty())?;
            json!({ "news": way.trim_start_matches("Frame").to_lowercase(), "text": text, "binary": is_binary })
        }
        "FrameError" => json!({ "news": "failed", "error": event["errorMessage"] }),
        "Closed" => json!({ "news": "closed" }),
        _ => return None,
    };
    news["id"] = event["requestId"].clone();
    Some(news)
}

impl Page {
    pub async fn watch(&self, topic: Topic) -> Result<()> {
        if !self.tab.topics.lock().unwrap().insert(topic) {
            return Ok(());
        }
        match topic {
            // Bodies up to this size come along with the request.
            Topic::Network | Topic::Sockets => {
                self.tab.send_to_all("Network.enable", json!({ "maxPostDataSize": 16 << 20 })).await.map(drop)
            }
            Topic::FileChooser => {
                self.tab.send_to_all("Page.setInterceptFileChooserDialog", json!({ "enabled": true })).await.map(drop)
            }
            Topic::Console | Topic::Dialog | Topic::Lifecycle => Ok(()),
        }
    }

    /// Answers servers that ask for a name and password.
    pub async fn sign_in_with(&self, credentials: Credentials) -> Result<()> {
        self.tab.gate.lock().unwrap().credentials = Some(credentials).filter(|known| !known.username.is_empty());
        self.set_gate().await
    }

    pub async fn sign_in_at_proxy(&self, credentials: Credentials) -> Result<()> {
        self.tab.gate.lock().unwrap().at_proxy = Some(credentials);
        self.set_gate().await
    }

    pub async fn set_headers(&self, headers: &Value) -> Result<()> {
        // They only last while the network is watched.
        self.watch(Topic::Network).await?;
        self.tab.send_to_all("Network.setExtraHTTPHeaders", json!({ "headers": headers })).await.map(drop)
    }

    /// Holds requests that match any of `patterns`, which may contain `*` and `?`, until [`Self::decide`].
    pub async fn hold_requests(&self, patterns: &[String]) -> Result<()> {
        self.tab.gate.lock().unwrap().patterns = patterns.to_vec();
        self.set_gate().await
    }

    async fn set_gate(&self) -> Result<()> {
        let (patterns, signs_in) = {
            let gate = self.tab.gate.lock().unwrap();
            (gate.patterns.clone(), gate.credentials.is_some() || gate.at_proxy.is_some())
        };
        // A cached answer would never be asked for.
        let cache = self.tab.send_to_all("Network.setCacheDisabled", json!({ "cacheDisabled": !patterns.is_empty() }));
        let hold = if signs_in {
            // Only requests that pass here are asked to sign in.
            self.tab.send_to_all("Fetch.enable", json!({ "patterns": [{ "urlPattern": "*" }], "handleAuthRequests": true }))
        } else if patterns.is_empty() {
            self.tab.send_to_all("Fetch.disable", json!({}))
        } else {
            let patterns: Vec<_> = patterns.iter().map(|pattern| json!({ "urlPattern": pattern })).collect();
            self.tab.send_to_all("Fetch.enable", json!({ "patterns": patterns }))
        };
        cache.await?;
        hold.await.map(drop)
    }

    pub async fn decide(&self, id: &str, decision: Decision) -> Result<()> {
        let (method, mut params) = match decision {
            Decision::Continue { changes } => ("Fetch.continueRequest", changes),
            Decision::Fulfill { answer } => ("Fetch.fulfillRequest", answer),
            Decision::Abort { reason } => {
                ("Fetch.failRequest", serde_json::Map::from_iter([("errorReason".to_owned(), json!(reason))]))
            }
        };
        // Requests of another process say which one.
        let (session, id) = id.split_once(' ').unwrap_or((&self.tab.session, id));
        params.insert("requestId".into(), json!(id));
        match self.tab.cdp.send(Some(session), method, params).await {
            // The page went away or gave up on it in the meantime.
            Err(error) if error.message.contains("Invalid InterceptionId") => Ok(()),
            outcome => outcome.map(drop),
        }
    }

    /// Waits until everything that the browser said about requests is told.
    pub async fn hear_out(&self) {
        let _ = self.tab.state.subscribe().wait_for(|state| !state.is_behind || state.closed).await;
    }

    /// The base64 encoded body of an answer.
    pub async fn response_body(&self, id: &str) -> Result<Json> {
        #[derive(Serialize, Deserialize)]
        struct Body {
            body: String,
            #[serde(rename(deserialize = "base64Encoded"))]
            encoded: bool,
        }
        let session = self.tab.who_answered(id);
        let reply =
            self.tab.cdp.send(Some(&session), "Network.getResponseBody", json!({ "requestId": id })).await.map_err(|error| {
                PluginError::internal(format!("the browser no longer has the body of this response: {}", error.message))
            })?;
        to_json(&from_json::<Body>(Some(&*reply))?)
    }

    pub async fn answer_dialog(&self, accept: bool, text: Option<&str>) -> Result<()> {
        let session = self.tab.state.borrow().dialog.clone();
        let answer = json!({ "accept": accept, "promptText": text.unwrap_or_default() });
        let session = session.as_ref().unwrap_or(&self.tab.session);
        self.tab.cdp.send(Some(session), "Page.handleJavaScriptDialog", answer).await.map(drop)
    }

    /// Forgets everything a test asked for here.
    pub async fn stop_watching(&self) -> Result<()> {
        let topics = std::mem::take(&mut *self.tab.topics.lock().unwrap());
        self.hold_requests(&[]).await?;
        if topics.contains(&Topic::Network) || topics.contains(&Topic::Sockets) {
            self.send("Network.disable", json!({})).await?;
        }
        if topics.contains(&Topic::FileChooser) {
            self.send("Page.setInterceptFileChooserDialog", json!({ "enabled": false })).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cdp::Cdp;

    #[tokio::test]
    async fn a_held_request_that_cannot_be_read_fails() {
        let (cdp, mut commands) = Cdp::new();
        let page = Page::waiting(&cdp, "tab".to_owned(), "session".to_owned());
        page.tab.let_go();
        page.tab.gate.lock().unwrap().patterns = vec!["*".to_owned()];
        while commands.try_recv().is_ok() {}

        let paused =
            json!({ "sessionId": "session", "method": "Fetch.requestPaused", "params": { "requestId": "1", "request": {} } });
        cdp.hear(paused.to_string().as_bytes());
        let command: Value = serde_json::from_slice(&commands.recv().await.unwrap()).unwrap();
        assert_eq!(command["method"], "Fetch.failRequest");
        assert_eq!(command["params"]["requestId"], "1");
    }
}
