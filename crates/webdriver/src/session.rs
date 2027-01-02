//! One session: the commands of WebDriver that every platform has.

use std::{
    collections::HashMap,
    iter,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use everytest_protocol::{Method, SessionId, to_json};
use serde_json::{Map, Value, json};
use tokio::time::sleep;

use crate::{
    android::{self, Seen},
    failure::{Failure, Kind, Result},
    ios,
    plugin::Plugin,
    pointers::{self, Gesture},
    recording::{LogRead, Recording},
    tree::{Area, Node},
    web::{self, Web},
};

/// The name under which WebDriver tells and takes elements.
pub const ELEMENT: &str = "element-6066-11e4-a52e-4f735466cecf";

/// The context of the app itself.
const NATIVE: &str = "NATIVE_APP";

/// An app that has been quiet for this long is done with what it was asked for. It is what Appium waits for as well.
const QUIET_FOR: u64 = 500;
/// Some changes come without an event.
const LOOKS_EVERY: Duration = Duration::from_millis(250);
/// What has not moved for this long can be hit.
const STILL_FOR: Duration = Duration::from_millis(20);
const REFUSED_FOR: Duration = Duration::from_secs(10);
/// How often to aim at something that moves away: the last time, the finger comes down wherever it was.
pub const LAST: [bool; 5] = [false, false, false, false, true];

/// How an element was found.
#[derive(Debug, Clone)]
struct How {
    using: String,
    value: String,
    parent: Option<String>,
}

#[derive(Debug, Clone)]
struct Known {
    key: String,
    /// Only for one that was looked for alone; any other is not looked for again.
    how: Option<How>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Platform {
    Android,
    Ios,
}

pub struct Session {
    pub platform: Platform,
    pub plugin: Arc<Plugin>,
    pub phone: SessionId,
    /// Whether the client may run commands on the device.
    pub allows_shell: bool,
    /// What the client is told that it got.
    pub capabilities: Value,
    pub settings: Map<String, Value>,
    /// The app under test.
    pub package: Option<String>,
    pub activity: Option<String>,
    implicit: Duration,
    elements: HashMap<String, Known>,
    /// When something was last done.
    did: Option<Instant>,
    /// The web view that commands are for, instead of the app.
    web: Option<Web>,
    browser: Option<Arc<Plugin>>,
    pub recording: Option<Recording>,
    pub log_read: Option<LogRead>,
    pub has_companion: bool,
    /// The file with what the camera of the emulator sees.
    pub image: Option<PathBuf>,
}

pub fn text<'v>(value: &'v Value, name: &str) -> Result<&'v str> {
    value[name].as_str().ok_or_else(|| Failure::argument(format!("`{name}` has to be a text")))
}

/// What a client may send as a list or as a text.
pub fn typed(body: &Value) -> Result<String> {
    if let Some(text) = body["text"].as_str() {
        return Ok(text.to_owned());
    }
    let parts = body["value"].as_array().ok_or_else(|| Failure::argument("there is no `text` to type"))?;
    Ok(parts.iter().map(|part| part.as_str().map_or_else(|| part.to_string(), ToOwned::to_owned)).collect())
}

impl Session {
    pub fn new(platform: Platform, plugin: Arc<Plugin>, phone: SessionId, allows_shell: bool) -> Self {
        Self {
            platform,
            plugin,
            phone,
            allows_shell,
            capabilities: Value::Null,
            settings: Map::new(),
            package: None,
            activity: None,
            implicit: Duration::ZERO,
            elements: HashMap::new(),
            did: None,
            web: None,
            browser: None,
            recording: None,
            log_read: None,
            has_companion: false,
            image: None,
        }
    }

    /// Calls an action of the plugin.
    pub async fn act(&self, action: &str, arguments: Value) -> Result<Value> {
        let usage = json!({ "args": [arguments], "timeout": 30_000 });
        Ok(self.plugin.request(Method::Call, Some(self.phone), Some(action), Some(to_json(&usage)?)).await?)
    }

    /// Asks the helper on the device.
    pub async fn ask(&self, message: Value) -> Result<Value> {
        self.act("ask", message).await
    }

