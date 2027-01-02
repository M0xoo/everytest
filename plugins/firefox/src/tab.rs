//! What is going on in a page, kept current from the browser's events: its frames, how far each has loaded, and where
//! scripts run in them.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

use everytest_plugin_sdk::{Events, to_json};
use everytest_web::{
    WORLD,
    params::{LoadState, Topic},
};
use serde_json::{Value, json};
use tokio::{sync::watch, time::Instant};

use crate::{
    bidi::Bidi,
    network::{Gate, Traffic},
    remote,
};

/// Where scripts run: our isolated world, or the page's own.
#[derive(Clone, Copy)]
pub enum World {
    Injected,
    Page,
}

/// One document's place in the page.
#[derive(Debug, Default)]
pub struct Frame {
    pub parent: Option<String>,
    pub name: String,
    pub url: String,
    injected: Option<String>,
    main: Option<String>,
    /// How many documents went away here.
    pub gone: u64,
    /// The navigation that brought the document.
    pub loader: String,
    dom_ready: bool,
    loaded: bool,
    /// The navigation that is under way.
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

    /// Whether scripts can run. Of the two worlds of a new page, the browser may only tell about ours, the later one.
    pub fn has(&self, world: World) -> bool {
        self.injected.is_some() || matches!(world, World::Page) && self.main.is_some()
    }
}

#[derive(Debug, Default)]
pub struct State {
    /// The id of the main frame, which is there for as long as the page.
    pub root: String,
    pub frames: HashMap<String, Frame>,
    pub is_closed: bool,
    /// How often the page went somewhere, be it within its document.
    pub moves: u64,
    /// Requests that have no answer yet, and since when there are none.
    pub requests: BTreeSet<String>,
    pub quiet_since: Option<Instant>,
    /// The names of the files that are on their way, by the id of the download.
    pub downloads: HashMap<String, String>,
}

impl State {
    pub fn main(&self) -> &Frame {
        &self.frames[&self.root]
    }

    fn describe_frame(&self, id: &str) -> (&'static str, Value) {
        let frame = &self.frames[id];
        if id == self.root {
            return ("url", json!({ "url": frame.url }));
        }
        let parent = frame.parent.as_ref().filter(|parent| **parent != self.root);
        ("frame", json!({ "frame": id, "parent": parent, "name": frame.name, "url": frame.url }))
    }

