//! What a page asks of the network, told to the test and changed by it.

use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use everytest_plugin_sdk::{Json, PluginError, Result, to_json};
use everytest_web::params::{Credentials, Decision, Topic};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::{page::Page, tab::Tab};

/// How many bytes of bodies the browser keeps for us, which is as many as it lets us ask for.
const KEPT: u64 = 200_000_000;

/// Where requests stop when somebody has to decide about them.
#[derive(Default)]
pub struct Gate {
    credentials: Option<Credentials>,
    /// The test decides about requests that match these.
    patterns: Vec<String>,
    /// What the browser calls our wish to stop requests.
    intercept: Option<String>,
    /// Requests that wait for what the test decides.
    held: BTreeSet<String>,
    /// Requests that were given the credentials; asking again means they are wrong.
    signed_in: BTreeSet<String>,
}

#[derive(Default)]
pub struct Traffic {
    /// Answers that send a request elsewhere. They are told with what is asked next.
    redirects: HashMap<String, Value>,
    /// What the browser calls our wish to keep bodies.
    collector: Option<String>,
}

impl Tab {
    pub fn notice_request(self: &Arc<Self>, context: &str, method: &str, params: &Value) {
        let request = &params["request"];
        let id = request["request"].as_str().unwrap_or_default();
        match method {
            "network.beforeRequestSent" => {
                // A stream of events has no end, and nobody waits for the icon of a tab.
                let url = request["url"].as_str().unwrap_or_default();
                let is_stream = Self::headers(&request["headers"]).get("accept").is_some_and(|kind| kind == "text/event-stream");
                if !is_stream && !url.ends_with("/favicon.ico") && !url.starts_with("data:") {
                    self.state.send_modify(|state| {
                        state.requests.insert(id.to_owned());
                        state.quiet_since = None;
                    });
                }
                self.ask(context, id, params);
            }
            "network.authRequired" => self.sign_in(id, params),
            "network.responseStarted" if self.wants(Topic::Network) => {
                let late = json!({ "id": id, "of": "request", "headers": Self::headers(&request["headers"]) });
                self.report("headers", json!({ "data": late }));
                let response = describe_response(params);
                let is_moving = matches!(response["status"].as_u64(), Some(301 | 302 | 303 | 307 | 308));
                if is_moving && !response["headers"]["location"].is_null() {
                    self.traffic.lock().unwrap().redirects.insert(id.to_owned(), response);
                    return;
                }
                self.report("response", json!({ "data": { "id": id, "response": response } }));
            }
            "network.responseCompleted" | "network.fetchError" => {
                self.state.send_modify(|state| {
                    if state.requests.remove(id) && state.requests.is_empty() {
                        state.quiet_since = Some(Instant::now());
                    }
                });
                let error = &params["errorText"];
                if !self.wants(Topic::Network) || (error.is_null() && self.traffic.lock().unwrap().redirects.contains_key(id)) {
                    return;
                }
                let ended = [&request["timings"]["responseEnd"], &params["timestamp"]];
                let ended = ended.into_iter().filter_map(Value::as_f64).find(|at| *at > 0.0).unwrap_or_default() / 1000.0;
                let length = &params["response"]["bytesReceived"];
                self.report("request_ended", json!({ "data": { "id": id, "error": error, "at": ended, "length": length } }));
            }
            _ => {}
        }
    }

    /// Tells the test about a request, and lets it decide if it wants to.
    fn ask(self: &Arc<Self>, context: &str, id: &str, params: &Value) {
        let request = &params["request"];
        let url = request["url"].as_str().unwrap_or_default();
        let is_blocked = params["isBlocked"] == true;
        let is_held = is_blocked && {
            let address = url.split('#').next().unwrap_or_default();
            let mut gate = self.gate.lock().unwrap();
            let is_meant = gate.patterns.iter().any(|pattern| fits(pattern.as_bytes(), address.as_bytes()));
            if is_meant {
                gate.held.insert(id.to_owned());
            }
            is_meant
        };
        if is_blocked && !is_held {
            drop(self.bidi.send("network.continueRequest", json!({ "request": id })));
        }
        let is_told = self.wants(Topic::Network);
        if !is_told && !is_held {
            return;
        }
        let redirected = self.traffic.lock().unwrap().redirects.remove(id);
        let navigation = !params["navigation"].is_null();
        let kind = if navigation { "document" } else { kind_of(request) };
        let at = request["timings"]["requestTime"].as_f64().filter(|at| *at > 0.0).or(params["timestamp"].as_f64());
        let at = at.unwrap_or_default() / 1000.0;
        let has_body = request["bodySize"].as_u64().is_some_and(|size| size > 0);
        let mut sent = json!({
            "id": id, "kind": kind, "navigation": navigation, "redirected": redirected, "frame": self.frame_id(context),
            "at": at, "wall": at,
            "request": {
                "url": url, "method": request["method"], "headers": Self::headers(&request["headers"]), "has_body": has_body,
                "body": [], "text": null,
            },
        });
        let events = [("request", is_told), ("route", is_held)].into_iter().filter(|(_, is_wanted)| *is_wanted);
        if !has_body {
            return events.for_each(|(event, _)| self.report(event, json!({ "data": sent })));
        }
        let asked = self.bidi.send("network.getData", json!({ "dataType": "request", "request": id }));
        let read = async move {
            #[derive(Deserialize)]
            struct Kept {
                bytes: Value,
            }
            if let Ok(kept) = asked.await
                && let Ok(Kept { bytes }) = serde_json::from_str(kept.get())
            {
                match bytes["type"].as_str() {
                    Some("base64") => sent["request"]["body"] = json!([bytes["value"]]),
                    _ => sent["request"]["text"] = bytes["value"].clone(),
                }
            }
            json!({ "data": sent })
        };
        let (known, reads) = tokio::sync::watch::channel(Value::Null);
        tokio::spawn(async move { known.send_replace(read.await) });
        for (event, _) in events {
            let mut reads = reads.clone();
            self.report_later(event, async move {
                reads.wait_for(|read| !read.is_null()).await.map(|read| read.clone()).unwrap_or_default()
            });
        }
    }

