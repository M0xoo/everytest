//! What is going on in a browser tab, kept current from the browser's events: its frames, how far each has
//! loaded, and which of the browser's processes shows it.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use everytest_plugin_sdk::{Events, Json, Result, to_json};
use everytest_web::{
    BINDING, INJECTED, WORLD,
    params::{LoadState, Topic},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    sync::watch,
    time::{Duration, Instant, sleep, sleep_until},
};

use crate::{
    cdp::{Cdp, Event, Heard, LET_GO, Line, Pending},
    film::Film,
    network::{Gate, refuse, translate},
    order::Order,
    trace::{self, Trace},
};

/// The fonts that Chrome itself starts with. Without a window it knows none of them, and texts get other widths.
static FONTS: LazyLock<Value> = LazyLock::new(|| {
    let all: Value = serde_json::from_str(include_str!("fonts.json")).unwrap_or_default();
    all[std::env::consts::OS].clone()
});
/// Asks for the next picture.
pub const ACKNOWLEDGE: &str = "Page.screencastFrameAck";
/// What the browser calls a target that is one of a page.
const WORKER: &str = "worker";
pub const NO_SCRIPTS: &str = "Emulation.setScriptExecutionDisabled";
/// How long a document has to be without requests until its network counts as quiet, as in Playwright.
const QUIET: Duration = Duration::from_millis(500);
/// Our own event, for when it is certain that a frame did not move back to its parent's process.
const FRAME_GONE: &str = "everytest.frameGone";

/// Where scripts run: our isolated world, or the page's own.
#[derive(Clone, Copy)]
pub enum World {
    Injected,
    Page,
}

/// A document as the browser describes it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Document {
    id: String,
    parent_id: Option<String>,
    loader_id: String,
    #[serde(default)]
    name: String,
    url: String,
    #[serde(default)]
    url_fragment: String,
    security_origin: String,
    /// The browser shows an error instead of this.
    unreachable_url: Option<String>,
}

/// What a tab or a frame is about to show instead of its document.
#[derive(Debug)]
struct Heading {
    loader: String,
    since: Instant,
    error: Option<String>,
}

/// One document's place in the tab.
#[derive(Debug, Default)]
pub struct Frame {
    /// The connection to the process that shows it.
    pub session: String,
    pub parent: Option<String>,
    pub name: String,
    pub url: String,
    injected: Option<i64>,
    main: Option<i64>,
    /// The document the milestones below belong to.
    pub loader: String,
    dom_ready: bool,
    loaded: bool,
    idle: bool,
    traffic: Traffic,
    pub navigating: bool,
    heading: Option<Heading>,
    /// The address that did not load, if the browser shows an error instead.
    unloaded: Option<String>,
}

/// What a document has asked the network for.
#[derive(Debug)]
struct Traffic {
    /// Requests without an end so far.
    open: HashSet<String>,
    /// Those of them that ask for a script.
    scripts: HashSet<String>,
    /// Since when there are none. Unknown for a document that was there before us.
    quiet_since: Option<Instant>,
    is_quiet: bool,
    /// Nobody followed its requests from the start, so only the browser can tell when they are over.
    is_unseen: bool,
}

impl Default for Traffic {
    fn default() -> Self {
        Self {
            open: HashSet::new(),
            scripts: HashSet::new(),
            quiet_since: Some(Instant::now()),
            is_quiet: false,
            is_unseen: false,
        }
    }
}

impl Traffic {
    fn start(&mut self, request: String, is_script: bool) {
        if is_script {
            self.scripts.insert(request.clone());
        }
        self.open.insert(request);
        if !self.is_unseen {
            (self.quiet_since, self.is_quiet) = (None, false);
        }
    }

    /// Whether this was the last one, or the last script.
    fn end(&mut self, request: &str) -> bool {
        let is_last = self.open.remove(request) && self.open.is_empty();
        if is_last {
            self.quiet_since = Some(Instant::now());
        }
        let is_last_script = self.scripts.remove(request) && self.scripts.is_empty();
        is_last || is_last_script
    }

    /// Another document takes over, whose own request is `loader`.
    fn restart(&mut self, loader: &str, is_followed: bool) {
        self.open.retain(|request| request == loader);
        self.scripts.clear();
        self.quiet_since = self.open.is_empty().then(Instant::now);
        self.is_quiet = false;
        self.is_unseen = !is_followed;
    }

    fn quiet_at(&self) -> Option<Instant> {
        self.quiet_since.filter(|_| !self.is_quiet && !self.is_unseen).map(|since| since + QUIET)
    }
}

impl Frame {
    fn show(&mut self, document: Document) {
        self.parent = self.parent.take().or(document.parent_id);
        self.name = document.name;
        self.url = document.url + &document.url_fragment;
        self.navigating = false;
        self.unloaded = document.unreachable_url;
    }