    /// The web views of the device: what a client calls each, and the socket that it answers on.
    async fn web_views(&self) -> Result<Vec<(String, String)>> {
        let mut found = Vec::new();
        for (name, socket) in self.web_sockets().await? {
            let port = self.act("forward", socket.clone().into()).await?;
            let port = port.as_u64().and_then(|port| u16::try_from(port).ok()).unwrap_or_default();
            // One without a page is nothing that a test could do something with.
            let has_pages = !web::pages(port).await.unwrap_or_default().is_empty();
            self.act("endForward", port.into()).await?;
            if has_pages {
                found.push((name, socket));
            }
        }
        Ok(found)
    }

    /// Lets the commands that follow be for a web view, or for the app again.
    pub async fn switch(&mut self, name: &str) -> Result<()> {
        if self.web.as_ref().is_some_and(|web| web.name == name) {
            return Ok(());
        }
        let missing = || Failure::new(Kind::NoSuchContext, "No such context found.");
        let socket = if name == NATIVE {
            None
        } else {
            let views = self.web_views().await?;
            // `WEBVIEW` alone is the first one.
            let is_it = |known: &str| known == name || name == "WEBVIEW" && known.starts_with("WEBVIEW_");
            Some(views.into_iter().find(|(known, _)| is_it(known)).ok_or_else(missing)?)
        };
        if let Some(web) = self.web.take() {
            let left = web.leave().await;
            self.act("endForward", web.port.into()).await?;
            left?;
        }
        let Some((name, socket)) = socket else {
            self.did();
            return Ok(());
        };
        let browser = match self.browser.clone().filter(|browser| !browser.is_gone()) {
            Some(browser) => browser,
            None => Arc::clone(self.browser.insert(Arc::new(Plugin::start("chromium").await?))),
        };
        let port = self.act("forward", socket.into()).await?;
        let port = port.as_u64().and_then(|port| u16::try_from(port).ok());
        let port = port.ok_or_else(|| Failure::unknown("the device gave no port for the web view"))?;
        match Web::join(browser, name, port).await {
            Ok(web) => self.web = Some(web),
            Err(failure) => {
                self.act("endForward", port.into()).await?;
                return Err(failure);
            }
        }
        Ok(())
    }

    pub async fn close(&mut self) -> Result<()> {
        // A device that is gone has nothing left to give back.
        let _ = self.switch(NATIVE).await;
        let _ = self.stop_recording().await;
        self.forget_image();
        if let Some(browser) = self.browser.take() {
            browser.stop().await;
        }
        self.plugin.request(Method::Close, Some(self.phone), None, None).await?;
        Ok(())
    }

    pub async fn look(&self) -> Result<Seen> {
        if self.platform == Platform::Ios {
            return Ok(ios::seen(&self.ask(json!({ "do": "look" })).await?));
        }
        Ok(Seen::new(&self.ask(json!({ "do": "look", "all": true })).await?, &self.settings))
    }

    /// Notes that something was just done. The app may need a moment before it shows the first sign of it.
    pub fn did(&mut self) {
        self.did = Some(Instant::now());
    }

    /// How long to wait for an app to be quiet, as a test sets it for Appium too.
    fn patience(&self) -> u64 {
        self.settings.get("waitForIdleTimeout").and_then(Value::as_u64).unwrap_or(10_000)
    }

    /// What is there once the app has been quiet. It is what Appium answers from: what comes a little later may put
    /// something else first, move it, or replace the whole screen by one with the same elements.
    pub async fn settled(&mut self) -> Result<Seen> {
        if self.platform == Platform::Ios {
            return self.settled_iphone(self.patience()).await;
        }
        let ago = self.did.map(|did| did.elapsed().as_millis() as u64);
        let message = json!({ "do": "look", "all": true, "quiet": QUIET_FOR, "limit": self.patience(), "ago": ago });
        Ok(Seen::new(&self.ask(message).await?, &self.settings))
    }

    fn found(&self, seen: &Seen, using: &str, value: &str, around: Option<usize>) -> Result<Vec<usize>> {
        match self.platform {
            Platform::Android => seen.find(using, value, around, self),
            Platform::Ios => ios::find(seen, using, value, around),
        }
    }

    fn visible(&self, seen: &Seen, node: usize) -> Area {
        match self.platform {
            Platform::Android => seen.visible(node),
            Platform::Ios => ios::visible(seen, node),
        }
    }