    fn sign_in(&self, id: &str, params: &Value) {
        if params["isBlocked"] != true {
            return;
        }
        let mut gate = self.gate.lock().unwrap();
        let url = params["request"]["url"].as_str().unwrap_or_default();
        let is_meant = |known: &&Credentials| {
            let origin = known.origin.as_deref().map(|origin| origin.trim_end_matches('/').to_lowercase());
            origin.is_none_or(|origin| {
                url.to_lowercase().strip_prefix(&origin).is_some_and(|rest| rest.starts_with(['/', '?', '#']) || rest.is_empty())
            })
        };
        let known = gate.credentials.clone();
        let known = known.as_ref().filter(is_meant).filter(|_| gate.signed_in.insert(id.to_owned()));
        let answer = match known {
            Some(Credentials { username, password, .. }) => {
                let credentials = json!({ "type": "password", "username": username, "password": password });
                json!({ "request": id, "action": "provideCredentials", "credentials": credentials })
            }
            None => json!({ "request": id, "action": "cancel" }),
        };
        drop(self.bidi.send("network.continueWithAuth", answer));
    }
}

fn kind_of(request: &Value) -> &str {
    match request["destination"].as_str().unwrap_or_default() {
        "document" | "embed" | "frame" | "iframe" | "object" => "document",
        "style" | "xslt" => "stylesheet",
        "audio" | "video" => "media",
        "track" => "texttrack",
        "" => match request["initiatorType"].as_str().unwrap_or_default() {
            "xmlhttprequest" => "xhr",
            "beacon" => "ping",
            kind @ ("eventsource" | "fetch") => kind,
            _ => "other",
        },
        kind @ ("font" | "image" | "manifest" | "script") => kind,
        _ => "other",
    }
}