    /// The address that did not load, why, and how many milliseconds ago it was asked for.
    pub fn unloaded(&self) -> Option<Value> {
        let (url, heading) = (self.unloaded.as_ref()?, self.heading.as_ref()?);
        Some(json!({ "url": url, "error": heading.error, "asked": heading.since.elapsed().as_secs_f64() * 1000.0 }))
    }

    pub fn waits_for_scripts(&self) -> bool {
        !self.traffic.scripts.is_empty()
    }

    pub fn reached(&self, milestone: LoadState) -> bool {
        match milestone {
            LoadState::Commit => true,
            LoadState::DomContentLoaded => self.dom_ready,
            LoadState::Load => self.loaded,
            LoadState::NetworkIdle => self.idle,
        }
    }

    pub fn context(&self, world: World) -> Option<i64> {
        match world {
            World::Injected => self.injected,
            World::Page => self.main,
        }
    }

    /// Stops using a script context that is gone.
    pub fn forget(&mut self, context: i64) -> bool {
        let before = (self.injected, self.main);
        self.injected = self.injected.filter(|current| *current != context);
        self.main = self.main.filter(|current| *current != context);
        before != (self.injected, self.main)
    }
}

#[derive(Debug, Default)]
pub struct State {
    /// The id of the main frame, which is there for as long as the tab.
    pub root: String,
    pub frames: HashMap<String, Frame>,
    /// The workers of its documents. They run scripts like a frame does.
    workers: HashMap<String, Frame>,
    /// It is a service worker instead of a tab.
    pub is_service: bool,
    pub closed: bool,
    pub crashed: bool,
    /// Its requests are followed. That costs messages for each of them.
    is_followed: bool,
    /// Every origin loaded so far, in any frame of our process.
    pub origins: BTreeSet<String>,
    /// Another process has shown a part of the tab.
    pub had_foreign_frames: bool,
    /// What the browser handed over when a drag and drop started.
    pub drag: Option<Json>,
    /// Where the dialog that is open came from.
    pub dialog: Option<String>,
}

impl State {
    fn new(root: &str, session: &str) -> Self {
        let main = Frame { session: session.to_owned(), url: "about:blank".to_owned(), ..Frame::default() };
        Self { root: root.to_owned(), frames: HashMap::from([(root.to_owned(), main)]), ..Self::default() }
    }

    /// The frame or the worker with this id.
    pub fn place(&self, id: &str) -> Option<&Frame> {
        self.frames.get(id).or_else(|| self.workers.get(id))
    }

    pub fn place_mut(&mut self, id: &str) -> Option<&mut Frame> {
        self.frames.get_mut(id).or_else(|| self.workers.get_mut(id))
    }

    /// Whether `id` is a frame, which can show something.
    pub fn has_document(&self, id: &str) -> bool {
        !self.is_service && self.frames.contains_key(id)
    }

    /// The frame that makes a request: the one with this id, or else the outermost one that `session` or the owner of
    /// its worker shows.
    fn frame_of(&self, session: &str, id: Option<&str>) -> Option<String> {
        if let Some((id, _)) = id.and_then(|id| self.frames.get_key_value(id)) {
            return Some(id.clone());
        }
        if let Some(worker) = self.workers.values().find(|worker| worker.session == session) {
            return worker.parent.clone();
        }
        let is_here = |id: &str| self.frames.get(id).is_some_and(|frame| frame.session == session);
        let is_outermost = |frame: &Frame| frame.session == session && !frame.parent.as_deref().is_some_and(is_here);
        self.frames.iter().find(|(_, frame)| is_outermost(frame)).map(|(id, _)| id.clone())
    }

    /// The frame or the worker that has a script context.
    fn place_of(&self, session: &str, context: i64) -> Option<&String> {
        let is_there = |(_, frame): &(&String, &Frame)| frame.session == session && frame.main == Some(context);
        self.frames.iter().chain(&self.workers).find(is_there).map(|(id, _)| id)
    }

    pub fn main_mut(&mut self) -> &mut Frame {
        self.frames.entry(self.root.clone()).or_default()
    }

    /// What there is to know about the tab for somebody who has not followed it.
    pub fn describe(&self) -> Value {
        let inner = self.frames.iter().filter(|(id, _)| **id != self.root);
        let inner = inner.map(|(id, frame)| self.describe_frame(id, frame)).collect::<Vec<_>>();
        json!({ "url": self.main().url, "is_service": self.is_service, "frames": inner })
    }

    fn describe_frame(&self, id: &str, frame: &Frame) -> Value {
        let parent = frame.parent.as_ref().filter(|parent| **parent != self.root);
        json!({ "frame": id, "parent": parent, "name": frame.name, "url": frame.url })
    }

