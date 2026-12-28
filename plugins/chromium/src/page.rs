//! One browser tab: its live state, code running inside it, and real input.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use everytest_plugin_sdk::{ErrorCode, Events, Json, PluginError, Result, from_json, to_json};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{json, value::RawValue};
use tokio::{
    sync::{mpsc, watch},
    time::{Instant, timeout_at},
};

use crate::{
    cdp::{Cdp, Event, Pending},
    input::Held,
    network::{Gate, Topic, translate},
};

const INJECTED: &str = include_str!("injected.js");
const WORLD: &str = "everytest";
const GROUP: &str = "elements";
/// How long the page may overrun its own deadline before we stop listening to it.
const GRACE: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoadState {
    Commit,
    DomContentLoaded,
    #[default]
    Load,
    NetworkIdle,
}

/// Where scripts run: our isolated world, or the page's own.
#[derive(Clone, Copy)]
pub enum World {
    Injected,
    Page,
}

#[derive(Debug, Default)]
pub struct State {
    frame: String,
    url: String,
    injected: Option<i64>,
    main: Option<i64>,
    /// The document the milestones below belong to.
    loader: String,
    dom_ready: bool,
    loaded: bool,
    idle: bool,
    navigating: bool,
    closed: bool,
    /// Every origin loaded so far, in any frame of our process.
    origins: BTreeSet<String>,
    /// A frame moved to another process, where we do not follow it.
    has_foreign_frames: bool,
    /// What the browser handed over when a drag and drop started.
    pub drag: Option<Json>,
}

impl State {
    fn reached(&self, milestone: LoadState) -> bool {
        match milestone {
            LoadState::Commit => true,
            LoadState::DomContentLoaded => self.dom_ready,
            LoadState::Load => self.loaded,
            LoadState::NetworkIdle => self.idle,
        }
    }
}

/// Tells the engine what happens in a page that a test owns.
struct Reporter {
    events: Events,
    page: u64,
}

impl Reporter {
    fn emit(&self, event: &str, data: &impl Serialize) {
        if let Ok(data) = to_json(data) {
            self.events.emit(event, data);
        }
    }
}

pub struct Page {
    cdp: Arc<Cdp>,
    pub target: String,
    session: String,
    pub state: watch::Sender<State>,
    reporter: Arc<Mutex<Option<Reporter>>>,
    held: Mutex<Held>,
    /// What the test added to run in new documents.
    init_scripts: Mutex<Vec<String>>,
    /// What the test wants to hear about.
    pub topics: Arc<Mutex<BTreeSet<Topic>>>,
    pub gate: Arc<Mutex<Gate>>,
}

/// Elements to run something on.
#[derive(Debug, Serialize, Deserialize)]
pub struct Elements<'a> {
    #[serde(borrow)]
    pub target: Option<&'a RawValue>,
    /// Everything that matches, instead of the one that must.
    #[serde(default)]
    all: bool,
    /// The field, when `target` is its label.
    #[serde(default)]
    control: bool,
    /// An element an event told about, instead of `target`.
    pub node: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Object {
    object_id: String,
}

/// What the injected script answers.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Ok(Json),
    Timeout(String),
    Invalid(String),
}

impl Page {
    /// Opens a tab in `context` with our script installed in every document it will load.
    pub async fn open(cdp: &Arc<Cdp>, context: &str) -> Result<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Created {
            target_id: String,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Attached {
            session_id: String,
        }
        let created: Created =
            cdp.request(None, "Target.createTarget", json!({ "url": "about:blank", "browserContextId": context })).await?;
        let attached: Attached =
            cdp.request(None, "Target.attachToTarget", json!({ "targetId": created.target_id, "flatten": true })).await?;

        // The main frame of a page target shares the target's id.
        let initial = State { frame: created.target_id.clone(), url: "about:blank".into(), ..State::default() };
        let page = Self {
            cdp: Arc::clone(cdp),
            target: created.target_id,
            session: attached.session_id,
            state: watch::Sender::new(initial),
            reporter: Arc::default(),
            held: Mutex::default(),
            init_scripts: Mutex::default(),
            topics: Arc::default(),
            gate: Arc::default(),
        };
        let events = cdp.subscribe(&page.session);
        tokio::spawn(track(
            Arc::clone(cdp),
            page.session.clone(),
            page.state.clone(),
            Arc::clone(&page.reporter),
            Arc::clone(&page.topics),
            Arc::clone(&page.gate),
            events,
        ));

        let script = json!({ "source": INJECTED, "worldName": WORLD, "runImmediately": true });
        let setup = [
            page.send("Page.enable", json!({})),
            page.send("Page.setLifecycleEventsEnabled", json!({ "enabled": true })),
            page.send("Runtime.enable", json!({})),
            page.send("Log.enable", json!({})),
            page.send("Page.addScriptToEvaluateOnNewDocument", script),
            page.send("Emulation.setFocusEmulationEnabled", json!({ "enabled": true })),
        ];
        for reply in setup {
            reply.await?;
        }
        Ok(page)
    }