    fn remember(&mut self, node: &Node, how: Option<How>) -> Value {
        let known = self.elements.iter().find(|(_, known)| known.key == node.key).map(|(id, _)| id.clone());
        let id = known.unwrap_or_else(|| {
            let id = format!("00000000-0000-4000-8000-{:012x}", self.elements.len() + 1);
            self.elements.insert(id.clone(), Known { key: node.key.clone(), how: None });
            id
        });
        if let (Some(known), Some(how)) = (self.elements.get_mut(&id), how) {
            known.how = Some(how);
        }
        json!({ ELEMENT: id })
    }

    /// Finds the first element, or all of them.
    async fn find(&mut self, body: &Value, parent: Option<&str>, is_one: bool) -> Result<Value> {
        let how = How {
            using: text(body, "using")?.to_owned(),
            value: text(body, "value")?.to_owned(),
            parent: parent.map(ToOwned::to_owned),
        };
        if is_one && self.platform == Platform::Android && how.using == "-android uiautomator" {
            self.scroll_for(&how.value).await?;
        }
        let end = Instant::now() + self.implicit;
        loop {
            let seen = self.settled().await?;
            let (seen, around) = match parent {
                Some(parent) => self.resolve(parent, seen).map(|(seen, node)| (seen, Some(node)))?,
                None => (seen, None),
            };
            let mut seen = seen;
            if self.platform == Platform::Ios && ios::asks_about(&how.using, &how.value) {
                let all: Vec<_> = (0..seen.whole.nodes.len()).collect();
                self.ask_about(&mut seen, &all).await?;
            }
            let found = self.found(&seen, &how.using, &how.value, around)?;
            if !found.is_empty() {
                let nodes: Vec<_> = found.iter().map(|node| seen.whole.nodes[*node].clone()).collect();
                if is_one {
                    return Ok(self.remember(&nodes[0], Some(how)));
                }
                return Ok(nodes.iter().map(|node| self.remember(node, None)).collect());
            }
            if Instant::now() >= end {
                break;
            }
            self.ask(json!({ "do": "wait", "since": seen.changes, "limit": LOOKS_EVERY.as_millis() as u64 })).await?;
        }
        if !is_one {
            return Ok(json!([]));
        }
        Err(Failure::new(
            Kind::NoSuchElement,
            format!(
                "An element could not be located on the page using the given search parameters: {} `{}`",
                how.using, how.value
            ),
        ))
    }

    /// Where an element is by now. One that is gone is looked for again the way it was found.
    fn resolve(&mut self, id: &str, seen: Seen) -> Result<(Seen, usize)> {
        let known = self.elements.get(id).cloned();
        let known =
            known.ok_or_else(|| Failure::new(Kind::NoSuchElement, format!("there is no element `{id}` in this session")))?;
        if let Some(node) = seen.whole.by_key(&known.key) {
            return Ok((seen, node));
        }
        let gone = || Failure::new(Kind::StaleElement, "The element is not on the screen any more, and nothing like it is there");
        let how = known.how.ok_or_else(gone)?;
        // One that was looked for in another one that is gone as well is lost.
        let around = match &how.parent {
            Some(parent) => {
                let parent = self.elements.get(parent).and_then(|parent| seen.whole.by_key(&parent.key));
                Some(parent.ok_or_else(gone)?)
            }
            None => None,
        };
        let node = *self.found(&seen, &how.using, &how.value, around)?.first().ok_or_else(gone)?;
        // What is like it on another screen is something else.
        let window = |key: &str| key.split_once(':').map(|(window, _)| window.to_owned());
        if window(&seen.whole.nodes[node].key) != window(&known.key) {
            return Err(gone());
        }
        if let Some(known) = self.elements.get_mut(id) {
            known.key.clone_from(&seen.whole.nodes[node].key);
        }
        Ok((seen, node))
    }

    /// An element as it is once the app is quiet.
    pub async fn element(&mut self, id: &str) -> Result<(Seen, usize)> {
        let seen = self.settled().await?;
        self.resolve(id, seen)
    }