    pub fn main(&self) -> &Frame {
        &self.frames[&self.root]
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

    /// When the next frame has been without requests for long enough.
    pub fn quiet_at(&self) -> Option<Instant> {
        self.frames.values().filter_map(|frame| frame.traffic.quiet_at()).min()
    }

    /// Notes which frames have been without requests for long enough by now, in the order in which that happened.
    pub fn pass_time(&mut self) {
        let now = Instant::now();
        let quiet = self.frames.iter().filter_map(|(id, frame)| Some((frame.traffic.quiet_at()?, id)));
        let mut due = quiet.filter(|(at, _)| *at <= now).map(|(at, id)| (at, id.clone())).collect::<Vec<_>>();
        due.sort();
        for (_, id) in due {
            if let Some(frame) = self.frames.get_mut(&id) {
                frame.traffic.is_quiet = true;
            }
            self.weigh_idle();
        }
    }

    /// A frame is idle once it and all frames inside it are quiet. Requests that come later change that only once
    /// something else happens too, as in Playwright.
    fn weigh_idle(&mut self) {
        let root = self.root.clone();
        self.weigh_idle_in(&root);
    }

    fn weigh_idle_in(&mut self, id: &str) -> bool {
        // Each of them is weighed, whatever the others say.
        let inside = !self.children(id).iter().map(|child| self.weigh_idle_in(child)).collect::<Vec<_>>().contains(&false);
        self.frames.get_mut(id).is_none_or(|frame| {
            frame.idle = frame.traffic.is_quiet && (inside || frame.traffic.is_unseen);
            frame.idle
        })
    }

    fn children(&self, id: &str) -> Vec<String> {
        let inside = |(_, frame): &(&String, &Frame)| frame.parent.as_deref() == Some(id);
        self.frames.iter().filter(inside).map(|(id, _)| id.clone()).collect()
    }
}

/// Tells the engine what happens in a page that a test owns.
pub struct Reporter {
    pub events: Events,
    pub page: u64,
}

impl Reporter {
    fn emit(&self, event: &str, data: &impl Serialize) {
        if let Ok(data) = to_json(data) {
            self.events.emit(event, data);
        }
    }
}

/// What every process that shows a part of the tab is told, also those that join later.
#[derive(Default)]
struct Shared {
    /// The connections to processes other than the tab's own.
    others: BTreeSet<String>,
    commands: Vec<(&'static str, Value)>,
}

/// The part of a page that its events and its actions both use.
pub struct Tab {
    pub cdp: Arc<Cdp>,
    pub session: String,
    /// The id of the main frame, which stays the same.
    pub root: String,
    pub state: watch::Sender<State>,
    pub reporter: Mutex<Option<Reporter>>,
    /// What the test wants to hear about.
    pub topics: Mutex<BTreeSet<Topic>>,
    /// Where pictures of the tab go.
    pub film: Mutex<Option<Arc<Film>>>,
    /// What the snapshots of a trace have in common, one at a time.
    pub trace: tokio::sync::Mutex<Option<Trace>>,
    /// Whether a trace gets pictures of it.
    is_pictured: AtomicBool,
    pub gate: Mutex<Gate>,
    shared: Mutex<Shared>,
    /// Requests that a process other than the tab's own knows the answer to.
    answered: Mutex<HashMap<String, String>>,
    is_held: AtomicBool,
}

impl Tab {
    /// Follows the tab `target` with our script installed in every document it will load.
    pub async fn follow(cdp: &Arc<Cdp>, target: &str, session: String) -> Result<Arc<Self>> {
        let (tab, replies) = Self::join_in(cdp, State::new(target, &session), session);
        drop(tab.send(LET_GO, json!({})));
        for reply in replies {
            reply.await?;
        }
        Ok(tab)
    }

    /// Like [`Self::follow`], for a tab that shows something already.
    pub async fn meet(cdp: &Arc<Cdp>, target: &str, session: String) -> Result<Arc<Self>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Known {
            frame_tree: Tree,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Tree {
            frame: Document,
            #[serde(default)]
            child_frames: Vec<Tree>,
        }
        let mut state = State::new(target, &session);
        let known: Known = cdp.request(Some(&session), "Page.getFrameTree", json!({})).await?;
        let mut left = vec![known.frame_tree];
        while let Some(Tree { frame: document, child_frames }) = left.pop() {
            left.extend(child_frames);
            let id = document.id.clone();
            let frame = state.frames.entry(id).or_default();
            frame.session.clone_from(&session);
            frame.loader.clone_from(&document.loader_id);
            frame.traffic.quiet_since = None;
            frame.show(document);
        }
        let (tab, replies) = Self::join_in(cdp, state, session);
        for reply in replies {
            reply.await?;
        }
        Ok(tab)
    }

    /// Like [`Self::follow`], for a tab that waits. Until [`Self::let_go`] it answers nothing, so nobody waits for that.
    pub fn hold(cdp: &Arc<Cdp>, target: &str, session: String) -> Arc<Self> {
        let (tab, _) = Self::join_in(cdp, State::new(target, &session), session);
        tab.is_held.store(true, Ordering::Relaxed);
        tab
    }

    pub fn let_go(&self) {
        self.is_held.store(false, Ordering::Relaxed);
        drop(self.send(LET_GO, json!({})));
    }

