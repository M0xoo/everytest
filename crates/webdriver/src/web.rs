//! Pages in the web views of an app, which the browser plugin joins.

use std::{sync::Arc, time::Duration};

use everytest_protocol::{Method, SessionId, to_json};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::{Instant, sleep, timeout},
};

use crate::{
    failure::{Failure, Kind, Result},
    plugin::Plugin,
    session::text,
};

const SCRIPT: &str = include_str!("web.js");
const PAUSE: Duration = Duration::from_millis(50);

/// A window of the web view.
struct Window {
    page: u64,
    /// A connection to it that speaks the browser's own protocol.
    line: Value,
}

pub struct Web {
    plugin: Arc<Plugin>,
    session: SessionId,
    /// As the client calls it.
    pub name: String,
    /// On this computer, where the web view answers.
    pub port: u16,
    windows: Vec<Window>,
    now: usize,
    script_limit: u64,
    load_limit: Duration,
}

/// What a web view shows, as it says itself.
pub async fn pages(port: u16) -> Result<Vec<Value>> {
    let ask = async {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await?;
        stream.write_all(b"GET /json/list HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").await?;
        let mut said = Vec::new();
        let mut part = [0; 8192];
        loop {
            let length = stream.read(&mut part).await?;
            said.extend_from_slice(&part[..length]);
            let body = said.windows(4).position(|end| end == b"\r\n\r\n").map(|end| &said[end + 4..]);
            if let Some(Ok(Value::Array(pages))) = body.map(serde_json::from_slice) {
                return Ok(pages);
            }
            if length == 0 {
                return Ok(Vec::new());
            }
        }
    };
    let said: std::io::Result<_> = timeout(Duration::from_secs(5), ask).await.unwrap_or_else(|_| Ok(Vec::new()));
    let pages = said.map_err(|error| Failure::unknown(format!("the web view does not answer: {error}")))?;
    Ok(pages.into_iter().filter(|page| page["type"] == "page" || page["type"] == "webview").collect())
}

impl Web {
    pub async fn join(plugin: Arc<Plugin>, name: String, port: u16) -> Result<Self> {
        let setup = json!({
            "whole": true,
            "launch": { "number": port, "remote": { "address": format!("http://127.0.0.1:{port}"), "timeout": 30_000 } },
        });
        let session = plugin.request(Method::Open, None, None, Some(to_json(&setup)?)).await?;
        let session = session.as_u64().ok_or_else(|| Failure::unknown("the browser plugin did not open a session"))?;
        let limits = (30_000, Duration::from_secs(300));
        let mut web =
            Self { plugin, session, name, port, windows: Vec::new(), now: 0, script_limit: limits.0, load_limit: limits.1 };
        let found = web.act("meet", &json!({})).await?;
        for page in found.as_array().into_iter().flatten().filter_map(|told| told["page"].as_u64()) {
            let line = web.act("cdp_attach", &json!({ "page": page })).await?;
            web.windows.push(Window { page, line });
        }
        if web.windows.is_empty() {
            web.leave().await?;
            return Err(Failure::new(Kind::NoSuchWindow, format!("{} shows no page", web.name)));
        }
        Ok(web)
    }

    pub async fn leave(&self) -> Result<()> {
        self.plugin.request(Method::Close, Some(self.session), None, None).await?;
        Ok(())
    }

    async fn act(&self, action: &str, params: &Value) -> Result<Value> {
        Ok(self.plugin.request(Method::Call, Some(self.session), Some(action), Some(to_json(params)?)).await?)
    }

    async fn send(&self, method: &str, params: Value) -> Result<Value> {
        let Window { page, line } = &self.windows[self.now];
        self.act("cdp_send", &json!({ "page": page, "session": line, "method": method, "params": params })).await
    }

    /// Runs one of the functions of the script in the page.
    async fn run(&self, name: &str, given: Value) -> Result<Value> {
        let expression = format!("({SCRIPT})({}, {given})", Value::from(name));
        let asked = json!({ "expression": expression, "awaitPromise": true, "returnByValue": true, "userGesture": true });
        let said = self.send("Runtime.evaluate", asked).await?;
        if let Some(why) = said["exceptionDetails"]["exception"]["description"].as_str() {
            return Err(Failure::new(Kind::Script, why));
        }
        let said = &said["result"]["value"];
        let Some(message) = said["error"][1].as_str() else { return Ok(said["value"].clone()) };
        let kind = match said["error"][0].as_str() {
            Some("stale") => Kind::StaleElement,
            Some("selector") => Kind::InvalidSelector,
            Some("argument") => Kind::InvalidArgument,
            Some("interactable") => Kind::NotInteractable,
            Some("intercepted") => Kind::ClickIntercepted,
            Some("state") => Kind::InvalidElementState,
            Some("late") => Kind::ScriptTimeout,
            Some("unsupported") => Kind::UnsupportedOperation,
            _ => Kind::Script,
        };
        Err(Failure::new(kind, message))
    }