    /// Takes a frame and the ones inside it away, innermost last.
    fn remove(&mut self, id: &str) -> Vec<String> {
        let mut removed = Vec::new();
        if id != self.root && self.frames.remove(id).is_some() {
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
    /// What waits because something is still to be asked about the first of it.
    line: VecDeque<(u64, Option<(String, Value)>)>,
    next: u64,
}

impl Reporter {
    fn flush(&mut self) {
        while let Some((_, Some(_))) = self.line.front() {
            let Some((_, Some((event, mut data)))) = self.line.pop_front() else { return };
            if let Some((events, page)) = &self.out {
                if data.is_object() {
                    data["page"] = (*page).into();
                }
                if let Ok(data) = to_json(&data) {
                    events.emit(&event, data);
                }
            }
        }
    }
}

/// The part of a page that its events and its actions both use.
pub struct Tab {
    pub bidi: Arc<Bidi>,
    /// The id of the main frame, which stays the same.
    pub root: String,
    pub state: watch::Sender<State>,
    /// What the test wants to hear about.
    pub topics: Mutex<BTreeSet<Topic>>,
    pub gate: Mutex<Gate>,
    pub traffic: Mutex<Traffic>,
    /// Elements that events told about, which the engine knows by their place here.
    pub nodes: Mutex<Vec<String>>,
    reporter: Mutex<Reporter>,
}

impl Tab {
    pub fn new(bidi: &Arc<Bidi>, context: &str, url: &str) -> Arc<Self> {
        let main = Frame { url: url.to_owned(), dom_ready: true, loaded: true, ..Frame::default() };
        let state = State { root: context.to_owned(), frames: HashMap::from([(context.to_owned(), main)]), ..State::default() };
        Arc::new(Self {
            bidi: Arc::clone(bidi),
            root: context.to_owned(),
            state: watch::Sender::new(state),
            topics: Mutex::default(),
            gate: Mutex::default(),
            traffic: Mutex::default(),
            nodes: Mutex::default(),
            reporter: Mutex::default(),
        })
    }

    /// Reports what happens from here on.
    pub fn report_to(&self, events: Events, page: u64) {
        self.reporter.lock().unwrap().out = Some((events, page));
    }

    pub fn wants(&self, topic: Topic) -> bool {
        self.topics.lock().unwrap().contains(&topic)
    }

    pub fn report(&self, event: &str, data: Value) {
        let mut reporter = self.reporter.lock().unwrap();
        reporter.line.push_back((0, Some((event.to_owned(), data))));
        reporter.flush();
    }

    /// Reports what `asks` finds out. What happens until then is reported after it.
    pub fn report_later(self: &Arc<Self>, event: &'static str, asks: impl Future<Output = Value> + Send + 'static) {
        let number = {
            let mut reporter = self.reporter.lock().unwrap();
            reporter.next += 1;
            let number = reporter.next;
            reporter.line.push_back((number, None));
            number
        };
        let tab = Arc::clone(self);
        tokio::spawn(async move {
            let data = asks.await;
            let mut reporter = tab.reporter.lock().unwrap();
            if let Some(place) = reporter.line.iter_mut().find(|(waiting, _)| *waiting == number) {
                place.1 = Some((event.to_owned(), data));
            }
            reporter.flush();
        });
    }

    /// The id of a frame as the engine knows it, to which the main one has none.
    pub fn frame_id(&self, context: &str) -> Option<String> {
        (context != self.root).then(|| context.to_owned())
    }

    /// The browser is gone.
    pub fn end(&self) {
        let mut was_closed = false;
        self.state.send_modify(|state| was_closed = std::mem::replace(&mut state.is_closed, true));
        if !was_closed {
            self.report("page_gone", json!({ "data": null }));
        }
    }

    pub fn notice(self: &Arc<Self>, context: &str, method: &str, params: &Value) {
        if method.starts_with("network.") {
            return self.notice_request(context, method, params);
        }
        match method {
            "log.entryAdded" => return self.notice_entry(context, params),
            "script.message" if params["channel"] != crate::browser::CHANNEL => {
                let data = json!({ "context": params["source"]["realm"], "frame": self.frame_id(context), "payload": params["data"]["value"] });
                return self.report("call", json!({ "data": data }));
            }
            "browsingContext.userPromptOpened" => {
                if !self.wants(Topic::Dialog) {
                    // Nobody is there to answer, and an open dialog blocks the page.
                    let answer = json!({ "context": params["context"], "accept": false });
                    return drop(self.bidi.send("browsingContext.handleUserPrompt", answer));
                }
                let data =
                    json!({ "type": params["type"], "message": params["message"], "defaultPrompt": params["defaultValue"] });
                return self.report("dialog", json!({ "data": data }));
            }
            "browsingContext.userPromptClosed" if self.wants(Topic::Dialog) => {
                return self.report("dialog_closed", json!({ "data": null }));
            }
            "input.fileDialogOpened" if self.wants(Topic::FileChooser) => {
                let Some(element) = params["element"]["sharedId"].as_str() else { return };
                let node = {
                    let mut nodes = self.nodes.lock().unwrap();
                    nodes.push(element.to_owned());
                    nodes.len() - 1
                };
                let mode = if params["multiple"] == true { "selectMultiple" } else { "selectSingle" };
                let data = json!({ "backendNodeId": node, "frameId": context, "mode": mode });
                return self.report("file_chooser", json!({ "data": data }));
            }
            _ => {}
        }
        self.state.send_if_modified(|state| {
            let mut news = Vec::new();
            let changed = self.apply(state, context, method, params, &mut news).is_some();
            // Reported before anyone waiting on this state can answer, so replies never overtake it.
            for (event, data) in news {
                self.report(event, data);
            }
            changed
        });
    }

    /// Applies one event; `None` when nothing we follow changed. What the test should hear goes into `news`.
    fn apply(
        &self,
        state: &mut State,
        context: &str,
        method: &str,
        params: &Value,
        news: &mut Vec<(&'static str, Value)>,
    ) -> Option<()> {
        let text = |name: &str| params[name].as_str().unwrap_or_default().to_owned();
        let gone = |ids: Vec<String>| ids.into_iter().map(|id| ("frame_gone", json!({ "frame": id })));
        if method == "browsingContext.contextCreated" {
            let parent = params["parent"].as_str().map(str::to_owned);
            let frame = Frame { parent, url: text("url"), dom_ready: true, loaded: true, ..Frame::default() };
            state.frames.insert(context.to_owned(), frame);
            news.push(state.describe_frame(context));
            return Some(());
        }
        let frame = state.frames.get_mut(context)?;
        let mut milestone = |name| {
            if context == self.root && self.wants(Topic::Lifecycle) {
                news.push((name, json!({ "data": null })));
            }
        };
        match method {
            "browsingContext.contextDestroyed" if context == self.root => {
                state.is_closed = true;
                news.push(("page_gone", json!({ "data": null })));
            }
            "browsingContext.contextDestroyed" => news.extend(gone(state.remove(context))),
            "browsingContext.navigationStarted" => frame.navigating = Some(text("navigation")),
            "browsingContext.navigationCommitted" => {
                frame.navigating = frame.navigating.take().filter(|navigation| *navigation != params["navigation"]);
                (frame.loader, frame.url) = (text("navigation"), text("url"));
                (frame.dom_ready, frame.loaded) = (false, false);
                state.moves += u64::from(context == self.root);
                news.push(state.describe_frame(context));
            }
            "browsingContext.navigationFailed" | "browsingContext.navigationAborted" => {
                frame.navigating.take_if(|navigation| *navigation == params["navigation"])?;
            }
            "browsingContext.downloadWillBegin" => {
                let (id, file) = (text("download"), text("suggestedFilename"));
                let name = without_number(&file, |name| state.downloads.values().any(|other| other == name));
                news.push(("download", json!({ "data": { "id": id, "url": params["url"], "name": name } })));
                state.downloads.insert(id, file);
                frame.navigating.take_if(|navigation| *navigation == params["navigation"])?;
            }
            "browsingContext.downloadEnd" => {
                let id = text("download");
                state.downloads.remove(&id);
                // The engine looks for it under its id, beside the folder of the context.
                let kept = params["filepath"]
                    .as_str()
                    .map(Path::new)
                    .and_then(|file| fs::rename(file, file.parent()?.with_file_name(&id)).ok())
                    .is_some();
                news.push(("download_over", json!({ "id": id, "completed": kept })));
                return None;
            }
            "browsingContext.fragmentNavigated" | "browsingContext.historyUpdated" => {
                frame.navigating.take_if(|navigation| *navigation == params["navigation"]);
                state.moves += u64::from(context == self.root);
                let url = text("url");
                if frame.url != url {
                    frame.url = url;
                    let (name, mut data) = state.describe_frame(context);
                    data["within"] = true.into();
                    news.push((name, data));
                }
            }
            "browsingContext.domContentLoaded" => {
                frame.dom_ready = true;
                milestone("domcontentloaded");
            }
            "browsingContext.load" => {
                frame.loaded = true;
                milestone("load");
            }
            "script.message" => {
                let name = params["data"]["value"].as_str()?;
                if frame.name == name {
                    return None;
                }
                name.clone_into(&mut frame.name);
                if frame.navigating.is_none() {
                    news.push(state.describe_frame(context));
                }
            }
            "script.realmCreated" => {
                let realm = Some(text("realm"));
                match params["sandbox"].as_str() {
                    None | Some("") => frame.main = realm,
                    Some(WORLD) => frame.injected = realm,
                    Some(_) => return None,
                }
            }
            "script.realmDestroyed" => {
                let is_it = |realm: &mut String| *realm == params["realm"];
                frame.injected.take_if(is_it).or_else(|| frame.main.take_if(is_it))?;
                frame.gone += u64::from(frame.injected.is_none() && frame.main.is_none());
            }
            _ => return None,
        }
        Some(())
    }

    /// What a page wrote into its console, and errors that no script caught.
    fn notice_entry(self: &Arc<Self>, context: &str, entry: &Value) {
        let place = self.frame_id(context);
        let text = entry["text"].as_str().unwrap_or_default();
        let frames = &entry["stackTrace"]["callFrames"];
        if entry["type"] == "javascript" {
            if entry["level"] != "error" {
                return;
            }
            let text = text.strip_prefix("uncaught exception: ").unwrap_or(text);
            self.report("page_error", text.into());
            if self.wants(Topic::Console) {
                let lines = frames.as_array().into_iter().flatten().map(remote::describe_call).collect::<String>();
                let exception = json!({ "description": format!("{text}{lines}") });
                let details = json!({ "text": "Uncaught", "exception": exception });
                self.report("exception", json!({ "data": { "exceptionDetails": details, "frame": place } }));
            }
            return;
        }
        let kind = entry["method"].as_str().unwrap_or_default();
        if kind == "error" {
            self.report("page_error", text.into());
        }
        if self.wants(Topic::Console) {
            let args: Vec<_> = entry["args"].as_array().into_iter().flatten().map(remote::describe).collect();
            // As pages elsewhere call it.
            let kind = if kind == "warn" { "warning" } else { kind };
            let data = json!({ "type": kind, "args": args, "stackTrace": { "callFrames": frames }, "frame": place });
            self.report("console", json!({ "data": data }));
        }
    }

    /// The headers that a list of them makes, by name. Those that come more than once are told in one.
    pub fn headers(list: &Value) -> BTreeMap<String, String> {
        let mut headers: BTreeMap<String, String> = BTreeMap::new();
        for header in list.as_array().into_iter().flatten() {
            let name = header["name"].as_str().unwrap_or_default().to_lowercase();
            let value = remote::text(&header["value"]);
            match headers.get_mut(&name) {
                Some(known) => {
                    let between = if name == "set-cookie" { "\n" } else { ", " };
                    known.push_str(between);
                    known.push_str(&value);
                }
                None => drop(headers.insert(name, value)),
            }
        }
        headers
    }
}

/// The name that a file has without the number that Firefox adds while another one `is_taken`.
fn without_number(file: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let plain = file.rsplit_once('(').and_then(|(start, rest)| {
        let (number, end) = rest.split_once(')')?;
        number.parse::<u32>().ok().map(|_| format!("{start}{end}"))
    });
    plain.filter(|plain| is_taken(plain)).unwrap_or_else(|| file.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_numbers_from_names() {
        let name = |file| without_number(file, |name| ["a.txt", "b (1).tar.gz"].contains(&name));
        assert_eq!(name("a(1).txt"), "a.txt");
        assert_eq!(name("b (1)(12).tar.gz"), "b (1).tar.gz");
        assert_eq!(name("c(1).txt"), "c(1).txt");
        assert_eq!(name("a(b).txt"), "a(b).txt");
    }
}
