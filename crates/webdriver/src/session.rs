//! One session: the commands of WebDriver that every platform has.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use everytest_protocol::{Method, SessionId, to_json};
use serde_json::{Map, Value, json};
use tokio::time::sleep;

use crate::{
    android::{self, Seen},
    failure::{Failure, Kind, Result},
    plugin::Plugin,
    pointers::{self, Gesture},
    tree::Node,
};

/// The name under which WebDriver tells and takes elements.
pub const ELEMENT: &str = "element-6066-11e4-a52e-4f735466cecf";

/// An app that has been quiet for this long is done with what it was asked for. It is what Appium waits for as well.
const QUIET_FOR: u64 = 500;
/// Some changes come without an event.
const LOOKS_EVERY: Duration = Duration::from_millis(250);
/// What has not moved for this long can be hit.
const STILL_FOR: Duration = Duration::from_millis(20);
const REFUSED_FOR: Duration = Duration::from_secs(10);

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

/// What was last done to the app, and what was there before.
enum Done {
    /// It has been quiet since.
    Nothing,
    /// This stays on the same screen.
    Typed,
    Touched(HashSet<String>),
}

pub struct Session {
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
    done: Done,
}

pub fn text<'v>(value: &'v Value, name: &str) -> Result<&'v str> {
    value[name].as_str().ok_or_else(|| Failure::argument(format!("`{name}` has to be a text")))
}

/// What a client may send as a list or as a text.
fn typed(body: &Value) -> Result<String> {
    if let Some(text) = body["text"].as_str() {
        return Ok(text.to_owned());
    }
    let parts = body["value"].as_array().ok_or_else(|| Failure::argument("there is no `text` to type"))?;
    Ok(parts.iter().map(|part| part.as_str().map_or_else(|| part.to_string(), ToOwned::to_owned)).collect())
}