    /// An element to put a finger on, once it is where it stays.
    pub async fn reach(&mut self, id: &str) -> Result<(Seen, usize)> {
        let (mut seen, mut node) = self.element(id).await?;
        // An app that is never quiet, or that nobody waits for, may be moving it.
        for _ in 0..50 {
            if seen.is_quiet {
                break;
            }
            let before = seen.whole.nodes[node].area;
            sleep(STILL_FOR).await;
            seen = self.look().await?;
            (seen, node) = self.resolve(id, seen)?;
            if seen.whole.nodes[node].area == before {
                break;
            }
        }
        Ok((seen, node))
    }

    /// Plays a gesture as soon as the system lets it, which it may not do while an app starts. Answers false, without having
    /// touched anything, if the element it is meant for is not where it was any more.
    pub async fn play(&mut self, gesture: &Gesture, on: Option<&Node>) -> Result<bool> {
        if gesture.is_empty() {
            return Ok(true);
        }
        if self.platform == Platform::Ios {
            return self.play_on_iphone(gesture).await;
        }
        let mut message = json!({ "do": "pointers", "events": gesture.told() });
        if let Some(Node { key, area, .. }) = on {
            message["on"] = json!({ "key": key, "box": [area.left, area.top, area.right, area.bottom] });
        }
        let end = Instant::now() + REFUSED_FOR;
        loop {
            match self.ask(message.clone()).await? {
                Value::Bool(false) if Instant::now() >= end => return Err(Failure::unknown("the system refuses the touch")),
                Value::Bool(false) => sleep(STILL_FOR).await,
                Value::String(_) => return Ok(false),
                _ => break,
            }
        }
        self.did();
        Ok(true)
    }

    pub async fn tap(&mut self, id: &str) -> Result<()> {
        for is_last in LAST {
            let (seen, node) = self.reach(id).await?;
            let area = self.visible(&seen, node);
            let (at, held) = if self.platform == Platform::Ios { ios::tap(&seen, node, area) } else { (area.middle(), 0.0) };
            if self.play(&Gesture::tap(at, 1, held), (!is_last).then_some(&seen.whole.nodes[node])).await? {
                break;
            }
        }
        Ok(())
    }

    /// Types with the keys, or puts a text that has none behind what is in the field.
    pub async fn type_keys(&mut self, text: &str) -> Result<()> {
        if self.platform == Platform::Ios {
            return self.type_on_iphone(text).await;
        }
        for part in text.split_inclusive(android::is_special) {
            let plain = part.trim_end_matches(android::is_special);
            if !plain.is_empty() && self.ask(json!({ "do": "type", "text": plain })).await? == false {
                let focused = self.look().await?;
                let field = focused.whole.nodes.iter().find(|node| node.is("focused"));
                let field = field.ok_or_else(|| Failure::new(Kind::InvalidElementState, "nothing has the focus"))?;
                let text = android::written(field).to_owned() + plain;
                self.ask(json!({ "do": "set", "key": field.key, "text": text })).await?;
            }
            for special in part[plain.len()..].chars() {
                if let Some(code) = android::special(special)? {
                    self.ask(json!({ "do": "key", "code": code, "meta": 0 })).await?;
                    self.did();
                }
            }
        }
        self.did();
        Ok(())
    }

    async fn actions(&mut self, body: &Value) -> Result<Value> {
        let origins = pointers::origins(&body["actions"]);
        let mut keys = String::new();
        for is_last in LAST {
            // A finger finds what is under it, so that has to be what the test expects.
            self.settled().await?;
            let mut middles = HashMap::new();
            let mut on = None;
            for id in &origins {
                let (seen, node) = self.reach(id).await?;
                middles.insert(id.clone(), self.visible(&seen, node).middle());
                on = Some(seen.whole.nodes[node].clone());
            }
            let gesture;
            (gesture, keys) = pointers::read(&body["actions"], &middles)?;
            if !gesture.is_empty() && !keys.is_empty() {
                return Err(Failure::new(
                    Kind::UnsupportedOperation,
                    "keys and pointers in the same actions are not supported yet",
                ));
            }
            if self.play(&gesture, on.as_ref().filter(|_| !is_last && origins.len() == 1)).await? {
                break;
            }
        }
        if keys.contains(android::is_modifier) {
            return Err(Failure::new(
                Kind::UnsupportedOperation,
                "keys that are held while others are pressed are not supported yet",
            ));
        }
        self.type_keys(&keys).await?;
        Ok(Value::Null)
    }