    /// Waits until the page is there that was asked for, if one was.
    async fn arrive(&self) -> Result<()> {
        let end = Instant::now() + self.load_limit;
        loop {
            sleep(PAUSE).await;
            // Between two pages there is nothing that could answer.
            if let Ok(state) = self.run("state", json!([])).await
                && state["leaves"] == false
                && state["ready"] == "complete"
            {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(Failure::new(Kind::Timeout, "the page did not load in time"));
            }
        }
    }

    async fn find(&self, body: &Value, around: Option<&str>, only_one: bool, implicit: Duration) -> Result<Value> {
        let (using, value) = (text(body, "using")?, text(body, "value")?);
        let end = Instant::now() + implicit;
        loop {
            let found = self.run("find", json!([using, value, around])).await?;
            let first = found.get(0).cloned();
            match first {
                Some(first) if only_one => return Ok(first),
                Some(_) => return Ok(found),
                None if Instant::now() >= end => {
                    let missing = format!("no such element: Unable to locate element: {using} `{value}`");
                    return if only_one { Err(Failure::new(Kind::NoSuchElement, missing)) } else { Ok(found) };
                }
                None => sleep(PAUSE).await,
            }
        }
    }

    async fn click(&self, id: &str) -> Result<()> {
        let at = self.run("reach", json!([id])).await?;
        if !at.is_null() {
            for (what, buttons) in [("mouseMoved", 0), ("mousePressed", 1), ("mouseReleased", 0)] {
                let button = if what == "mouseMoved" { "none" } else { "left" };
                let event =
                    json!({ "type": what, "x": at["x"], "y": at["y"], "button": button, "buttons": buttons, "clickCount": 1 });
                self.send("Input.dispatchMouseEvent", event).await?;
            }
        }
        self.arrive().await
    }

    async fn write(&self, id: &str, typed: &str) -> Result<()> {
        self.run("focus", json!([id])).await?;
        let mut held = 0;
        for character in typed.chars() {
            if character == '\u{e000}' {
                held = 0;
                continue;
            }
            if let Some(modifier) = modifier(character) {
                held ^= modifier;
                continue;
            }
            let (key, code) = named(character).unwrap_or_default();
            if key.is_empty() && !character.is_ascii() {
                self.send("Input.insertText", json!({ "text": character })).await?;
                continue;
            }
            let name = if key.is_empty() { character.to_string() } else { key.to_owned() };
            let code = if key.is_empty() { u32::from(character.to_ascii_uppercase()) } else { code };
            let text = match key {
                "" => Some(character.to_string()),
                "Enter" => Some("\r".to_owned()),
                _ => None,
            };
            let needs_shift = key.is_empty() && held & SHIFT == 0 && is_above(character);
            let with = if needs_shift { held | SHIFT } else { held };
            let shift = |kind: &str, modifiers: u32| json!({ "type": kind, "key": "Shift", "code": "ShiftLeft", "windowsVirtualKeyCode": 16, "modifiers": modifiers });
            if needs_shift {
                self.send("Input.dispatchKeyEvent", shift("rawKeyDown", with)).await?;
            }
            let mut event =
                json!({ "type": if text.is_some() { "keyDown" } else { "rawKeyDown" }, "key": name, "modifiers": with });
            // What is not a letter or a digit has another number on the keyboard than in the text.
            if !key.is_empty() || character.is_ascii_alphanumeric() || character == ' ' {
                event["windowsVirtualKeyCode"] = code.into();
            }
            let mut up = event.clone();
            if let Some(text) = text.filter(|_| held & !SHIFT == 0) {
                event["text"] = text.into();
            }
            up["type"] = "keyUp".into();
            self.send("Input.dispatchKeyEvent", event).await?;
            self.send("Input.dispatchKeyEvent", up).await?;
            if needs_shift {
                self.send("Input.dispatchKeyEvent", shift("keyUp", held)).await?;
            }
        }
        self.arrive().await
    }

    fn handles(&self) -> Vec<String> {
        self.windows.iter().map(|window| format!("CDwindow-{}", window.page)).collect()
    }

