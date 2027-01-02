//! What is going on in a page, kept current from what the inspector and the host tell: its frames, how far each has
//! loaded, and where scripts run in them.

use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use everytest_plugin_sdk::{Events, PluginError, Result, to_json};
use everytest_web::{
    WORLD,
    params::{LoadState, Topic},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::{
    sync::{broadcast, oneshot, watch},
    time::Instant,
};

use crate::{
    host::{DialogKind, Say},
    inspector::{Heard, Inspector},
    network::Traffic,
};

/// What we call the main frame, whose own id changes with the process that shows it.
pub const ROOT: &str = "main";

/// Where scripts run: our isolated world, or the page's own.
#[derive(Clone, Copy)]
pub enum World {
    Injected,
    Page,
}

/// A world of scripts in one document.
#[derive(Debug)]
pub struct Scope {
    pub id: i64,
    /// Its global object, which functions are called on.
    pub global: String,
}

/// One document's place in the page.
#[derive(Debug, Default)]
pub struct Frame {
    pub parent: Option<String>,
    pub name: String,
    pub url: String,
    injected: Option<Scope>,
    main: Option<Scope>,
    /// How many documents went away here.
    pub gone: u64,
    /// What brought the document.
    pub loader: String,
    dom_ready: bool,
    loaded: bool,
    /// What is on its way to bring the next one.
    pub navigating: Option<String>,
}

impl Frame {
    pub fn reached(&self, milestone: LoadState) -> bool {
        match milestone {
            LoadState::Commit => true,
            LoadState::DomContentLoaded => self.dom_ready,
            LoadState::Load | LoadState::NetworkIdle => self.loaded,
        }
    }

    pub fn scope(&self, world: World) -> Option<&Scope> {
        match world {
            World::Injected => self.injected.as_ref(),
            World::Page => self.main.as_ref(),
        }
    }

    fn lose_document(&mut self) {
        (self.injected, self.main) = (None, None);
        self.gone += 1;
    }
}

#[derive(Debug, Default)]
pub struct State {
    pub frames: HashMap<String, Frame>,
    pub is_closed: bool,
    /// How often the page went somewhere, be it within its document.
    pub moves: u64,
    /// Requests that have no answer yet, and since when there are none.
    pub requests: BTreeSet<String>,
    pub quiet_since: Option<Instant>,
}

impl State {
    pub fn main(&self) -> &Frame {
        &self.frames[ROOT]
    }

    fn describe_frame(&self, id: &str) -> (&'static str, Value) {
        let frame = &self.frames[id];
        if id == ROOT {
            return ("url", json!({ "url": frame.url }));
        }
        let parent = frame.parent.as_ref().filter(|parent| *parent != ROOT);
        ("frame", json!({ "frame": id, "parent": parent, "name": frame.name, "url": frame.url }))
    }

    /// Takes a frame and the ones inside it away, innermost last.
    fn remove(&mut self, id: &str) -> Vec<String> {
        let mut removed = Vec::new();
        if id != ROOT && self.frames.remove(id).is_some() {
            removed.push(id.to_owned());
        }
        for child in self.children(id) {
            removed.extend(self.remove(&child));
        }
        removed
    }

    fn children(&self, id: &str) -> Vec<String> {
        let inside = |(_, frame): &(&String, &Frame)| frame.parent.as_deref() == Some(id);
        self.frames.iter().filter(inside).map(|(id, _)| id.clone()).collect()
    }
}

/// Tells the engine what happens in a page that a test owns, in the order in which it happened.
#[derive(Default)]
struct Reporter {
    out: Option<(Events, u64)>,
    /// What waits for somebody to listen.
    line: VecDeque<(String, Value)>,
}

impl Reporter {
    fn flush(&mut self) {
        let Some((events, page)) = &self.out else { return };
        for (event, mut data) in self.line.drain(..) {
            if data.is_object() {
                data["page"] = (*page).into();
            }
            if let Ok(data) = to_json(&data) {
                events.emit(&event, data);
            }
        }
    }
}

/// A frame as the inspector tells of it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    id: String,
    parent_id: Option<String>,
    loader_id: String,
    #[serde(default)]
    name: String,
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tree {
    frame: Shown,
    #[serde(default)]
    child_frames: Vec<Tree>,
}

/// The part of a page that its events and its actions both use.
pub struct Tab {
    pub inspector: OnceLock<Arc<Inspector>>,
    pub state: watch::Sender<State>,
    /// What the test wants to hear about.
    pub topics: Mutex<BTreeSet<Topic>>,
    /// Elements that events told about, which the engine knows by their place here.
    pub nodes: Mutex<Vec<String>>,
    pub traffic: Mutex<Traffic>,
    /// Whether requests are told of before they go out.
    pub intercepts: AtomicBool,
    /// Why documents did not come.
    pub failures: broadcast::Sender<String>,
    /// The host lets a frame go somewhere, and we have not seen it ask for that yet.
    pub is_deciding: AtomicBool,
    /// Who made the page ask for files.
    chooser: Mutex<Option<oneshot::Sender<()>>>,
    /// What the inspector calls the main frame right now.
    root: Mutex<String>,
    reporter: Mutex<Reporter>,
}

impl Tab {
    /// Joins the page that the host at `place` shows at `path`.
    pub async fn open(place: &str, path: &str) -> Result<Arc<Self>> {
        let state = State { frames: HashMap::from([(ROOT.to_owned(), Frame::default())]), ..State::default() };
        let tab = Arc::new(Self {
            inspector: OnceLock::new(),
            state: watch::Sender::new(state),
            topics: Mutex::default(),
            nodes: Mutex::default(),
            traffic: Mutex::default(),
            intercepts: AtomicBool::default(),
            failures: broadcast::Sender::new(8),
            is_deciding: AtomicBool::default(),
            chooser: Mutex::default(),
            root: Mutex::default(),
            reporter: Mutex::default(),
        });
        let listening = Arc::downgrade(&tab);
        let inspector = Inspector::open(
            place,
            path,
            Box::new(move |heard| {
                if let Some(tab) = listening.upgrade() {
                    tab.hear(heard);
                }
            }),
        )
        .await?;
        let _ = tab.inspector.set(Arc::clone(&inspector));
        for method in ["Page.enable", "DOM.enable", "Network.enable", "Console.enable"] {
            drop(inspector.keep(method, json!({}), |_| true));
        }
        tab.learn_frames(Some(&inspector.request::<Learnt>("Page.getResourceTree", json!({})).await?.frame_tree), None);
        // Only now, as the worlds of a frame are of use once the frame is known.
        inspector.keep("Runtime.enable", json!({}), |_| true).await?;
        Ok(tab)
    }

    pub fn inspector(&self) -> Result<&Arc<Inspector>> {
        self.inspector.get().ok_or_else(|| PluginError::closed("the page is closed"))
    }

    /// Reports what happens from here on.
    pub fn report_to(&self, events: Events, page: u64) {
        let mut reporter = self.reporter.lock().unwrap();
        // The engine knows a page as it is when it gets it.
        reporter.line.clear();
        reporter.out = Some((events, page));
    }

    pub fn wants(&self, topic: Topic) -> bool {
        self.topics.lock().unwrap().contains(&topic)
    }

    pub fn report(&self, event: &str, data: Value) {
        let mut reporter = self.reporter.lock().unwrap();
        reporter.line.push_back((event.to_owned(), data));
        reporter.flush();
    }

    /// Ours for a frame that the inspector calls `id`.
    pub fn ours(&self, id: &str) -> String {
        if *self.root.lock().unwrap() == id { ROOT.to_owned() } else { id.to_owned() }
    }

    /// The id of a frame as the engine knows it, to which the main one has none.
    pub fn frame_id(frame: &str) -> Option<&str> {
        (frame != ROOT).then_some(frame)
    }

    /// The frames in `parent`, in the order in which its `window` has them.
    pub async fn children(&self, parent: &str) -> Result<Vec<String>> {
        fn find<'a>(tab: &Tab, tree: &'a Tree, parent: &str) -> Option<&'a Tree> {
            if tab.ours(&tree.frame.id) == parent {
                return Some(tree);
            }
            tree.child_frames.iter().find_map(|tree| find(tab, tree, parent))
        }
        let Learnt { frame_tree } = self.inspector()?.request("Page.getResourceTree", json!({})).await?;
        let found =
            find(self, &frame_tree, parent).map(|tree| tree.child_frames.iter().map(|child| child.frame.id.clone()).collect());
        Ok(found.unwrap_or_default())
    }

    /// The page is gone.
    pub fn end(&self) {
        let mut was_closed = false;
        self.state.send_modify(|state| was_closed = std::mem::replace(&mut state.is_closed, true));
        if !was_closed {
            self.report("page_gone", json!({ "data": null }));
        }
    }

    /// Hears when the page asks for files, which the test then does not.
    pub fn expect_chooser(&self) -> oneshot::Receiver<()> {
        let (tell, asked) = oneshot::channel();
        *self.chooser.lock().unwrap() = Some(tell);
        asked
    }

    /// Takes in what the host tells of the page.
    pub fn notice(self: &Arc<Self>, news: Say) {
        match news {
            Say::Closed { .. } => self.end(),
            Say::Deciding { .. } => self.is_deciding.store(true, Ordering::Relaxed),
            // Nobody may be waiting for a document.
            Say::LoadFailed { why, .. } => drop(self.failures.send(why)),
            Say::Called { message, .. } => self.notice_call(&message),
            Say::WantsFiles { takes_many, .. } => {
                if let Some(asker) = self.chooser.lock().unwrap().take() {
                    let _ = asker.send(());
                } else if self.wants(Topic::FileChooser) {
                    let tab = Arc::clone(self);
                    tokio::spawn(async move { tab.tell_chooser(takes_many).await });
                }
            }
            Say::Dialog { kind, message, text, .. } => {
                let kind = match kind {
                    DialogKind::Alert => "alert",
                    DialogKind::Confirm => "confirm",
                    DialogKind::Prompt => "prompt",
                    DialogKind::BeforeUnload => "beforeunload",
                };
                self.report("dialog", json!({ "data": { "type": kind, "message": message, "defaultPrompt": text } }));
            }
            Say::Download { download, url, name, .. } => {
                self.report("download", json!({ "data": { "id": download.to_string(), "url": url, "name": name } }));
            }
            Say::DownloadOver { download, is_whole, .. } => {
                self.report("download_over", json!({ "id": download.to_string(), "completed": is_whole }));
            }
            _ => {}
        }
    }

    /// Tells the test which element asks for files. WebKit does not say, but it is the one that was clicked last.
    async fn tell_chooser(&self, takes_many: bool) {
        const ASKS: &str = "function () {
            const asks = this.__everytest_asks;
            delete this.__everytest_asks;
            return asks;
        }";
        let places: Vec<(String, String)> = {
            let state = self.state.borrow();
            let global = |(id, frame): (&String, &Frame)| Some((id.clone(), frame.scope(World::Injected)?.global.clone()));
            state.frames.iter().filter_map(global).collect()
        };
        let Ok(inspector) = self.inspector() else { return };
        for (frame, global) in places {
            let asked = json!({ "objectId": global, "functionDeclaration": ASKS });
            let Ok(answer) = inspector.request::<Value>("Runtime.callFunctionOn", asked).await else { continue };
            let Some(element) = answer["result"]["objectId"].as_str() else { continue };
            let node = {
                let mut nodes = self.nodes.lock().unwrap();
                nodes.push(element.to_owned());
                nodes.len() - 1
            };
            let mode = if takes_many { "selectMultiple" } else { "selectSingle" };
            let data = json!({ "backendNodeId": node, "frameId": frame, "mode": mode });
            return self.report("file_chooser", json!({ "data": data }));
        }
    }

    /// What a page wrote into its console, and errors that no script caught.
    fn notice_entry(&self, entry: &Value) {
        let text = entry["text"].as_str().unwrap_or_default();
        let level = entry["level"].as_str().unwrap_or_default();
        let trace = &entry["stackTrace"];
        let frames = if trace.is_array() { trace } else { &trace["callFrames"] };
        match entry["source"].as_str() {
            Some("javascript") if level == "error" => {
                self.report("page_error", text.into());
                if self.wants(Topic::Console) {
                    let lines = frames.as_array().into_iter().flatten().map(describe_call).collect::<String>();
                    let details = json!({ "text": "Uncaught", "exception": { "description": format!("{text}{lines}") } });
                    self.report("exception", json!({ "data": { "exceptionDetails": details, "frame": null } }));
                }
            }
            Some("console-api") => {
                if level == "error" {
                    self.report("page_error", text.into());
                }
                if self.wants(Topic::Console) {
                    let kind = entry["type"].as_str().filter(|kind| *kind != "log").unwrap_or(level);
                    let text = [json!({ "type": "string", "value": text })];
                    let args = entry["parameters"].as_array().map_or(&text[..], Vec::as_slice);
                    let data = json!({ "type": kind, "args": args, "stackTrace": { "callFrames": frames }, "frame": null });
                    self.report("console", json!({ "data": data }));
                }
            }
            _ => {}
        }
    }

    /// What a script of ours in the page tells.
    fn notice_call(&self, message: &str) {
        #[derive(Deserialize)]
        struct Told {
            frame: String,
            url: Option<String>,
            call: Option<String>,
        }
        let Ok(Told { frame, url, call }) = serde_json::from_str(message) else { return };
        if let Some(url) = url {
            self.move_within(&frame, &url);
        }
        if let Some(call) = call {
            let frame = self.ours(&frame);
            let data = json!({ "context": frame, "frame": Self::frame_id(&frame), "payload": call });
            self.report("call", json!({ "data": data }));
        }
    }

    fn hear(self: &Arc<Self>, heard: Heard<'_>) {
        match heard {
            Heard::Closed => self.end(),
            Heard::Moved => {
                self.change(|state, news| {
                    news.extend(state.remove(ROOT).into_iter().map(gone));
                    let Some(main) = state.frames.get_mut(ROOT) else { return false };
                    main.lose_document();
                    true
                });
            }
            Heard::Event { target, is_early, method, params } => {
                let Ok(params) = serde_json::from_str::<Value>(params.get()) else { return };
                if method == "Runtime.executionContextCreated" {
                    return self.meet_world(target, &params["context"]);
                }
                if method.starts_with("Network.") {
                    return self.notice_request(target, is_early, method, &params);
                }
                if method == "Console.messageAdded" {
                    return self.notice_entry(&params["message"]);
                }
                self.change(|state, news| self.apply(state, method, &params, news).is_some());
            }
        }
    }

    /// Changes the state, and reports the news before anyone who waits on it can answer, so replies never overtake them.
    pub fn change(&self, change: impl FnOnce(&mut State, &mut Vec<(&'static str, Value)>) -> bool) {
        self.state.send_if_modified(|state| {
            let mut news = Vec::new();
            let is_changed = change(state, &mut news);
            for (event, data) in news {
                self.report(event, data);
            }
            is_changed
        });
    }

    /// Applies one event; `None` when nothing we follow changed. What the test should hear goes into `news`.
    fn apply(&self, state: &mut State, method: &str, params: &Value, news: &mut Vec<(&'static str, Value)>) -> Option<()> {
        match method {
            "Page.frameNavigated" => {
                let shown = Shown::deserialize(&params["frame"]).ok()?;
                let id = self.learn(state, &shown);
                news.extend(state.children(&id).iter().flat_map(|child| state.remove(child)).map(gone).collect::<Vec<_>>());
                let frame = state.frames.get_mut(&id)?;
                frame.lose_document();
                (frame.dom_ready, frame.loaded) = (false, false);
                frame.navigating.take_if(|loader| *loader == shown.loader_id);
                frame.loader = shown.loader_id;
                state.moves += u64::from(id == ROOT);
                news.push(state.describe_frame(&id));
            }
            "Page.frameDetached" => news.extend(state.remove(&self.ours(params["frameId"].as_str()?)).into_iter().map(gone)),
            // These are of the main frame alone.
            "Page.domContentEventFired" | "Page.loadEventFired" => {
                let is_loaded = method == "Page.loadEventFired";
                let main = state.frames.get_mut(ROOT)?;
                main.dom_ready = true;
                main.loaded |= is_loaded;
                if self.wants(Topic::Lifecycle) {
                    news.push((if is_loaded { "load" } else { "domcontentloaded" }, json!({ "data": null })));
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// Takes in what a frame is called and where it is. Answers our id of it.
    fn learn(&self, state: &mut State, shown: &Shown) -> String {
        if shown.parent_id.is_none() {
            shown.id.clone_into(&mut self.root.lock().unwrap());
        }
        let id = self.ours(&shown.id);
        let frame = state.frames.entry(id.clone()).or_insert_with(|| Frame { dom_ready: true, loaded: true, ..Frame::default() });
        frame.parent = shown.parent_id.as_ref().map(|parent| self.ours(parent));
        frame.name.clone_from(&shown.name);
        frame.url.clone_from(&shown.url);
        id
    }

    /// Takes in the frames that nobody told of, as they have no document but the empty one. `wanted` is one of them, if there is one.
    fn learn_frames(&self, tree: Option<&Tree>, wanted: Option<&str>) {
        let Some(tree) = tree else { return };
        self.change(|state, news| {
            let mut left = vec![tree];
            while let Some(tree) = left.pop() {
                left.extend(&tree.child_frames);
                let is_new = !state.frames.contains_key(&self.ours(&tree.frame.id));
                if is_new || wanted.is_none() {
                    let id = self.learn(state, &tree.frame);
                    let Some(frame) = state.frames.get_mut(&id) else { continue };
                    frame.loader.clone_from(&tree.frame.loader_id);
                    (frame.dom_ready, frame.loaded) = (true, true);
                    news.push(state.describe_frame(&id));
                }
            }
            true
        });
    }

    /// Takes in where scripts of a document run, once we have what to call them on.
    fn meet_world(self: &Arc<Self>, target: &str, context: &Value) {
        let (Some(id), Some(frame)) = (context["id"].as_i64(), context["frameId"].as_str()) else { return };
        let world = match (context["type"].as_str(), context["name"].as_str()) {
            (Some("normal"), _) => World::Page,
            (_, Some(WORLD)) => World::Injected,
            _ => return,
        };
        let Ok(inspector) = self.inspector() else { return };
        // Ours know which frame they are in, as nobody else says what an `<iframe>` shows.
        let expression = match world {
            World::Page => "globalThis".to_owned(),
            World::Injected => {
                format!("globalThis.__everytest_frame = {}; globalThis.__everytest_met?.(); globalThis", json!(frame))
            }
        };
        let asked = inspector.send_to(target, "Runtime.evaluate", json!({ "expression": expression, "contextId": id }));
        let (tab, frame) = (Arc::clone(self), frame.to_owned());
        tokio::spawn(async move {
            #[derive(Deserialize)]
            struct Answer {
                result: Value,
            }
            let Ok(answer) = asked.await else { return };
            let Ok(Answer { result }) = serde_json::from_str(answer.get()) else { return };
            let Some(global) = result["objectId"].as_str() else { return };
            if !tab.state.borrow().frames.contains_key(&tab.ours(&frame)) {
                let Ok(inspector) = tab.inspector() else { return };
                let learnt = inspector.request::<Learnt>("Page.getResourceTree", json!({})).await.ok();
                tab.learn_frames(learnt.as_ref().map(|learnt| &learnt.frame_tree), Some(&frame));
            }
            tab.state.send_if_modified(|state| {
                let Some(frame) = state.frames.get_mut(&tab.ours(&frame)) else { return false };
                let place = match world {
                    World::Page => &mut frame.main,
                    World::Injected => &mut frame.injected,
                };
                // Newer ones have higher numbers, and their answers may come first.
                if place.as_ref().is_some_and(|scope| scope.id > id) {
                    return false;
                }
                *place = Some(Scope { id, global: global.to_owned() });
                true
            });
        });
    }

    /// Applies what a script of ours in `frame` told of an address that changed without a new document.
    pub fn move_within(&self, frame: &str, url: &str) {
        let id = self.ours(frame);
        self.change(|state, news| {
            let Some(frame) = state.frames.get_mut(&id) else { return false };
            state.moves += u64::from(id == ROOT);
            if frame.url != url {
                url.clone_into(&mut frame.url);
                let (name, mut data) = state.describe_frame(&id);
                data["within"] = true.into();
                news.push((name, data));
            }
            true
        });
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Learnt {
    frame_tree: Tree,
}

/// A line of a stack, as pages elsewhere show it.
fn describe_call(call: &Value) -> String {
    let number = |name: &str| call[name].as_u64().unwrap_or_default();
    let place = format!("{}:{}:{}", call["url"].as_str().unwrap_or_default(), number("lineNumber"), number("columnNumber"));
    match call["functionName"].as_str().filter(|name| !name.is_empty()) {
        Some(name) => format!("\n    at {name} ({place})"),
        None => format!("\n    at {place}"),
    }
}

fn gone(id: String) -> (&'static str, Value) {
    ("frame_gone", json!({ "frame": id }))
}