    /// Answers a command, whose path is what comes after the id of the session.
    pub async fn answer(&mut self, method: &str, path: &[&str], body: &Value) -> Result<Value> {
        let is_about_the_app = match path {
            [] | ["appium" | "context" | "contexts" | "orientation" | "location" | "timeouts" | "log" | "se", ..] => true,
            ["execute", ..] => body["script"].as_str().is_some_and(|script| script.starts_with("mobile:")),
            _ => false,
        };
        if let Some(web) = &mut self.web {
            if !is_about_the_app {
                return web.answer(method, path, body, self.implicit).await;
            }
            if path == ["timeouts"] {
                web.wait(body);
            }
        }
        if self.platform == Platform::Ios {
            match (method, path) {
                ("POST", ["element", id, "value"]) => return self.write_on_iphone(id, &typed(body)?).await.map(|()| Value::Null),
                ("POST", ["element", id, "clear"]) => return self.clear_on_iphone(id).await.map(|()| Value::Null),
                ("GET", ["element", id, "text"]) => {
                    let (seen, node) = self.element(id).await?;
                    return Ok(ios::words(&seen.whole.nodes[node]).into());
                }
                ("GET", ["element", id, "displayed"]) => {
                    let (mut seen, node) = self.element(id).await?;
                    self.ask_about(&mut seen, &[node]).await?;
                    return Ok(seen.whole.nodes[node].is("visible").into());
                }
                ("GET", ["element", id, "name"]) => {
                    let (seen, node) = self.element(id).await?;
                    return Ok(seen.whole.nodes[node].name.clone().into());
                }
                ("GET", ["element", id, "attribute" | "property", name]) => {
                    let (mut seen, node) = self.element(id).await?;
                    if matches!(ios::known(name), Some("visible" | "accessible")) {
                        self.ask_about(&mut seen, &[node]).await?;
                    }
                    return ios::attribute(&seen, node, name);
                }
                ("GET", ["element", id, what @ ("rect" | "location" | "size")]) => {
                    let (seen, node) = self.element(id).await?;
                    let sides: &[&str] = match *what {
                        "location" => &["x", "y"],
                        "size" => &["width", "height"],
                        _ => &["x", "y", "width", "height"],
                    };
                    return Ok(ios::rect(&seen.whole.nodes[node], sides));
                }
                ("GET", ["source"]) => return self.source_of_iphone().await.map(Value::from),
                ("GET", ["screenshot"]) => return self.act("screenshot", json!({})).await,
                ("GET", ["context"]) => return Ok(NATIVE.into()),
                ("GET", ["element", _, "screenshot"]) | (_, ["contexts" | "context"] | ["appium", "element", ..]) => {
                    return self.answer_on_iphone(method, path, body).await;
                }
                _ => {}
            }
        }
        match (method, path) {
            ("GET", []) => return Ok(self.capabilities.clone()),
            ("GET", ["appium", "capabilities"]) => return Ok(json!({ "capabilities": self.capabilities })),
            ("GET", ["timeouts"]) => return Ok(json!({ "command": 60_000, "implicit": self.implicit.as_millis() as u64 })),
            ("POST", ["timeouts"]) => {
                let implicit = match body["type"].as_str() {
                    Some("implicit") => &body["ms"],
                    _ => &body["implicit"],
                };
                if let Some(implicit) = implicit.as_f64() {
                    self.implicit = Duration::from_millis(implicit.max(0.0) as u64);
                }
            }
            ("POST", ["timeouts", "implicit_wait"]) => {
                self.implicit = Duration::from_millis(body["ms"].as_u64().unwrap_or_default());
            }
            ("POST", ["element"]) => return self.find(body, None, true).await,
            ("POST", ["elements"]) => return self.find(body, None, false).await,
            ("POST", ["element", parent, "element"]) => return self.find(body, Some(parent), true).await,
            ("POST", ["element", parent, "elements"]) => return self.find(body, Some(parent), false).await,
            ("GET", ["element", "active"]) => {
                let seen = self.settled().await?;
                let focused = seen.whole.nodes.iter().find(|node| node.is("focused"));
                let focused = focused.ok_or_else(|| Failure::new(Kind::NoSuchElement, "nothing has the focus"))?;
                return Ok(self.remember(focused, None));
            }
            ("POST", ["element", id, "click"]) => self.tap(id).await?,
            ("POST", ["element", id, "value"] | ["appium", "element", id, "replace_value"]) => {
                self.write(id, &typed(body)?).await?
            }
            ("POST", ["element", id, "clear"]) => self.write(id, "").await?,
            (
                "GET",
                ["element", id, what @ ("text" | "enabled" | "displayed" | "selected" | "name" | "rect" | "location" | "size")],
            ) => {
                let (seen, node) = self.element(id).await?;
                let area = seen.visible(node);
                let node = &seen.whole.nodes[node];
                return Ok(match *what {
                    "text" => node.get("text").unwrap_or_default().into(),
                    "enabled" => node.is("enabled").into(),
                    "displayed" => node.is("displayed").into(),
                    "selected" => node.is("selected").into(),
                    "name" => node.get("content-desc").into(),
                    _ => {
                        let mut rect = json!({ "x": area.left, "y": area.top, "width": area.right - area.left, "height": area.bottom - area.top });
                        let left_out: &[&str] = match *what {
                            "location" => &["width", "height"],
                            "size" => &["x", "y"],
                            _ => &[],
                        };
                        if let Some(rect) = rect.as_object_mut() {
                            rect.retain(|side, _| !left_out.contains(&&**side));
                            rect.values_mut().for_each(|side| *side = (side.as_f64().unwrap_or_default() as i64).into());
                        }
                        rect
                    }
                });
            }
            ("GET", ["element", id, "attribute" | "property", name]) => {
                let (seen, node) = self.element(id).await?;
                return android::attribute(&seen, node, name);
            }
            ("GET", ["element", id, "screenshot"]) => {
                let (seen, node) = self.element(id).await?;
                let area = seen.visible(node);
                return self.ask(json!({ "do": "picture", "box": [area.left, area.top, area.right, area.bottom] })).await;
            }
            ("GET", ["screenshot"]) => return self.ask(json!({ "do": "picture" })).await,
            ("GET", ["source"]) => return Ok(self.settled().await?.source().into()),
            ("POST", ["actions"]) => return self.actions(body).await,
            // Nothing is ever held between two commands.
            ("DELETE", ["actions"]) => {}
            ("GET", ["window", "rect"] | ["window", "current", "size"]) => {
                let area = self.look().await?.window();
                return Ok(json!({
                    "x": 0, "y": 0, "width": (area.right - area.left) as i64, "height": (area.bottom - area.top) as i64,
                }));
            }
            ("GET", ["appium", "settings"]) => return Ok(self.settings.clone().into()),
            ("POST", ["appium", "settings"]) => self.set(&body["settings"])?,
            ("GET", ["context"]) => return Ok(self.web.as_ref().map_or(NATIVE, |web| &web.name).into()),
            ("GET", ["contexts"]) => {
                let views = self.web_views().await?;
                return Ok(iter::once(NATIVE.to_owned()).chain(views.into_iter().map(|(name, _)| name)).collect());
            }
            ("POST", ["context"]) => self.switch(body["name"].as_str().unwrap_or(NATIVE)).await?,
            ("POST", ["execute", "sync"] | ["execute"]) => {
                let script = text(body, "script")?;
                let arguments = body["args"].get(0).cloned().unwrap_or_else(|| json!({}));
                let name = script.strip_prefix("mobile:").map(str::trim);
                let name = name.ok_or_else(|| {
                    Failure::new(
                        Kind::UnsupportedOperation,
                        "JavaScript only runs in web views, and the context is that of the app",
                    )
                })?;
                if self.platform == Platform::Ios {
                    return self.execute_on_iphone(name, &arguments).await;
                }
                android::check(name, &arguments)?;
                return self.execute(name, &arguments).await;
            }
            _ if self.platform == Platform::Ios => return self.answer_on_iphone(method, path, body).await,
            _ => return self.device(method, path, body).await,
        }
        Ok(Value::Null)
    }

    pub fn set(&mut self, settings: &Value) -> Result<()> {
        let settings = settings.as_object().ok_or_else(|| Failure::argument("`settings` has to be an object"))?;
        for (name, value) in settings {
            match self.platform {
                Platform::Android => android::setting(name)?,
                Platform::Ios => ios::setting(name)?,
            }
            self.settings.insert(name.clone(), value.clone());
        }
        Ok(())
    }
}