    fn join_in(cdp: &Arc<Cdp>, state: State, session: String) -> (Arc<Self>, Vec<Pending>) {
        let tab = Arc::new(Self {
            cdp: Arc::clone(cdp),
            // The main frame of a page target shares the target's id.
            root: state.root.clone(),
            state: watch::Sender::new(state),
            session,
            reporter: Mutex::default(),
            topics: Mutex::default(),
            film: Mutex::default(),
            trace: tokio::sync::Mutex::default(),
            is_pictured: AtomicBool::default(),
            gate: Mutex::default(),
            shared: Mutex::default(),
            answered: Mutex::default(),
            is_held: AtomicBool::default(),
        });
        let events = cdp.subscribe(&tab.session);
        tokio::spawn(Arc::clone(&tab).track(events));
        let mut replies = tab.set_up(&tab.session);
        replies.push(tab.send("Emulation.setFocusEmulationEnabled", json!({ "enabled": true })));
        (tab, replies)
    }

    fn set_up(&self, session: &str) -> Vec<Pending> {
        let script = json!({ "source": INJECTED, "worldName": WORLD, "runImmediately": true });
        // Frames of other sites, and sandboxed ones, get a process of their own. They wait for us before they load, and
        // so do workers.
        let others = json!({
            "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true,
            "filter": [{ "type": "iframe" }, { "type": WORKER }],
        });
        let mut commands = vec![
            ("Page.enable", json!({})),
            ("Inspector.enable", json!({})),
            ("Page.setLifecycleEventsEnabled", json!({ "enabled": true })),
            ("Runtime.enable", json!({})),
            ("Log.enable", json!({})),
            ("Page.addScriptToEvaluateOnNewDocument", script),
            ("Target.setAutoAttach", others),
        ];
        if !self.cdp.has_fonts.load(Ordering::Relaxed) {
            commands.push(("Page.setFontFamilies", FONTS.clone()));
        }
        commands.into_iter().map(|(method, params)| self.cdp.send(Some(session), method, params)).collect()
    }

    pub fn send(&self, method: &str, params: impl Serialize) -> Pending {
        let reply = self.cdp.send(Some(&self.session), method, params);
        if self.is_held.load(Ordering::Relaxed) { Pending::Unheard } else { reply }
    }

    /// Sends a command to the process that shows `frame`.
    pub fn send_to(&self, frame: &str, method: &str, params: impl Serialize) -> Pending {
        let session = self.state.borrow().place(frame).map(|frame| frame.session.clone());
        self.cdp.send(Some(session.as_ref().unwrap_or(&self.session)), method, params)
    }

    pub fn is_followed(&self) -> bool {
        self.state.borrow().is_followed
    }

    /// Hears of every request from here on.
    pub async fn follow_requests(&self) -> Result<()> {
        if self.state.borrow().is_followed {
            return Ok(());
        }
        self.state.send_modify(|state| state.is_followed = true);
        // Bodies up to this size come along with the request.
        self.send_to_all("Network.enable", json!({ "maxPostDataSize": 16 << 20 })).await.map(drop)
    }

    /// That also forgets what requests were to be sent with.
    pub async fn leave_requests(&self) -> Result<()> {
        if !self.state.borrow().is_followed {
            return Ok(());
        }
        self.state.send_modify(|state| state.is_followed = false);
        self.send("Network.disable", json!({})).await.map(drop)
    }

    /// Sends a command to every process that shows a part of the tab, now or later. It takes the place of an
    /// earlier one with the same method.
    pub fn send_to_all(&self, method: &'static str, params: Value) -> Pending {
        self.shared.lock().unwrap().commands.retain(|(earlier, _)| *earlier != method);
        self.add_to_all(method, params)
    }

    /// Whether the scripts of its pages are switched off.
    pub fn is_scriptless(&self) -> bool {
        self.shared.lock().unwrap().commands.iter().any(|(method, _)| *method == NO_SCRIPTS)
    }

    /// Like [`Self::send_to_all`], next to earlier ones with the same method.
    pub fn add_to_all(&self, method: &'static str, params: Value) -> Pending {
        let mut shared = self.shared.lock().unwrap();
        for session in &shared.others {
            drop(self.cdp.send(Some(session), method, &params));
        }
        let reply = self.send(method, &params);
        shared.commands.push((method, params));
        reply
    }

    /// Later processes are told nothing but what comes from now on.
    pub fn forget_commands(&self) {
        self.shared.lock().unwrap().commands.clear();
    }

    /// Tells the test about `data` of this tab.
    pub fn is_pictured(&self) -> bool {
        self.is_pictured.load(Ordering::Relaxed)
    }

    pub fn set_pictured(&self, is_pictured: bool) {
        self.is_pictured.store(is_pictured, Ordering::Relaxed);
    }

    pub fn report(&self, event: &str, data: &impl Serialize) {
        #[derive(Serialize)]
        struct Told<'a, T> {
            page: u64,
            data: &'a T,
        }
        if let Some(reporter) = &*self.reporter.lock().unwrap() {
            reporter.emit(event, &Told { page: reporter.page, data });
        }
    }

