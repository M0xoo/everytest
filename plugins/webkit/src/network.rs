//! What a page asks of the network, told to the test and changed by it.

use std::{
    collections::HashMap,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use everytest_plugin_sdk::{Json, PluginError, Result, from_json, to_json};
use everytest_web::params::{Credentials, Decision, Topic};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::{
    host::Ask,
    page::Page,
    tab::{ROOT, Tab},
};

/// What is no text comes with a character for each byte.
fn bytes_of(body: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = body.chars().map(|character| u8::try_from(character).ok()).collect::<Option<_>>()?;
    std::str::from_utf8(&bytes).is_err().then_some(bytes)
}

/// A request that is on its way.
struct Request {
    /// The process that asks, which alone knows about it.
    target: String,
    /// The frame that gets a document by it, and what the inspector calls that.
    brings: Option<(String, String)>,
    /// What the test is told of it.
    told: Value,
    /// How far the clock of the page is behind, in seconds.
    behind: f64,
    /// Whether the test was asked about it and has not decided yet.
    is_held: bool,
    length: u64,
}

#[derive(Default)]
pub struct Traffic {
    requests: HashMap<String, Request>,
    /// The test decides about requests that match these.
    patterns: Vec<String>,
}

impl Tab {
    /// `is_early` when it is for a document that will bring the page to another process.
    pub fn notice_request(&self, target: &str, is_early: bool, method: &str, params: &Value) {
        let Some(id) = params["requestId"].as_str() else { return };
        match method {
            "Network.requestWillBeSent" => self.begin_request(target, is_early, id, params),
            "Network.requestIntercepted" => self.stop_request(target, id),
            // Such a one is told of once, when it is over.
            "Network.requestServedFromMemoryCache" => {
                let resource = &params["resource"];
                let asked = json!({ "url": resource["url"], "method": "GET", "headers": {} });
                let began = json!({
                    "frameId": params["frameId"], "loaderId": params["loaderId"], "type": resource["type"],
                    "timestamp": params["timestamp"], "walltime": now(), "request": asked,
                });
                self.begin_request(target, is_early, id, &began);
                self.take_answer(id, &resource["response"]);
                self.end_request(id, &json!({ "timestamp": params["timestamp"] }));
            }
            "Network.responseReceived" => self.take_answer(id, &params["response"]),
            "Network.dataReceived" => {
                if let Some(request) = self.traffic.lock().unwrap().requests.get_mut(id) {
                    request.length += params["encodedDataLength"].as_u64().unwrap_or_default();
                }
            }
            "Network.loadingFinished" | "Network.loadingFailed" => self.end_request(id, params),
            _ => {}
        }
    }

    fn begin_request(&self, target: &str, is_early: bool, id: &str, params: &Value) {
        let request = &params["request"];
        let url = request["url"].as_str().unwrap_or_default();
        // A stream of events has no end, and nobody waits for the icon of a tab.
        let is_stream = params["type"] == "EventSource";
        if !is_stream && !url.ends_with("/favicon.ico") && !url.starts_with("data:") {
            self.state.send_modify(|state| {
                state.requests.insert(id.to_owned());
                state.quiet_since = None;
            });
        }
        let frame = if is_early { ROOT.to_owned() } else { self.ours(params["frameId"].as_str().unwrap_or_default()) };
        let brings = (params["type"] == "Document").then(|| (frame.clone(), text(&params["loaderId"])));
        if let Some((frame, loader)) = &brings {
            self.state.send_if_modified(|state| {
                let frame = state.frames.get_mut(frame);
                frame.map(|frame| frame.navigating = Some(loader.clone())).is_some()
            });
        }
        let wall = params["walltime"].as_f64().unwrap_or_default();
        let behind = wall - params["timestamp"].as_f64().unwrap_or_default();
        let redirected = params.get("redirectResponse").map(|response| describe_response(response, behind));
        let body = request["postData"].as_str();
        let bytes = body.and_then(bytes_of);
        let told = json!({
            "id": id, "kind": kind_of(params["type"].as_str().unwrap_or_default()), "navigation": brings.is_some(),
            "redirected": redirected, "frame": Self::frame_id(&frame), "at": wall, "wall": wall,
            "request": {
                "url": url, "method": request["method"], "headers": headers(&request["headers"]), "has_body": body.is_some(),
                "body": bytes.iter().map(|bytes| BASE64_STANDARD.encode(bytes)).collect::<Vec<_>>(),
                "text": body.filter(|_| bytes.is_none()),
            },
        });
        if self.wants(Topic::Network) {
            self.report("request", json!({ "data": told }));
        }
        let request = Request { target: target.to_owned(), brings, told, behind, is_held: false, length: 0 };
        self.traffic.lock().unwrap().requests.insert(id.to_owned(), request);
    }

    /// Lets the test decide about a request, if it wants to.
    fn stop_request(&self, target: &str, id: &str) {
        let held = {
            let mut traffic = self.traffic.lock().unwrap();
            let Traffic { requests, patterns } = &mut *traffic;
            let request = requests.get_mut(id).filter(|request| {
                let url = request.told["request"]["url"].as_str().unwrap_or_default();
                let address = url.split('#').next().unwrap_or_default();
                patterns.iter().any(|pattern| fits(pattern.as_bytes(), address.as_bytes()))
            });
            request.map(|request| {
                request.is_held = true;
                request.told.clone()
            })
        };
        match held {
            Some(told) => self.report("route", json!({ "data": told })),
            None => {
                if let Ok(inspector) = self.inspector() {
                    drop(inspector.send_to(target, "Network.interceptContinue", json!({ "requestId": id, "stage": "request" })));
                }
            }
        }
    }

    fn take_answer(&self, id: &str, response: &Value) {
        if !self.wants(Topic::Network) {
            return;
        }
        let Some(behind) = self.traffic.lock().unwrap().requests.get(id).map(|request| request.behind) else { return };
        if let Some(sent) = response.get("requestHeaders") {
            self.report("headers", json!({ "data": { "id": id, "of": "request", "headers": headers(sent) } }));
        }
        self.report("response", json!({ "data": { "id": id, "response": describe_response(response, behind) } }));
    }

    fn end_request(&self, id: &str, params: &Value) {
        let Some(Request { brings, behind, length, .. }) = self.traffic.lock().unwrap().requests.remove(id) else { return };
        self.state.send_modify(|state| {
            if state.requests.remove(id) && state.requests.is_empty() {
                state.quiet_since = Some(Instant::now());
            }
            // It may have brought something else, such as a file.
            if let Some((frame, loader)) = &brings
                && let Some(frame) = state.frames.get_mut(frame)
            {
                frame.navigating.take_if(|navigating| navigating == loader);
            }
        });
        if self.wants(Topic::Network) {
            let ended = params["timestamp"].as_f64().unwrap_or_default() + behind;
            let length = params["metrics"]["responseBodyBytesReceived"].as_u64().unwrap_or(length);
            let data = json!({ "id": id, "error": params.get("errorText"), "at": ended, "length": length });
            self.report("request_ended", json!({ "data": data }));
        }
    }
}

/// In seconds since 1970.
fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

fn text(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

fn headers(given: &Value) -> Map<String, Value> {
    given.as_object().into_iter().flatten().map(|(name, value)| (name.to_lowercase(), value.clone())).collect()
}

fn kind_of(kind: &str) -> &'static str {
    match kind {
        "Document" => "document",
        "StyleSheet" => "stylesheet",
        "Image" => "image",
        "Font" => "font",
        "Script" => "script",
        "XHR" => "xhr",
        "Fetch" => "fetch",
        "Ping" | "Beacon" => "ping",
        "WebSocket" => "websocket",
        "EventSource" => "eventsource",
        _ => "other",
    }
}

fn describe_response(response: &Value, behind: f64) -> Value {
    let timing = &response["timing"];
    let began = timing["startTime"].as_f64().unwrap_or_default();
    // Milliseconds after it began, or -1 for what it did without.
    let after = |name: &str| timing[name].as_f64().filter(|at| *at > 0.0).unwrap_or(-1.0);
    json!({
        "url": response["url"], "status": response["status"], "statusText": response["statusText"],
        "headers": headers(&response["headers"]), "protocol": null,
        "timing": {
            "requestTime": began + behind, "dnsStart": after("domainLookupStart"), "dnsEnd": after("domainLookupEnd"),
            "connectStart": after("connectStart"), "connectEnd": after("connectEnd"),
            "sslStart": after("secureConnectionStart"), "sendStart": after("requestStart"),
            "receiveHeadersEnd": after("responseStart"),
        },
    })
}

/// Whether `pattern`, in which `*` stands for any text and `?` for any character, is all of `text`.
fn fits(pattern: &[u8], text: &[u8]) -> bool {
    let (mut at, mut from) = (0, 0);
    let mut star = None;
    while from < text.len() {
        match pattern.get(at) {
            Some(b'*') => {
                star = Some((at, from));
                at += 1;
            }
            Some(b'\\') if pattern.get(at + 1) == Some(&text[from]) => (at, from) = (at + 2, from + 1),
            Some(character) if *character == b'?' || *character == text[from] => (at, from) = (at + 1, from + 1),
            _ => {
                let Some((before, taken)) = star else { return false };
                star = Some((before, taken + 1));
                (at, from) = (before + 1, taken + 1);
            }
        }
    }
    pattern[at..].iter().all(|character| *character == b'*')
}

impl Page {
    pub fn watch(&self, topic: Topic) {
        self.tab.topics.lock().unwrap().insert(topic);
    }

    /// Answers servers that ask for a name and password.
    pub async fn sign_in_with(&self, credentials: &Credentials) -> Result<()> {
        let Credentials { username, password, origin } = credentials.clone();
        self.ask(Ask::SignIn { username, password, origin }).await
    }

    pub async fn set_headers(&self, headers: &Map<String, Value>) -> Result<()> {
        let headers: Map<_, _> = headers.iter().map(|(name, value)| (name.clone(), text(value).into())).collect();
        self.tab.inspector()?.keep("Network.setExtraHTTPHeaders", json!({ "headers": headers }), |_| true).await.map(drop)
    }

    /// Holds requests that match any of `patterns`, which may contain `*` and `?`, until [`Self::decide`].
    pub async fn hold_requests(&self, patterns: &[String]) -> Result<()> {
        let known = std::mem::replace(&mut self.tab.traffic.lock().unwrap().patterns, patterns.to_vec());
        let is_on = !patterns.is_empty();
        if known.is_empty() != is_on {
            return Ok(());
        }
        let inspector = self.tab.inspector()?;
        // A cached answer would never be asked for.
        let cache = inspector.keep("Network.setResourceCachingDisabled", json!({ "disabled": is_on }), |_| true);
        // Without it, WebKit lets go of what it holds.
        let stops = inspector.keep("Network.setInterceptionEnabled", json!({ "enabled": is_on }), |_| true);
        if is_on && !self.tab.intercepts.swap(true, std::sync::atomic::Ordering::Relaxed) {
            let all = json!({ "url": ".*", "stage": "request", "isRegex": true });
            inspector.keep("Network.addInterception", all, |_| true).await?;
        }
        cache.await?;
        stops.await.map(drop)
    }

    /// How a held request goes on.
    pub async fn decide(&self, id: &str, decision: Decision) -> Result<()> {
        let target = {
            let mut traffic = self.tab.traffic.lock().unwrap();
            // The page went away or gave up on it in the meantime.
            let Some(Request { target, is_held: is_held @ true, .. }) = traffic.requests.get_mut(id) else { return Ok(()) };
            *is_held = false;
            target.clone()
        };
        let listed = |given: &Value| -> Map<String, Value> {
            let mut headers = Map::new();
            for header in given.as_array().into_iter().flatten() {
                let (name, value) = (text(&header["name"]), text(&header["value"]));
                match headers.get_mut(&name) {
                    Some(Value::String(known)) => known.extend([", ", &value]),
                    _ => drop(headers.insert(name, value.into())),
                }
            }
            headers
        };
        let (method, asked) = match decision {
            Decision::Continue { changes } if changes.is_empty() => {
                ("Network.interceptContinue", json!({ "requestId": id, "stage": "request" }))
            }
            Decision::Continue { changes } => {
                let mut asked = json!({ "requestId": id });
                for name in ["url", "method", "postData"] {
                    if let Some(change) = changes.get(name) {
                        asked[name] = change.clone();
                    }
                }
                if let Some(given) = changes.get("headers") {
                    asked["headers"] = listed(given).into();
                }
                ("Network.interceptWithRequest", asked)
            }
            Decision::Fulfill { answer } => {
                let headers = listed(answer.get("responseHeaders").unwrap_or(&Value::Null));
                let kind = headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("content-type")).map(|(_, kind)| text(kind));
                let asked = json!({
                    "requestId": id, "content": answer.get("body").unwrap_or(&"".into()), "base64Encoded": true,
                    "mimeType": kind.as_deref().and_then(|kind| kind.split(';').next()).unwrap_or_default(),
                    "status": answer.get("responseCode").unwrap_or(&200.into()), "statusText": "", "headers": headers,
                });
                ("Network.interceptRequestWithResponse", asked)
            }
            Decision::Abort { reason } => {
                let kind = match &*reason {
                    "AccessDenied" | "BlockedByClient" | "BlockedByResponse" => "AccessControl",
                    "Aborted" => "Cancellation",
                    "TimedOut" => "Timeout",
                    _ => "General",
                };
                ("Network.interceptRequestWithError", json!({ "requestId": id, "errorType": kind }))
            }
        };
        match self.tab.inspector()?.send_to(&target, method, asked).await {
            Err(error) if error.message.starts_with("Missing pending intercept") || crate::inspector::is_gone(&error) => Ok(()),
            outcome => outcome.map(drop),
        }
    }

    /// The body of an answer.
    pub async fn response_body(&self, id: &str) -> Result<Json> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Kept {
            body: String,
            base64_encoded: bool,
        }
        let kept = self.tab.inspector()?.send("Network.getResponseBody", json!({ "requestId": id })).await.map_err(|error| {
            PluginError::internal(format!("the browser no longer has the body of this response: {}", error.message))
        })?;
        let Kept { body, base64_encoded } = from_json(Some(&*kept))?;
        to_json(&json!({ "body": body, "encoded": base64_encoded }))
    }

    pub async fn answer_dialog(&self, accept: bool, text: Option<&str>) -> Result<()> {
        self.ask(Ask::AnswerDialog { page: self.number, accept, text: text.map(str::to_owned) }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_patterns() {
        let is_match = |pattern: &str, text: &str| fits(pattern.as_bytes(), text.as_bytes());
        assert!(is_match("*", "http://x/"));
        assert!(is_match("http://x/*.png", "http://x/a/b.png"));
        assert!(is_match("*a?c*", "xxabcyy"));
        assert!(is_match(r"*/a\?b=*", "http://x/a?b=1"));
        assert!(!is_match("http://x/*.png", "http://x/a.pngx"));
        assert!(!is_match(r"*/a\?b", "http://x/a1b"));
    }
}