    /// Reports address changes, console errors and uncaught exceptions from here on.
    pub fn report_to(&self, events: Events, page: u64) {
        *self.reporter.lock().unwrap() = Some(Reporter { events, page });
    }

    pub async fn set_viewport(&self, width: u32, height: u32, scale: f64, mobile: bool) -> Result<()> {
        let metrics = json!({ "width": width, "height": height, "deviceScaleFactor": scale, "mobile": mobile });
        self.send("Emulation.setDeviceMetricsOverride", metrics).await.map(drop)
    }

    pub fn send(&self, method: &str, params: impl Serialize) -> Pending {
        self.cdp.send(Some(&self.session), method, params)
    }

    /// Sends a command that concerns more than this tab.
    pub async fn browser(&self, method: &str, params: impl Serialize) -> Result<()> {
        self.cdp.send(None, method, params).await.map(drop)
    }

    /// How the browser introduces itself.
    pub async fn user_agent(&self) -> Result<String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Version {
            user_agent: String,
        }
        let version: Version = self.cdp.request(None, "Browser.getVersion", json!({})).await?;
        Ok(version.user_agent)
    }

    pub fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap()
    }

    pub fn url(&self) -> String {
        self.state.borrow().url.clone()
    }

    pub async fn close(&self) -> Result<()> {
        self.state.send_modify(|state| state.closed = true);
        self.cdp.unsubscribe(&self.session);
        self.cdp.send(None, "Target.closeTarget", json!({ "targetId": self.target })).await.map(drop)
    }

    /// Makes this the blank tab it was when opened. `false` when a trace of its use could remain.
    pub async fn reset(&self, context: &str, deadline: Instant) -> Result<bool> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Targets {
            target_infos: Vec<Target>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Target {
            r#type: String,
            browser_context_id: Option<String>,
        }
        *self.reporter.lock().unwrap() = None;
        let targets: Targets = self.cdp.request(None, "Target.getTargets", json!({})).await?;
        let of_context = |target: &&Target| target.r#type == "page" && target.browser_context_id.as_deref() == Some(context);
        if targets.target_infos.iter().filter(of_context).count() != 1 {
            return Ok(false);
        }

        self.stop_watching().await?;
        let init_scripts = std::mem::take(&mut *self.init_scripts.lock().unwrap());
        for identifier in init_scripts {
            self.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": identifier })).await?;
        }
        // Leaving first, so that nothing the page does on its way out survives.
        self.inject::<()>("leave", &(), deadline).await?;
        self.goto("about:blank", LoadState::Load, deadline).await?;
        let origins = {
            let state = self.state.borrow();
            if state.closed || state.has_foreign_frames {
                return Ok(false);
            }
            state.origins.clone()
        };

        let mut cleanup = vec![
            self.cdp.send(None, "Storage.clearCookies", json!({ "browserContextId": context })),
            self.send("Network.clearBrowserCache", json!({})),
            self.send("Page.resetNavigationHistory", json!({})),
            self.send("Emulation.clearDeviceMetricsOverride", json!({})),
        ];
        cleanup.extend(self.release_input());
        // Session storage goes with the rest.
        cleanup.extend(
            origins
                .iter()
                .map(|origin| self.send("Storage.clearDataForOrigin", json!({ "origin": origin, "storageTypes": "all" }))),
        );
        for reply in cleanup {
            timeout_at(deadline, reply).await.map_err(|_| PluginError::timeout("the tab could not be reset"))??;
        }
        self.state.send_modify(|state| state.origins.clear());
        Ok(true)
    }

    // --- navigation ---

    pub async fn goto(&self, url: &str, until: LoadState, deadline: Instant) -> Result<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Navigated {
            loader_id: Option<String>,
            error_text: Option<String>,
        }
        let reply = timeout_at(deadline, self.send("Page.navigate", json!({ "url": url })))
            .await
            .map_err(|_| PluginError::timeout(format!("{url} did not answer")))??;
        let navigated: Navigated = from_json(Some(&*reply))?;
        if let Some(error) = navigated.error_text {
            return Err(PluginError::internal(format!("{error} at {url}")));
        }
        // Without a loader the document stayed the same, as when only the hash changed.
        let Some(loader) = navigated.loader_id else { return Ok(()) };
        self.wait(deadline, || format!("{url} did not finish loading"), |s| s.loader == loader && s.reached(until)).await
    }

    pub async fn reload(&self, until: LoadState, deadline: Instant) -> Result<()> {
        let before = self.state.borrow().loader.clone();
        self.send("Page.reload", json!({})).await?;
        self.wait(deadline, || "the page did not finish reloading".into(), |s| s.loader != before && s.reached(until)).await
    }

    /// Moves through history; `false` when there is nowhere to go.
    pub async fn traverse(&self, delta: i64, deadline: Instant) -> Result<bool> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct History {
            current_index: i64,
            entries: Vec<Entry>,
        }
        #[derive(Deserialize)]
        struct Entry {
            id: i64,
            url: String,
        }
        let history: History = from_json(Some(&*self.send("Page.getNavigationHistory", json!({})).await?))?;
        let Some(entry) = usize::try_from(history.current_index + delta).ok().and_then(|i| history.entries.get(i)) else {
            return Ok(false);
        };
        self.send("Page.navigateToHistoryEntry", json!({ "entryId": entry.id })).await?;
        self.wait(deadline, || format!("history did not reach {}", entry.url), |s| s.url == entry.url && s.loaded).await?;
        Ok(true)
    }

    pub async fn wait_for_load(&self, until: LoadState, deadline: Instant) -> Result<()> {
        self.wait(deadline, || format!("the page did not reach {until:?}"), |s| !s.navigating && s.reached(until)).await
    }

    /// Lets a navigation that the last action started commit, so the next one sees the new page.
    pub async fn settle(&self, deadline: Instant) -> Result<()> {
        self.wait(deadline, || "the navigation this started did not commit".into(), |s| !s.navigating).await
    }

    pub async fn wait(&self, deadline: Instant, what: impl FnOnce() -> String, done: impl Fn(&State) -> bool) -> Result<()> {
        let mut state = self.state.subscribe();
        let closed = match timeout_at(deadline, state.wait_for(|s| s.closed || done(s))).await {
            Err(_) => return Err(PluginError::timeout(what())),
            Ok(Err(_)) => true,
            Ok(Ok(state)) => state.closed,
        };
        if closed { Err(PluginError::closed("the page is closed")) } else { Ok(()) }
    }

    // --- scripts ---

    /// Calls a function of the injected script. It waits inside the page until it can answer or
    /// `deadline` passes, and starts over when a navigation replaces the document under it.
    pub async fn inject<T: DeserializeOwned>(&self, function: &str, argument: &impl Serialize, deadline: Instant) -> Result<T> {
        let argument = to_json(argument)?;
        loop {
            let left = deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
            let arguments = json!([{ "value": function }, { "value": argument }, { "value": left }]);
            let declaration = "(name, argument, timeout) => __everytest.run(name, argument, timeout)";
            match self.run(World::Injected, declaration, arguments, deadline).await? {
                None => continue,
                Some(result) => {
                    return match from_json(Some(&*result))? {
                        Outcome::Ok(value) => from_json(Some(&*value)),
                        Outcome::Timeout(message) => Err(PluginError::timeout(message)),
                        Outcome::Invalid(message) => Err(PluginError::invalid(message)),
                    };
                }
            }
        }
    }

    /// Runs the caller's own function in the page. It is never repeated, as it may have effects.
    pub async fn evaluate(&self, function: &str, argument: &RawValue, deadline: Instant) -> Result<Json> {
        self.run(World::Page, function, json!([{ "value": argument }]), deadline).await?.ok_or_else(navigated_away)
    }

    /// Like [`Self::evaluate`], and passes the elements of `scope` after the argument.
    pub async fn evaluate_on(
        &self,
        scope: &Elements<'_>,
        function: &str,
        argument: &RawValue,
        deadline: Instant,
    ) -> Result<Json> {
        #[derive(Deserialize)]
        struct Resolved {
            object: Object,
        }
        let nodes = self.nodes(scope, deadline).await?;
        let Some(world) = ({ self.state.borrow().main }) else { return Err(navigated_away()) };
        let resolved: Vec<_> = nodes
            .iter()
            .map(|node| {
                let node = json!({ "backendNodeId": node, "executionContextId": world, "objectGroup": GROUP });
                self.send("DOM.resolveNode", node)
            })
            .collect();
        let mut arguments = vec![json!({ "value": argument })];
        for reply in resolved {
            let Resolved { object } = from_json(Some(&*reply.await?))?;
            arguments.push(json!({ "objectId": object.object_id }));
        }
        let outcome = self.run(World::Page, function, json!(arguments), deadline).await;
        drop(self.send("Runtime.releaseObjectGroup", json!({ "objectGroup": GROUP })));
        outcome?.ok_or_else(navigated_away)
    }

    /// The browser's own numbers for elements. Our script finds them in its own world; other worlds have other
    /// objects for the same elements, but these numbers mean the same everywhere.
    async fn nodes(&self, scope: &Elements<'_>, deadline: Instant) -> Result<Vec<i64>> {
        #[derive(Deserialize)]
        struct Found {
            result: Object,
        }
        #[derive(Deserialize)]
        struct Described {
            node: Node,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Node {
            backend_node_id: i64,
        }
        if let Some(node) = scope.node {
            return Ok(vec![node]);
        }
        let count: u32 = self.inject("find", scope, deadline).await?;
        let Some(world) = ({ self.state.borrow().injected }) else { return Err(navigated_away()) };
        let found: Vec<_> = (0..count)
            .map(|index| {
                self.send(
                    "Runtime.callFunctionOn",
                    json!({
                        "functionDeclaration": "(index) => __everytest.found[index]",
                        "executionContextId": world,
                        "arguments": [{ "value": index }],
                        "objectGroup": GROUP,
                    }),
                )
            })
            .collect();
        let mut described = Vec::new();
        for reply in found {
            let Found { result } = from_json(Some(&*reply.await?))?;
            described.push(self.send("DOM.describeNode", json!({ "objectId": result.object_id })));
        }
        let mut nodes = Vec::new();
        for reply in described {
            let Described { node } = from_json(Some(&*reply.await?))?;
            nodes.push(node.backend_node_id);
        }
        Ok(nodes)
    }

    /// Chooses the files at `paths` in a file input.
    pub async fn set_files(&self, scope: &Elements<'_>, paths: &[String], deadline: Instant) -> Result<()> {
        for node in self.nodes(scope, deadline).await? {
            self.send("DOM.setFileInputFiles", json!({ "files": paths, "backendNodeId": node })).await?;
        }
        Ok(())
    }

    /// Calls `function` with the milliseconds left as its second argument, until it answers something. It waits
    /// inside the page, and starts over in the next document when the page navigates.
    pub async fn wait_for_function(&self, function: &str, argument: &RawValue, deadline: Instant) -> Result<Json> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
            match self.run(World::Page, function, json!([{ "value": argument }, { "value": left }]), deadline).await? {
                Some(answer) if answer.get() == "null" => return Err(PluginError::timeout("the condition did not come true")),
                Some(answer) => return Ok(answer),
                None => {}
            }
        }
    }

    /// Runs `source` in every document from here on, before the page's own scripts.
    pub async fn add_init_script(&self, source: &str) -> Result<()> {
        #[derive(Deserialize)]
        struct Added {
            identifier: String,
        }
        let added = self.send("Page.addScriptToEvaluateOnNewDocument", json!({ "source": source })).await?;
        let Added { identifier } = from_json(Some(&*added))?;
        self.init_scripts.lock().unwrap().push(identifier);
        Ok(())
    }

    /// `None` when the document went away before the function answered.
    async fn run(
        &self,
        world: World,
        declaration: &str,
        arguments: serde_json::Value,
        deadline: Instant,
    ) -> Result<Option<Json>> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Returned {
            result: Remote,
            exception_details: Option<ExceptionDetails>,
        }
        #[derive(Deserialize)]
        struct Remote {
            value: Option<Json>,
        }
        let context_of = |state: &State| match world {
            World::Injected => state.injected,
            World::Page => state.main,
        };
        self.wait(deadline, || "the page has no document to run in".into(), |s| context_of(s).is_some()).await?;
        let Some(context) = context_of(&self.state.borrow()) else { return Ok(None) };

        let reply = self.send(
            "Runtime.callFunctionOn",
            json!({
                "functionDeclaration": declaration,
                "executionContextId": context,
                "arguments": arguments,
                "awaitPromise": true,
                "returnByValue": true,
                "userGesture": true,
            }),
        );
        let reply = timeout_at(deadline + GRACE, reply).await.map_err(|_| PluginError::timeout("the page stopped responding"))?;
        match reply {
            Ok(reply) => {
                let returned: Returned = from_json(Some(&*reply))?;
                match returned.exception_details {
                    Some(exception) => Err(PluginError::internal(exception.describe())),
                    None => Ok(Some(returned.result.value.unwrap_or_else(|| RawValue::NULL.to_owned()))),
                }
            }
            Err(error) if error.code == ErrorCode::Internal && document_gone(&error.message) => {
                self.state.send_if_modified(|state| {
                    let slot = match world {
                        World::Injected => &mut state.injected,
                        World::Page => &mut state.main,
                    };
                    let stale = *slot == Some(context);
                    if stale {
                        *slot = None;
                    }
                    stale
                });
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub async fn screenshot(&self, full_page: bool) -> Result<Json> {
        self.send("Page.captureScreenshot", json!({ "format": "png", "captureBeyondViewport": full_page })).await
    }
}

fn navigated_away() -> PluginError {
    PluginError::internal("the page navigated away while the script was running")
}

fn document_gone(message: &str) -> bool {
    ["Execution context was destroyed", "Cannot find context", "Inspected target navigated or closed"]
        .iter()
        .any(|gone| message.contains(gone))
}

#[derive(Deserialize)]
struct ExceptionDetails {
    text: String,
    exception: Option<Exception>,
}

#[derive(Deserialize)]
struct Exception {
    description: Option<String>,
}

impl ExceptionDetails {
    fn describe(self) -> String {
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

/// Keeps a page's [`State`] current from its event stream.
async fn track(
    cdp: Arc<Cdp>,
    session: String,
    state: watch::Sender<State>,
    reporter: Arc<Mutex<Option<Reporter>>>,
    topics: Arc<Mutex<BTreeSet<Topic>>>,
    gate: Arc<Mutex<Gate>>,
    mut events: mpsc::UnboundedReceiver<Event>,
) {
    while let Some(event) = events.recv().await {
        if let Some(reporter) = &*reporter.lock().unwrap()
            && let Some(problem) = describe_problem(&event)
        {
            reporter.emit("page_error", &problem);
        }
        let answer = gate.lock().unwrap().answer(&event);
        if let Some((method, params)) = answer {
            drop(cdp.send(Some(&session), method, params));
            continue;
        }
        let told = translate(&event, &topics.lock().unwrap());
        if let Some((name, data)) = told
            && let Some(reporter) = &*reporter.lock().unwrap()
        {
            reporter.emit(name, &json!({ "page": reporter.page, "data": data }));
            if name == "dialog" {
                continue;
            }
        }
        if event.method == "Page.javascriptDialogOpening" {
            // Nobody is there to answer, and an open dialog blocks the page.
            drop(cdp.send(Some(&session), "Page.handleJavaScriptDialog", json!({ "accept": false })));
            continue;
        }
        state.send_if_modified(|state| {
            let before = state.url.clone();
            let changed = apply(state, &event).unwrap_or(false);
            // Reported before anyone waiting on this state can answer, so replies never overtake it.
            // The same address again is a new document too.
            if (state.url != before || (changed && event.method == "Page.frameNavigated"))
                && let Some(reporter) = &*reporter.lock().unwrap()
            {
                reporter.emit("url", &json!({ "page": reporter.page, "url": state.url }));
            }
            changed
        });
    }
    state.send_modify(|state| state.closed = true);
}

/// Documents such as `about:blank` and `data:` have an origin that can store nothing.
fn is_opaque(origin: &str) -> bool {
    matches!(origin, "" | "null" | "://")
}

/// Applies one event; `None` when it carries nothing we follow.
fn apply(state: &mut State, event: &Event) -> Option<bool> {
    #[derive(Deserialize)]
    struct Navigated {
        frame: Frame,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Frame {
        id: String,
        url: String,
        #[serde(default)]
        url_fragment: String,
        security_origin: String,
    }
    #[derive(Deserialize)]
    struct Intercepted {
        data: Json,
    }
    #[derive(Deserialize)]
    struct Detached {
        reason: String,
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
    struct ContextCreated {
        context: Context,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Context {
        id: i64,
        name: String,
        aux_data: AuxData,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct AuxData {
        frame_id: String,
        is_default: bool,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct ContextDestroyed {
        execution_context_id: i64,
    }

    match event.method.as_str() {
        "Page.frameNavigated" => {
            let Navigated { frame } = event.parse().ok()?;
            if !is_opaque(&frame.security_origin) {
                state.origins.insert(frame.security_origin);
            }
            if frame.id != state.frame {
                return None;
            }
            state.url = frame.url + &frame.url_fragment;
            state.navigating = false;
        }
        "Input.dragIntercepted" => state.drag = Some(event.parse::<Intercepted>().ok()?.data),
        "Page.frameDetached" => {
            let Detached { reason } = event.parse().ok()?;
            state.has_foreign_frames |= reason == "swap";
        }
        "Runtime.executionContextCreated" => {
            let ContextCreated { context } = event.parse().ok()?;
            if context.aux_data.frame_id != state.frame {
                return None;
            }
            if context.aux_data.is_default {
                state.main = Some(context.id);
            } else if context.name == WORLD {
                state.injected = Some(context.id);
            }
        }
        "Runtime.executionContextDestroyed" => {
            let ContextDestroyed { execution_context_id: id } = event.parse().ok()?;
            state.main = state.main.filter(|current| *current != id);
            state.injected = state.injected.filter(|current| *current != id);
        }
        "Runtime.executionContextsCleared" => {
            state.main = None;
            state.injected = None;
        }
        method @ ("Page.navigatedWithinDocument"
        | "Page.frameStartedNavigating"
        | "Page.frameStoppedLoading"
        | "Page.lifecycleEvent") => {
            let details: InFrame = event.parse().ok()?;
            if details.frame_id != state.frame {
                return None;
            }
            match method {
                "Page.navigatedWithinDocument" => {
                    state.url = details.url;
                    state.navigating = false;
                }
                "Page.frameStartedNavigating" => {
                    state.navigating = !matches!(details.navigation_type.as_str(), "sameDocument" | "historySameDocument");
                }
                "Page.frameStoppedLoading" => state.navigating = false,
                _ => match details.name.as_str() {
                    "init" => {
                        state.loader = details.loader_id;
                        (state.dom_ready, state.loaded, state.idle) = (false, false, false);
                    }
                    "DOMContentLoaded" => state.dom_ready = true,
                    "load" => state.loaded = true,
                    "networkIdle" => state.idle = true,
                    _ => return None,
                },
            }
        }
        _ => return None,
    }
    Some(true)
}