    /// The connection that knows the answer to a request.
    pub fn who_answered(&self, request: &str) -> String {
        self.answered.lock().unwrap().get(request).unwrap_or(&self.session).clone()
    }

    /// Another process shows a part of the tab from here on. Its first document waits until it is let go.
    fn join(&self, session: &str) {
        self.cdp.join(session, &self.session);
        let mut shared = self.shared.lock().unwrap();
        self.set_up(session);
        for (method, params) in &shared.commands {
            drop(self.cdp.send(Some(session), method, params));
        }
        shared.others.insert(session.to_owned());
        drop(self.cdp.send(Some(session), LET_GO, json!({})));
    }

    /// Keeps the tab's [`State`] current from its event stream.
    async fn track(self: Arc<Self>, mut events: Line) {
        let mut order = Order::default();
        // Nobody goes on before what happened earlier is known.
        let mut answers = VecDeque::new();
        loop {
            let deadline = order.deadline();
            let next = tokio::select! {
                heard = events.next() => match heard {
                    Some(Heard::Event(event)) => order.hear(event),
                    Some(Heard::Reply(answer)) => {
                        answers.push_back((Instant::now(), answer));
                        Vec::new()
                    }
                    None => break,
                },
                () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => order.overdue(Instant::now()),
            };
            for event in next {
                self.notice(&event);
            }
            while let Some((_, answer)) = answers.pop_front_if(|(then, _)| order.is_told(*then)) {
                answer.tell();
            }
        }
        answers.into_iter().for_each(|(_, answer)| answer.tell());
        self.state.send_modify(|state| state.closed = true);
        self.report("page_gone", &());
    }

    fn notice(self: &Arc<Self>, event: &Event) {
        let reporter = self.reporter.lock().unwrap();
        if let Some(reporter) = &*reporter
            && let Some(problem) = describe_problem(event)
        {
            reporter.emit("page_error", &problem);
        }
        let answer = if event.method == "Page.screencastFrame" {
            self.take_picture(event, reporter.as_ref())
        } else {
            self.gate.lock().unwrap().answer(event)
        };
        if let Some((method, params)) = answer {
            drop(self.cdp.send(Some(&event.session), method, params));
            return;
        }
        let is_dialog = event.method == "Page.javascriptDialogOpening";
        if is_dialog {
            self.state.send_modify(|state| state.dialog = Some(event.session.clone()));
        }
        let told = match event.method.as_str() {
            "Runtime.bindingCalled" => self.called(event).map(|data| ("call", data)),
            _ => translate(event, &self.topics.lock().unwrap()),
        };
        if told.is_none()
            && let Some((method, params)) = refuse(event)
        {
            if let Some(reporter) = &*reporter {
                reporter.emit("page_error", &"EveryTest could not read a request that a route holds, so the request failed");
            }
            drop(self.cdp.send(Some(&event.session), method, params));
            return;
        }
        if let Some((name, mut data)) = told
            && let Some(reporter) = &*reporter
        {
            if let Some(context) = data["executionContextId"].as_i64() {
                data["frame"] = json!(self.state.borrow().place_of(&event.session, context));
            }
            if data["frame"] == self.root {
                data["frame"] = Value::Null;
            }
            if event.session != self.session {
                self.remember(event, name, &mut data);
            }
            reporter.emit(name, &json!({ "page": reporter.page, "data": data }));
            if is_dialog {
                return;
            }
        }
        if is_dialog {
            // Nobody is there to answer, and an open dialog blocks the page.
            drop(self.cdp.send(Some(&event.session), "Page.handleJavaScriptDialog", json!({ "accept": false })));
            return;
        }
        self.state.send_if_modified(|state| {
            let mut news = Vec::new();
            let changed = self.apply(state, event, &mut news).is_some();
            // Reported before anyone waiting on this state can answer, so replies never overtake it.
            if let Some(reporter) = &*reporter {
                for (name, mut data) in news {
                    data["page"] = json!(reporter.page);
                    reporter.emit(name, &data);
                }
            }
            changed
        });
    }

    /// Hands a picture on, and answers the command that asks for the next one, unless that waits.
    fn take_picture(&self, event: &Event, reporter: Option<&Reporter>) -> Option<(&'static str, Value)> {
        let film = self.film.lock().unwrap().clone();
        let mut next = film.as_ref().and_then(|film| film.take(event));
        if self.is_pictured()
            && let Some(reporter) = reporter
            && let Some((data, received)) = trace::picture(event)
        {
            reporter.emit("picture", &json!({ "page": reporter.page, "data": data }));
            if film.is_none() {
                let (cdp, session) = (Arc::clone(&self.cdp), event.session.clone());
                tokio::spawn(async move {
                    sleep(trace::REST).await;
                    drop(cdp.send(Some(&session), ACKNOWLEDGE, received));
                });
                next = None;
            }
        }
        next
    }