fn describe_response(params: &Value) -> Value {
    let response = &params["response"];
    let timings = &params["request"]["timings"];
    let began = timings["requestTime"].as_f64().unwrap_or_default();
    // Milliseconds after it began, or -1 for what it did without.
    let after = |name: &str| timings[name].as_f64().filter(|at| *at > 0.0).map_or(-1.0, |at| at - began);
    json!({
        "url": response["url"], "status": response["status"], "statusText": response["statusText"],
        "headers": Tab::headers(&response["headers"]), "protocol": response["protocol"],
        "timing": {
            "requestTime": began / 1000.0, "dnsStart": after("dnsStart"), "dnsEnd": after("dnsEnd"),
            "connectStart": after("connectStart"), "connectEnd": after("connectEnd"), "sslStart": after("tlsStart"),
            "sendStart": after("requestStart"), "receiveHeadersEnd": after("responseStart"),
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
    pub async fn watch(&self, topic: Topic) -> Result<()> {
        if self.tab.topics.lock().unwrap().insert(topic) && topic == Topic::Network {
            self.collect().await?;
        }
        Ok(())
    }

    /// Has the browser keep what requests and their answers carry.
    async fn collect(&self) -> Result<()> {
        #[derive(Deserialize)]
        struct Added {
            collector: String,
        }
        if self.tab.traffic.lock().unwrap().collector.is_some() {
            return Ok(());
        }
        let wanted = json!({ "dataTypes": ["request", "response"], "maxEncodedDataSize": KEPT, "contexts": [self.tab.root] });
        let Added { collector } = self.tab.bidi.request("network.addDataCollector", wanted).await?;
        self.tab.traffic.lock().unwrap().collector = Some(collector);
        Ok(())
    }

    /// Answers servers that ask for a name and password.
    pub fn sign_in_with(&self, credentials: Credentials) {
        self.tab.gate.lock().unwrap().credentials = Some(credentials).filter(|known| !known.username.is_empty());
    }

    pub async fn set_headers(&self, headers: &serde_json::Map<String, Value>) -> Result<()> {
        let headers = listed(headers.iter().map(|(name, value)| (name.as_str(), value)));
        let asked = json!({ "headers": headers, "contexts": [self.tab.root] });
        self.tab.bidi.send("network.setExtraHeaders", asked).await.map(drop)
    }

    /// Holds requests that match any of `patterns`, which may contain `*` and `?`, until [`Self::decide`].
    pub async fn hold_requests(&self, patterns: &[String]) -> Result<()> {
        #[derive(Deserialize)]
        struct Added {
            intercept: String,
        }
        let known = {
            let mut gate = self.tab.gate.lock().unwrap();
            gate.patterns = patterns.to_vec();
            gate.intercept.clone()
        };
        if patterns.is_empty() == known.is_none() {
            return Ok(());
        }
        // A cached answer would never be asked for.
        let cache = json!({ "cacheBehavior": if known.is_some() { "default" } else { "bypass" }, "contexts": [self.tab.root] });
        let cache = self.tab.bidi.send("network.setCacheBehavior", cache);
        let intercept = match known {
            Some(known) => {
                self.tab.bidi.send("network.removeIntercept", json!({ "intercept": known })).await?;
                // The browser still waits for a decision about these, which may never come.
                let held = std::mem::take(&mut self.tab.gate.lock().unwrap().held);
                for id in held {
                    drop(self.tab.bidi.send("network.continueRequest", json!({ "request": id })));
                }
                None
            }
            None => {
                self.collect().await?;
                let wanted = json!({ "phases": ["beforeRequestSent"], "contexts": [self.tab.root] });
                Some(self.tab.bidi.request::<Added>("network.addIntercept", wanted).await?.intercept)
            }
        };
        self.tab.gate.lock().unwrap().intercept = intercept;
        cache.await.map(drop)
    }

    pub async fn decide(&self, id: &str, decision: Decision) -> Result<()> {
        self.tab.gate.lock().unwrap().held.remove(id);
        let body = |given: &Value| json!({ "type": "base64", "value": given });
        let headers = |given: &Value| {
            let given = given.as_array().into_iter().flatten();
            listed(given.map(|header| (header["name"].as_str().unwrap_or_default(), &header["value"])))
        };
        let mut asked = json!({ "request": id });
        let method = match decision {
            Decision::Continue { changes } => {
                for name in ["url", "method"] {
                    if let Some(change) = changes.get(name) {
                        asked[name] = change.clone();
                    }
                }
                if let Some(given) = changes.get("headers") {
                    asked["headers"] = headers(given);
                }
                if let Some(given) = changes.get("postData") {
                    asked["body"] = body(given);
                }
                "network.continueRequest"
            }
            Decision::Fulfill { answer } => {
                asked["statusCode"] = answer.get("responseCode").cloned().unwrap_or(200.into());
                asked["reasonPhrase"] = "".into();
                asked["headers"] = headers(answer.get("responseHeaders").unwrap_or(&Value::Null));
                asked["body"] = body(answer.get("body").unwrap_or(&"".into()));
                "network.provideResponse"
            }
            // The page always hears the same reason.
            Decision::Abort { .. } => "network.failRequest",
        };
        match self.tab.bidi.send(method, asked).await {
            // The page went away or gave up on it in the meantime.
            Err(error) if error.message.starts_with("no such request") => Ok(()),
            outcome => outcome.map(drop),
        }
    }

    /// The body of an answer.
    pub async fn response_body(&self, id: &str) -> Result<Json> {
        #[derive(Deserialize)]
        struct Kept {
            bytes: Value,
        }
        let asked = json!({ "dataType": "response", "request": id });
        let kept: Kept = self.tab.bidi.request("network.getData", asked).await.map_err(|error| {
            PluginError::internal(format!("the browser no longer has the body of this response: {}", error.message))
        })?;
        to_json(&json!({ "body": kept.bytes["value"], "encoded": kept.bytes["type"] == "base64" }))
    }

    pub async fn answer_dialog(&self, accept: bool, text: Option<&str>) -> Result<()> {
        let mut answer = json!({ "context": self.tab.root, "accept": accept });
        if let Some(text) = text {
            answer["userText"] = text.into();
        }
        self.tab.bidi.send("browsingContext.handleUserPrompt", answer).await.map(drop)
    }
}

/// Headers as the browser wants them.
fn listed<'a>(headers: impl Iterator<Item = (&'a str, &'a Value)>) -> Value {
    let text = |value: &Value| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    headers.map(|(name, value)| json!({ "name": name, "value": { "type": "string", "value": text(value) } })).collect()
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