    /// Answers a command of the client, which is about the page now.
    pub async fn answer(&mut self, method: &str, path: &[&str], body: &Value, implicit: Duration) -> Result<Value> {
        match (method, path) {
            ("POST", ["element"]) => return self.find(body, None, true, implicit).await,
            ("POST", ["elements"]) => return self.find(body, None, false, implicit).await,
            ("POST", ["element", parent, "element"]) => return self.find(body, Some(parent), true, implicit).await,
            ("POST", ["element", parent, "elements"]) => return self.find(body, Some(parent), false, implicit).await,
            ("GET", ["element", "active"]) => return self.run("active", json!([])).await,
            ("POST", ["element", id, "click"]) => self.click(id).await?,
            ("POST", ["element", id, "clear"]) => return self.run("clear", json!([id])).await,
            ("POST", ["element", id, "value"]) => self.write(id, &crate::session::typed(body)?).await?,
            ("GET", ["element", id, what @ ("text" | "name" | "displayed" | "enabled" | "selected" | "rect")]) => {
                return self.run(what, json!([id])).await;
            }
            ("GET", ["element", id, what @ ("css" | "property" | "attribute"), name]) => {
                return self.run(what, json!([id, name])).await;
            }
            ("GET", [what @ ("title" | "url" | "source")]) => return self.run(what, json!([])).await,
            ("POST", ["url"]) => {
                let said = self.send("Page.navigate", json!({ "url": text(body, "url")? })).await?;
                if let Some(why) = said["errorText"].as_str().filter(|why| !why.is_empty()) {
                    return Err(Failure::unknown(format!("unknown error: {why}")));
                }
                self.arrive().await?;
            }
            ("POST", ["refresh"]) => {
                self.send("Page.reload", json!({})).await?;
                self.arrive().await?;
            }
            ("POST", [way @ ("back" | "forward")]) => {
                self.run("go", json!([if *way == "back" { -1 } else { 1 }])).await?;
                self.arrive().await?;
            }
            ("POST", ["execute"] | ["execute", _]) => {
                let is_late = matches!(path, [_, "async"]);
                let given = if body["args"].is_array() { &body["args"] } else { &json!([]) };
                return self.run("script", json!([text(body, "script")?, given, self.script_limit, is_late])).await;
            }
            ("GET", ["screenshot"]) => {
                return Ok(self.send("Page.captureScreenshot", json!({ "format": "png" })).await?["data"].take());
            }
            ("GET", ["window"]) => return Ok(self.handles()[self.now].clone().into()),
            ("GET", ["window", "handles"]) => return Ok(self.handles().into()),
            ("POST", ["window"]) => {
                let wanted = text(body, "handle").or_else(|_| text(body, "name"))?;
                let found = self.handles().iter().position(|handle| handle == wanted);
                self.now = found.ok_or_else(|| Failure::new(Kind::NoSuchWindow, format!("there is no window `{wanted}`")))?;
            }
            ("GET", ["cookie"]) => {
                let said = self.send("Network.getCookies", json!({})).await?;
                return Ok(said["cookies"].as_array().into_iter().flatten().map(cookie).collect());
            }
            ("DELETE", ["cookie"]) => drop(self.send("Network.clearBrowserCookies", json!({})).await?),
            _ => {
                let what = format!("`{method} /{}` is not supported in web views by EveryTest yet", path.join("/"));
                return Err(Failure::new(Kind::UnknownCommand, what));
            }
        }
        Ok(Value::Null)
    }

    /// Takes over how long scripts and pages may take.
    pub fn wait(&mut self, body: &Value) {
        if let Some(limit) = body["script"].as_u64() {
            self.script_limit = limit;
        }
        if let Some(limit) = body["pageLoad"].as_u64() {
            self.load_limit = Duration::from_millis(limit);
        }
    }
}

fn cookie(told: &Value) -> Value {
    let mut cookie = serde_json::Map::new();
    for name in ["name", "value", "path", "domain", "httpOnly", "secure", "sameSite"] {
        if !told[name].is_null() {
            cookie.insert(name.to_owned(), told[name].clone());
        }
    }
    if let Some(end) = told["expires"].as_f64().filter(|end| *end > 0.0) {
        cookie.insert("expiry".to_owned(), (end as u64).into());
    }
    cookie.into()
}

const SHIFT: u32 = 8;

/// Whether a key has to be held with the one for shift to write this.
fn is_above(character: char) -> bool {
    character.is_ascii_uppercase() || r#"~!@#$%^&*()_+{}|:"<>?"#.contains(character)
}

fn modifier(character: char) -> Option<u32> {
    Some(match character {
        '\u{e00a}' => 1,
        '\u{e009}' => 2,
        '\u{e03d}' => 4,
        '\u{e008}' => SHIFT,
        _ => return None,
    })
}

/// A key without a text: its name, and its number on the keyboard.
fn named(character: char) -> Option<(&'static str, u32)> {
    Some(match character {
        '\u{e003}' | '\u{8}' => ("Backspace", 8),
        '\u{e004}' | '\t' => ("Tab", 9),
        '\u{e006}' | '\u{e007}' | '\n' | '\r' => ("Enter", 13),
        '\u{e00c}' => ("Escape", 27),
        '\u{e00e}' => ("PageUp", 33),
        '\u{e00f}' => ("PageDown", 34),
        '\u{e010}' => ("End", 35),
        '\u{e011}' => ("Home", 36),
        '\u{e012}' => ("ArrowLeft", 37),
        '\u{e013}' => ("ArrowUp", 38),
        '\u{e014}' => ("ArrowRight", 39),
        '\u{e015}' => ("ArrowDown", 40),
        '\u{e017}' => ("Delete", 46),
        _ => return None,
    })
}