impl Session {
    pub fn new(plugin: Arc<Plugin>, phone: SessionId, allows_shell: bool) -> Self {
        Self {
            plugin,
            phone,
            allows_shell,
            capabilities: Value::Null,
            settings: Map::new(),
            package: None,
            activity: None,
            implicit: Duration::ZERO,
            elements: HashMap::new(),
            done: Done::Nothing,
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

    pub async fn close(&self) -> Result<()> {
        self.plugin.request(Method::Close, Some(self.phone), None, None).await?;
        Ok(())
    }

    pub async fn look(&self) -> Result<Seen> {
        Ok(Seen::new(&self.ask(json!({ "do": "look", "all": true })).await?, &self.settings))
    }

    /// Notes that something was just done which may change everything on the screen.
    pub fn touched(&mut self, before: &Seen) {
        self.done = Done::Touched(before.whole.nodes.iter().map(|node| node.key.clone()).collect());
    }

    /// Notes that everything on the screen came after what was done.
    pub fn is_fresh(&mut self) {
        self.done = Done::Touched(HashSet::new());
    }

    /// The same, for what does not know what was there.
    pub async fn is_about_to_touch(&mut self) -> Result<()> {
        let seen = self.look().await?;
        self.touched(&seen);
        Ok(())
    }

    /// Waits for the app to be quiet, as long as Appium does at most.
    pub async fn settle(&mut self) -> Result<()> {
        let limit = self.settings.get("waitForIdleTimeout").and_then(Value::as_u64).unwrap_or(10_000);
        if limit > 0 {
            self.ask(json!({ "do": "idle", "quiet": QUIET_FOR, "limit": limit })).await?;
        }
        self.done = Done::Nothing;
        Ok(())
    }

    /// What is there once the last touch has had its effect.
    pub async fn settled(&mut self) -> Result<Seen> {
        if !matches!(self.done, Done::Nothing) {
            self.settle().await?;
        }
        self.look().await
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
        if is_one && how.using == "-android uiautomator" {
            self.scroll_for(&how.value).await?;
        }
        let end = Instant::now() + self.implicit;
        let mut is_quiet = false;
        loop {
            let seen = if is_one { self.look().await? } else { self.settled().await? };
            let (seen, around) = match parent {
                Some(parent) => self.resolve(parent, seen).await.map(|(seen, node)| (seen, Some(node)))?,
                None => (seen, None),
            };
            let found = seen.find(&how.using, &how.value, around, self)?;
            let is_new = match (&self.done, found.first()) {
                (Done::Touched(before), Some(first)) => !before.contains(&seen.whole.nodes[*first].key),
                _ => true,
            };
            if !found.is_empty() && is_new {
                let nodes: Vec<_> = found.iter().map(|node| seen.whole.nodes[*node].clone()).collect();
                if is_one {
                    return Ok(self.remember(&nodes[0], Some(how)));
                }
                return Ok(nodes.iter().map(|node| self.remember(node, None)).collect());
            }
            let changes = seen.changes;
            if !found.is_empty() {
                self.settle().await?;
                continue;
            }
            // It is only missing once nothing is on its way any more.
            if is_quiet && Instant::now() >= end {
                break;
            }
            is_quiet = self.nothing_more(changes).await?;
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

    /// Waits for the next change, and answers true if there was none for as long as Appium waits for one.
    async fn nothing_more(&mut self, changes: u64) -> Result<bool> {
        let limit = self.settings.get("waitForIdleTimeout").and_then(Value::as_u64).unwrap_or(10_000);
        let wait = LOOKS_EVERY.as_millis() as u64;
        self.ask(json!({ "do": "wait", "since": changes, "limit": wait.min(limit.max(1)) })).await?;
        let is_quiet = limit == 0 || self.ask(json!({ "do": "idle", "quiet": QUIET_FOR, "limit": 0 })).await? == true;
        if is_quiet {
            self.done = Done::Nothing;
        }
        Ok(is_quiet)
    }

    /// Where an element is by now. One that is gone is looked for again the way it was found.
    async fn resolve(&mut self, id: &str, mut seen: Seen) -> Result<(Seen, usize)> {
        let known = self.elements.get(id).cloned();
        let known =
            known.ok_or_else(|| Failure::new(Kind::NoSuchElement, format!("there is no element `{id}` in this session")))?;
        if let Some(node) = seen.whole.by_key(&known.key) {
            return Ok((seen, node));
        }
        self.settle().await?;
        seen = self.look().await?;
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
        let node = *seen.find(&how.using, &how.value, around, self)?.first().ok_or_else(gone)?;
        if let Some(known) = self.elements.get_mut(id) {
            known.key.clone_from(&seen.whole.nodes[node].key);
        }
        Ok((seen, node))
    }

    /// An element as it is once the last touch has had its effect.
    pub async fn element(&mut self, id: &str) -> Result<(Seen, usize)> {
        let seen = self.settled().await?;
        self.resolve(id, seen).await
    }

    /// An element that something is done to. What the last touch leads to may be another screen with the same one, so an
    /// element that was there before waits for that.
    pub async fn current(&mut self, id: &str) -> Result<(Seen, usize)> {
        let seen = self.look().await?;
        let (seen, node) = self.resolve(id, seen).await?;
        let was_there = matches!(&self.done, Done::Touched(before) if before.contains(&seen.whole.nodes[node].key));
        if was_there { self.element(id).await } else { Ok((seen, node)) }
    }

    /// Where to put a finger on an element, once it is where it stays.
    pub async fn reach(&mut self, id: &str) -> Result<(Seen, usize)> {
        let (mut seen, mut node) = self.current(id).await?;
        for _ in 0..50 {
            let before = seen.whole.nodes[node].area;
            sleep(STILL_FOR).await;
            seen = self.look().await?;
            (seen, node) = self.resolve(id, seen).await?;
            if seen.whole.nodes[node].area == before {
                break;
            }
        }
        Ok((seen, node))
    }

    /// Plays a gesture as soon as the system lets it, which it may not do while an app starts.
    pub async fn play(&mut self, gesture: &Gesture, before: &Seen) -> Result<()> {
        if gesture.is_empty() {
            return Ok(());
        }
        let end = Instant::now() + REFUSED_FOR;
        while self.ask(json!({ "do": "pointers", "events": gesture.told() })).await? == false {
            if Instant::now() >= end {
                return Err(Failure::unknown("the system refuses the touch"));
            }
            sleep(STILL_FOR).await;
        }
        self.touched(before);
        Ok(())
    }

    pub async fn tap(&mut self, id: &str, times: u32, held: f64) -> Result<()> {
        let (seen, node) = self.reach(id).await?;
        let area = seen.visible(node);
        self.play(&Gesture::tap(area.middle(), times, held), &seen).await
    }

    /// Types with the keys, or puts a text that has none behind what is in the field.
    pub async fn type_keys(&mut self, text: &str) -> Result<()> {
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
                    self.is_about_to_touch().await?;
                    self.ask(json!({ "do": "key", "code": code, "meta": 0 })).await?;
                }
            }
        }
        if matches!(self.done, Done::Nothing) {
            self.done = Done::Typed;
        }
        Ok(())
    }

    /// Notes that a text was put somewhere, which stays on the same screen.
    pub fn wrote(&mut self) {
        if matches!(self.done, Done::Nothing) {
            self.done = Done::Typed;
        }
    }

    async fn actions(&mut self, body: &Value) -> Result<Value> {
        let mut middles = HashMap::new();
        for id in pointers::origins(&body["actions"]) {
            let (seen, node) = self.reach(&id).await?;
            middles.insert(id, seen.visible(node).middle());
        }
        let (gesture, keys) = pointers::read(&body["actions"], &middles)?;
        if !gesture.is_empty() && !keys.is_empty() {
            return Err(Failure::new(Kind::UnsupportedOperation, "keys and pointers in the same actions are not supported yet"));
        }
        // A finger finds what is under it, so that has to be what the test expects.
        let seen = self.settled().await?;
        self.play(&gesture, &seen).await?;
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
            ("POST", ["element", id, "click"]) => self.tap(id, 1, 0.0).await?,
            ("POST", ["element", id, "value"]) => self.write(id, &typed(body)?, false).await?,
            ("POST", ["appium", "element", id, "replace_value"]) => self.write(id, &typed(body)?, true).await?,
            ("POST", ["element", id, "clear"]) => self.write(id, "", true).await?,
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
            ("GET", ["context"]) => return Ok("NATIVE_APP".into()),
            ("POST", ["context"]) => match body["name"].as_str() {
                Some("NATIVE_APP") | None => {}
                Some(other) => {
                    return Err(Failure::new(Kind::UnsupportedOperation, format!("the context `{other}` is not supported yet")));
                }
            },
            ("POST", ["execute", "sync"] | ["execute"]) => {
                let script = text(body, "script")?;
                let arguments = body["args"].get(0).cloned().unwrap_or_else(|| json!({}));
                let name = script.strip_prefix("mobile:").map(str::trim);
                let name = name.ok_or_else(|| {
                    Failure::new(Kind::UnsupportedOperation, "JavaScript only runs in web views, which are not supported yet")
                })?;
                android::check(name, &arguments)?;
                return self.execute(name, &arguments).await;
            }
            _ => return self.device(method, path, body).await,
        }
        Ok(Value::Null)
    }

    pub fn set(&mut self, settings: &Value) -> Result<()> {
        let settings = settings.as_object().ok_or_else(|| Failure::argument("`settings` has to be an object"))?;
        for (name, value) in settings {
            android::setting(name)?;
            self.settings.insert(name.clone(), value.clone());
        }
        Ok(())
    }
}
