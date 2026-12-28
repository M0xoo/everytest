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
    Console,
    Dialog,
    FileChooser,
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
    post_data: Option<String>,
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
        json!({
            "url": self.url, "method": self.method, "headers": self.headers, "has_body": self.has_post_data,
            "body": pieces, "text": self.post_data,
        })
    }
}

/// Where requests stop when somebody has to decide about them.
#[derive(Default)]
pub struct Gate {
    credentials: Option<Credentials>,
    /// The test decides about requests; otherwise they only stop here to be able to sign in.
    is_held: bool,
    /// Requests that were given the credentials; asking again means they are wrong.
    signed_in: BTreeSet<String>,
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
            "Fetch.requestPaused" if !self.is_held => {
                let Stopped { request_id, .. } = event.parse().ok()?;
                Some(("Fetch.continueRequest", json!({ "requestId": request_id })))
            }
            "Fetch.authRequired" => {
                let Stopped { request_id, auth_challenge } = event.parse().ok()?;
                let challenge = auth_challenge?;
                let known = self.credentials.as_ref().filter(|known| {
                    let is_proxy = challenge.source.as_deref() == Some("Proxy");
                    !is_proxy && known.origin.as_ref().is_none_or(|origin| origin.eq_ignore_ascii_case(&challenge.origin))
                });
                let response = match known {
                    Some(Credentials { username, password, .. }) if self.signed_in.insert(request_id.clone()) => {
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
        request: Request,
        r#type: Option<String>,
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
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Extra {
        request_id: String,
        headers: Value,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Ended {
        request_id: String,
        #[serde(default)]
        error_text: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Paused {
        request_id: String,
        request: Request,
        resource_type: String,
    }

    let method = event.method.as_str();
    match method {
        // Held requests wait for an answer, so they are always told.
        "Fetch.requestPaused" => {
            let paused: Paused = event.parse().ok()?;
            let request = paused.request.describe();
            Some(("route", json!({ "id": paused.request_id, "request": request, "kind": paused.resource_type.to_lowercase() })))
        }
        "Page.javascriptDialogOpening" if topics.contains(&Topic::Dialog) => Some(("dialog", event.parse().ok()?)),
        // Only sent once intercepted.
        "Page.fileChooserOpened" => Some(("file_chooser", event.parse().ok()?)),
        "Runtime.consoleAPICalled" if topics.contains(&Topic::Console) => Some(("console", event.parse().ok()?)),
        "Runtime.exceptionThrown" if topics.contains(&Topic::Console) => Some(("exception", event.parse().ok()?)),
        _ if !method.starts_with("Network.") || !topics.contains(&Topic::Network) => None,
        "Network.requestWillBeSent" => {
            let sent: WillBeSent = event.parse().ok()?;
            let kind = sent.r#type.unwrap_or_default().to_lowercase();
            let navigation = kind == "document" && sent.request_id == sent.loader_id;
            Some((
                "request",
                json!({
                    "id": sent.request_id, "request": sent.request.describe(), "kind": kind, "navigation": navigation,
                    "redirected": sent.redirect_response,
                }),
            ))
        }
        "Network.responseReceived" => {
            let Received { request_id, response } = event.parse().ok()?;
            Some(("response", json!({ "id": request_id, "response": response })))
        }
        "Network.requestWillBeSentExtraInfo" | "Network.responseReceivedExtraInfo" => {
            let Extra { request_id, headers } = event.parse().ok()?;
            let of = if method.starts_with("Network.request") { "request" } else { "response" };
            Some(("headers", json!({ "id": request_id, "of": of, "headers": headers })))
        }
        "Network.loadingFinished" | "Network.loadingFailed" => {
            let Ended { request_id, error_text } = event.parse().ok()?;
            Some(("request_ended", json!({ "id": request_id, "error": error_text })))
        }
        _ => None,
    }
}

impl Page {
    pub async fn watch(&self, topic: Topic) -> Result<()> {
        if !self.topics.lock().unwrap().insert(topic) {
            return Ok(());
        }
        match topic {
            // Bodies up to this size come along with the request.
            Topic::Network => self.send("Network.enable", json!({ "maxPostDataSize": 16 << 20 })).await.map(drop),
            Topic::FileChooser => self.send("Page.setInterceptFileChooserDialog", json!({ "enabled": true })).await.map(drop),
            Topic::Console | Topic::Dialog => Ok(()),
        }
    }

    /// Answers servers that ask for a name and password.
    pub async fn sign_in_with(&self, credentials: Credentials) -> Result<()> {
        self.gate.lock().unwrap().credentials = Some(credentials);
        self.hold_requests(&[]).await
    }

    pub async fn set_headers(&self, headers: &Value) -> Result<()> {
        // They only last while the network is watched.
        self.watch(Topic::Network).await?;
        self.send("Network.setExtraHTTPHeaders", json!({ "headers": headers })).await.map(drop)
    }

    /// Holds requests that match any of `patterns`, which may contain `*` and `?`, until [`Self::decide`].
    pub async fn hold_requests(&self, patterns: &[String]) -> Result<()> {
        // A cached answer would never be asked for.
        let cache = self.send("Network.setCacheDisabled", json!({ "cacheDisabled": !patterns.is_empty() }));
        let signs_in = {
            let mut gate = self.gate.lock().unwrap();
            gate.is_held = !patterns.is_empty();
            gate.credentials.is_some()
        };
        let hold = if signs_in {
            // Only requests that pass here are asked to sign in.
            self.send("Fetch.enable", json!({ "patterns": [{ "urlPattern": "*" }], "handleAuthRequests": true }))
        } else if patterns.is_empty() {
            self.send("Fetch.disable", json!({}))
        } else {
            let patterns: Vec<_> = patterns.iter().map(|pattern| json!({ "urlPattern": pattern })).collect();
            self.send("Fetch.enable", json!({ "patterns": patterns }))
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
        params.insert("requestId".into(), json!(id));
        match self.send(method, params).await {
            // The page went away or gave up on it in the meantime.
            Err(error) if error.message.contains("Invalid InterceptionId") => Ok(()),
            outcome => outcome.map(drop),
        }
    }

    /// The base64 encoded body of an answer.
    pub async fn response_body(&self, id: &str) -> Result<Json> {
        #[derive(Serialize, Deserialize)]
        struct Body {
            body: String,
            #[serde(rename(deserialize = "base64Encoded"))]
            encoded: bool,
        }
        let reply = self.send("Network.getResponseBody", json!({ "requestId": id })).await.map_err(|error| {
            PluginError::internal(format!("the browser no longer has the body of this response: {}", error.message))
        })?;
        to_json(&from_json::<Body>(Some(&*reply))?)
    }

    pub async fn answer_dialog(&self, accept: bool, text: Option<&str>) -> Result<()> {
        self.send("Page.handleJavaScriptDialog", json!({ "accept": accept, "promptText": text.unwrap_or_default() }))
            .await
            .map(drop)
    }

    /// Forgets everything a test asked for here.
    pub async fn stop_watching(&self) -> Result<()> {
        let topics = std::mem::take(&mut *self.topics.lock().unwrap());
        self.hold_requests(&[]).await?;
        if topics.contains(&Topic::Network) {
            self.send("Network.disable", json!({})).await?;
        }
        if topics.contains(&Topic::FileChooser) {
            self.send("Page.setInterceptFileChooserDialog", json!({ "enabled": false })).await?;
        }
        Ok(())
    }
}