    /// A call that a page made to the test through [`BINDING`].
    fn called(&self, event: &Event) -> Option<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Called {
            name: String,
            payload: String,
            execution_context_id: i64,
        }
        let Called { name, payload, execution_context_id: context } = event.parse().ok()?;
        let state = self.state.borrow();
        let is_there = |frame: &Frame| frame.session == event.session && frame.main == Some(context);
        let (frame, _) = state.frames.iter().find(|(_, frame)| is_there(frame)).filter(|_| name == BINDING)?;
        Some(json!({ "context": format!("{} {context}", event.session), "frame": frame, "payload": payload }))
    }

    /// Notes who to talk to about a request of another process.
    fn remember(&self, event: &Event, name: &str, data: &mut Value) {
        let Some(id) = data["id"].as_str().map(str::to_owned) else { return };
        if name == "route" {
            // These ids are only unique within a process.
            data["id"] = json!(format!("{} {id}", event.session));
        } else if name == "response" {
            self.answered.lock().unwrap().insert(id, event.session.clone());
        }
    }

    /// Applies one event; `None` when nothing we follow changed. What the test should hear goes into `news`.
    fn apply(self: &Arc<Self>, state: &mut State, event: &Event, news: &mut Vec<(&'static str, Value)>) -> Option<()> {
        #[derive(Deserialize)]
        struct Navigated {
            frame: Document,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Attached {
            frame_id: String,
            parent_frame_id: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Detached {
            frame_id: String,
            #[serde(default)]
            reason: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Joined {
            session_id: String,
            target_info: Target,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Target {
            target_id: String,
            r#type: String,
            url: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Left {
            session_id: String,
        }
        #[derive(Deserialize)]
        struct Intercepted {
            data: Json,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct InFrame {
            frame_id: String,
            #[serde(default)]
            url: String,
            #[serde(default)]
            name: String,
            #[serde(default)]
            loader_id: String,
            #[serde(default)]
            navigation_type: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Asked {
            request_id: String,
            /// Requests of workers have none.
            frame_id: Option<String>,
            #[serde(default)]
            r#type: String,
            request: Address,
        }
        #[derive(Deserialize)]
        struct Address {
            url: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Ended {
            request_id: String,
            error_text: Option<String>,
        }
        #[derive(Deserialize)]
        struct ContextCreated {
            context: Context,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Context {
            id: i64,
            name: String,
            #[serde(default)]
            aux_data: AuxData,
        }
        #[derive(Default, Deserialize)]
        #[serde(default, rename_all = "camelCase")]
        struct AuxData {
            /// Workers have none.
            frame_id: Option<String>,
            is_default: bool,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct ContextDestroyed {
            execution_context_id: i64,
        }

        let gone = |ids: Vec<String>| ids.into_iter().map(|id| ("frame_gone", json!({ "frame": id })));
        let address = |state: &State, id: &str| {
            let frame = &state.frames[id];
            if id == state.root { ("url", json!({ "url": frame.url })) } else { ("frame", state.describe_frame(id, frame)) }
        };
        state.pass_time();
        match event.method.as_str() {
            "Page.frameAttached" => {
                let Attached { frame_id, parent_frame_id } = event.parse().ok()?;
                let frame = state.frames.entry(frame_id.clone()).or_default();
                let is_new = frame.session.is_empty();
                frame.parent = Some(parent_frame_id);
                if frame.session != event.session {
                    frame.session.clone_from(&event.session);
                    (frame.injected, frame.main) = (None, None);
                }
                if is_new {
                    news.push(address(state, &frame_id));
                }
            }
            "Page.frameNavigated" => {
                let Navigated { frame: document } = event.parse().ok()?;
                if !matches!(document.security_origin.as_str(), "" | "null" | "://") {
                    // Others, such as `about:blank` and `data:`, can store nothing.
                    state.origins.insert(document.security_origin.clone());
                }
                let id = document.id.clone();
                for child in state.children(&id) {
                    news.extend(gone(state.remove(&child)));
                }
                let frame = state.frames.entry(id.clone()).or_default();
                if frame.session.is_empty() {
                    frame.session.clone_from(&event.session);
                }
                frame.show(document);
                news.push(address(state, &id));
            }
            "Page.frameDetached" => {
                let Detached { frame_id, reason } = event.parse().ok()?;
                if reason == "swap" {
                    state.had_foreign_frames = true;
                } else if state.frames.get(&frame_id)?.session == event.session {
                    news.extend(gone(state.remove(&frame_id)));
                }
            }
            "Target.attachedToTarget" => {
                let Joined { session_id, target_info } = event.parse().ok()?;
                self.join(&session_id);
                if target_info.r#type == WORKER {
                    let Target { target_id: id, url, .. } = target_info;
                    news.push(("worker", json!({ "worker": id, "url": url })));
                    let owner = state.frame_of(&event.session, None);
                    state.workers.insert(id, Frame { session: session_id, parent: owner, ..Frame::default() });
                    return Some(());
                }
                state.had_foreign_frames = true;
                let frame = state.frames.entry(target_info.target_id).or_default();
                frame.session = session_id;
                (frame.injected, frame.main) = (None, None);
            }
            "Target.detachedFromTarget" => {
                let Left { session_id } = event.parse().ok()?;
                self.shared.lock().unwrap().others.remove(&session_id);
                self.cdp.leave(&session_id);
                let worker = state.workers.extract_if(|_, worker| worker.session == session_id).next();
                if let Some((id, _)) = worker {
                    news.push(("worker_gone", json!({ "worker": id })));
                    return Some(());
                }
                let (id, frame) = state.frames.iter_mut().find(|(_, frame)| frame.session == session_id)?;
                (frame.injected, frame.main) = (None, None);
                // It may be on its way back to its parent's process. That is known once the parent has answered.
                let (tab, id) = (Arc::clone(self), id.clone());
                tokio::spawn(async move {
                    let _ = tab.send("Page.enable", json!({})).await;
                    let params = to_json(&json!({ "frameId": id })).ok();
                    tab.cdp.pretend(Event { session: session_id, method: FRAME_GONE.into(), params }, &tab.session);
                });
            }
            FRAME_GONE => {
                let Detached { frame_id, .. } = event.parse().ok()?;
                if state.frames.get(&frame_id)?.session != event.session {
                    return None;
                }
                news.extend(gone(state.remove(&frame_id)));
            }
            "Inspector.targetCrashed" if event.session == self.session => {
                (state.closed, state.crashed) = (true, true);
                self.cdp.abandon(&event.session);
                news.push(("crash", json!({ "data": null })));
            }
            "Input.dragIntercepted" => state.drag = Some(event.parse::<Intercepted>().ok()?.data),
            "Runtime.executionContextCreated" => {
                let ContextCreated { context } = event.parse().ok()?;
                let Some(id) = context.aux_data.frame_id else {
                    let mut workers = state.workers.values_mut().chain(state.frames.values_mut());
                    let worker = workers.find(|worker| worker.session == event.session)?;
                    if context.aux_data.is_default || worker.main.is_none() {
                        worker.main = Some(context.id);
                    }
                    return Some(());
                };
                let frame = state.frames.get_mut(&id).filter(|frame| frame.session == event.session)?;
                if context.aux_data.is_default {
                    frame.main = Some(context.id);
                } else if context.name == WORLD {
                    // A frame inside that looks at this one may bring a second, without our script.
                    frame.injected.get_or_insert(context.id);
                }
            }
            "Runtime.executionContextDestroyed" => {
                let ContextDestroyed { execution_context_id: id } = event.parse().ok()?;
                let mut of_session = state.frames.values_mut().filter(|frame| frame.session == event.session);
                of_session.any(|frame| frame.forget(id)).then_some(())?;
            }
            "Runtime.executionContextsCleared" => {
                for frame in state.frames.values_mut().filter(|frame| frame.session == event.session) {
                    (frame.injected, frame.main) = (None, None);
                }
            }
            method @ ("Page.navigatedWithinDocument"
            | "Page.frameStartedNavigating"
            | "Page.frameStoppedLoading"
            | "Page.lifecycleEvent") => {
                let details: InFrame = event.parse().ok()?;
                let is_followed = state.is_followed;
                let frame = state.frames.get_mut(&details.frame_id).filter(|frame| frame.session == event.session)?;
                let mut milestone = |name| {
                    if details.frame_id == self.root && self.topics.lock().unwrap().contains(&Topic::Lifecycle) {
                        news.push((name, json!({ "data": null })));
                    }
                };
                match method {
                    "Page.navigatedWithinDocument" => {
                        frame.navigating = false;
                        if frame.url != details.url {
                            frame.url = details.url;
                            let (name, mut data) = address(state, &details.frame_id);
                            data["within"] = true.into();
                            news.push((name, data));
                        }
                    }
                    "Page.frameStartedNavigating" => {
                        frame.navigating = !matches!(details.navigation_type.as_str(), "sameDocument" | "historySameDocument");
                        if frame.navigating {
                            frame.heading = Some(Heading { loader: details.loader_id, since: Instant::now(), error: None });
                            if !is_followed {
                                // Otherwise nobody would say why it did not load.
                                drop(self.cdp.send(Some(&event.session), "Network.enable", json!({})));
                            }
                        }
                    }
                    "Page.frameStoppedLoading" => frame.navigating = false,
                    _ => match details.name.as_str() {
                        "init" => {
                            if frame.loader != details.loader_id {
                                frame.traffic.restart(&details.loader_id, is_followed);
                            }
                            frame.loader = details.loader_id;
                            (frame.dom_ready, frame.loaded, frame.idle) = (false, false, false);
                        }
                        "DOMContentLoaded" => {
                            frame.dom_ready = true;
                            milestone("domcontentloaded");
                        }
                        "load" => {
                            frame.loaded = true;
                            milestone("load");
                        }
                        // Only the browser knows what a document asked for before we came.
                        "networkIdle"
                            if frame.traffic.is_unseen
                                || (frame.traffic.quiet_since.is_none() && frame.traffic.open.is_empty()) =>
                        {
                            frame.traffic.is_quiet = true;
                        }
                        _ => return None,
                    },
                }
                if method == "Page.lifecycleEvent" {
                    state.weigh_idle();
                }
            }
            "Network.requestWillBeSent" => {
                let Asked { request_id, frame_id, r#type, request } = event.parse().ok()?;
                // A stream of events has no end, and nobody waits for the icon of a tab.
                if r#type == "EventSource" || request.url.ends_with("/favicon.ico") || request.url.starts_with("data:") {
                    return None;
                }
                let frame = state.frame_of(&event.session, frame_id.as_deref())?;
                state.frames.get_mut(&frame)?.traffic.start(request_id, r#type == "Script");
                return None;
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                let Ended { request_id, error_text } = event.parse().ok()?;
                let mut headings = state.frames.values_mut().filter_map(|frame| frame.heading.as_mut());
                if let Some(heading) = headings.find(|heading| error_text.is_some() && heading.loader == request_id) {
                    heading.error.clone_from(&error_text);
                }
                let is_last = |frame: &mut Frame| frame.traffic.end(&request_id);
                state.frames.values_mut().any(is_last).then_some(())?;
            }
            _ => return None,
        }
        Some(())
    }
}

#[derive(Deserialize)]
pub struct ExceptionDetails {
    text: String,
    exception: Option<Exception>,
}

#[derive(Deserialize)]
struct Exception {
    description: Option<String>,
}

impl ExceptionDetails {
    pub fn describe(self) -> String {
        self.exception.and_then(|e| e.description).unwrap_or(self.text)
    }
}

fn describe_problem(event: &Event) -> Option<String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Thrown {
        exception_details: ExceptionDetails,
    }
    #[derive(Deserialize)]
    struct Console {
        r#type: String,
        args: Vec<Argument>,
    }
    #[derive(Deserialize)]
    struct Argument {
        value: Option<serde_json::Value>,
        description: Option<String>,
    }
    #[derive(Deserialize)]
    struct Logged {
        entry: Entry,
    }
    #[derive(Deserialize)]
    struct Entry {
        level: String,
        text: String,
        url: Option<String>,
    }
    match event.method.as_str() {
        // Requests that failed, and what the browser itself refused.
        "Log.entryAdded" => {
            let Entry { level, text, url } = event.parse::<Logged>().ok()?.entry;
            let place = url.map(|url| format!(" ({url})")).unwrap_or_default();
            (level == "error").then(|| format!("{text}{place}"))
        }
        "Runtime.exceptionThrown" => Some(event.parse::<Thrown>().ok()?.exception_details.describe()),
        "Runtime.consoleAPICalled" => {
            let console: Console = event.parse().ok()?;
            let text = |argument: Argument| match argument.value {
                Some(serde_json::Value::String(text)) => Some(text),
                Some(value) => Some(value.to_string()),
                None => argument.description,
            };
            (console.r#type == "error").then(|| console.args.into_iter().filter_map(text).collect::<Vec<_>>().join(" "))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The events are those of Chrome 131, when our script in a frame names `top`.
    #[tokio::test]
    async fn a_second_world_with_our_name_does_not_take_the_place_of_ours() {
        let (cdp, _outgoing) = Cdp::new();
        let (tab, _replies) = Tab::join_in(&cdp, State::default(), "s".to_owned());
        let page = Frame { session: "s".to_owned(), ..Frame::default() };
        let mut state = State { frames: HashMap::from([("page".to_owned(), page)]), ..State::default() };
        let mut world_after = |method: &str, params: Value| {
            let event = Event { session: "s".to_owned(), method: method.to_owned(), params: to_json(&params).ok() };
            tab.apply(&mut state, &event, &mut Vec::new());
            state.frames["page"].context(World::Injected)
        };
        let created =
            |id: i64| json!({ "context": { "id": id, "name": WORLD, "auxData": { "frameId": "page", "isDefault": false } } });
        assert_eq!(world_after("Runtime.executionContextCreated", created(4)), Some(4));
        assert_eq!(world_after("Runtime.executionContextCreated", created(14)), Some(4));
        assert_eq!(world_after("Runtime.executionContextDestroyed", json!({ "executionContextId": 4 })), None);
        assert_eq!(world_after("Runtime.executionContextCreated", created(16)), Some(16));
    }

    #[tokio::test]
    async fn a_browser_with_a_window_keeps_its_fonts() {
        for has_fonts in [false, true] {
            let (cdp, mut outgoing) = Cdp::new();
            cdp.has_fonts.store(has_fonts, Ordering::Relaxed);
            let (_tab, _replies) = Tab::join_in(&cdp, State::default(), "s".to_owned());
            let mut sent = String::new();
            while let Ok(command) = outgoing.try_recv() {
                sent.push_str(&String::from_utf8(command).unwrap());
            }
            assert_eq!(!sent.contains("Page.setFontFamilies"), has_fonts, "{sent}");
        }
    }
}
