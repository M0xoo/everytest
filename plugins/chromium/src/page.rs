//! One browser tab: its live state, code running inside it, and real input.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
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
    keys,
};

const INJECTED: &str = include_str!("injected.js");
const WORLD: &str = "everytest";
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
struct State {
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
    state: watch::Sender<State>,
    reporter: Arc<Mutex<Option<Reporter>>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    #[default]
    Left,
    Middle,
    Right,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClickOptions {
    pub button: Button,
    pub click_count: u32,
    pub modifiers: Vec<String>,
}

impl Default for ClickOptions {
    fn default() -> Self {
        Self { button: Button::Left, click_count: 1, modifiers: Vec::new() }
    }
}

#[derive(Deserialize)]
struct Point {
    x: f64,
    y: f64,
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
        };
        let events = cdp.subscribe(&page.session);
        tokio::spawn(track(Arc::clone(cdp), page.session.clone(), page.state.clone(), Arc::clone(&page.reporter), events));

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
    async fn settle(&self, deadline: Instant) -> Result<()> {
        self.wait(deadline, || "the navigation this started did not commit".into(), |s| !s.navigating).await
    }

    async fn wait(&self, deadline: Instant, what: impl FnOnce() -> String, done: impl Fn(&State) -> bool) -> Result<()> {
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
        self.run(World::Page, function, json!([{ "value": argument }]), deadline)
            .await?
            .ok_or_else(|| PluginError::internal("the page navigated away while the script was running"))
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

    // --- input ---

    /// Clicks once the element can take it. The page checks where the press landed: if something
    /// moved in between, it swallows the click and we aim again.
    pub async fn click(&self, target: &RawValue, options: &ClickOptions, deadline: Instant) -> Result<()> {
        let modifiers = modifier_bits(&options.modifiers)?;
        loop {
            let point: Point = self.inject("aim", &target, deadline).await?;
            self.click_at(&point, options, modifiers).await?;
            if self.inject::<bool>("landed", &(), deadline).await? {
                return self.settle(deadline).await;
            }
        }
    }

    async fn click_at(&self, point: &Point, options: &ClickOptions, modifiers: u8) -> Result<()> {
        let button = match options.button {
            Button::Left => "left",
            Button::Middle => "middle",
            Button::Right => "right",
        };
        let mouse = |kind: &str, button: &str, count: u32| {
            self.send(
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": point.x, "y": point.y, "button": button, "clickCount": count, "modifiers": modifiers }),
            )
        };
        let mut sent = vec![mouse("mouseMoved", "none", 0)];
        for count in 1..=options.click_count {
            sent.push(mouse("mousePressed", button, count));
            sent.push(mouse("mouseReleased", button, count));
        }
        for reply in sent {
            reply.await?;
        }
        Ok(())
    }

    pub async fn hover(&self, target: &RawValue, deadline: Instant) -> Result<()> {
        let point: Point = self.inject("aim_hover", &target, deadline).await?;
        let moved = json!({ "type": "mouseMoved", "x": point.x, "y": point.y });
        self.send("Input.dispatchMouseEvent", moved).await.map(drop)
    }

    pub async fn fill(&self, target: &RawValue, text: &str, deadline: Instant) -> Result<()> {
        #[derive(Serialize)]
        struct Fill<'a> {
            target: &'a RawValue,
            text: &'a str,
        }
        // Inputs such as dates take a value directly; text is typed over the selection.
        if self.inject::<bool>("prepare_fill", &Fill { target, text }, deadline).await? {
            if text.is_empty() {
                self.press("Delete", deadline).await?;
            } else {
                self.insert_text(text).await?;
            }
        }
        Ok(())
    }

    pub async fn insert_text(&self, text: &str) -> Result<()> {
        self.send("Input.insertText", json!({ "text": text })).await.map(drop)
    }

    pub async fn press(&self, chord: &str, deadline: Instant) -> Result<()> {
        let (names, last) = keys::split_chord(chord);
        let modifiers = modifier_bits(&names)?;
        let mut key = keys::lookup(last).ok_or_else(|| PluginError::invalid(format!("unknown key `{last}`")))?;
        if modifiers & !keys::SHIFT != 0 {
            key.text = None;
        }
        let mut commands: Vec<&str> = Vec::new();
        if modifiers & (keys::META | keys::CONTROL) != 0 && key.key.eq_ignore_ascii_case("a") {
            commands.push("selectAll");
        }

        #[derive(Serialize)]
        struct KeyEvent<'a> {
            r#type: &'a str,
            modifiers: u8,
            #[serde(flatten)]
            key: &'a keys::Key,
            #[serde(skip_serializing_if = "<[_]>::is_empty")]
            commands: &'a [&'a str],
        }
        let down = if key.text.is_some() { "keyDown" } else { "rawKeyDown" };
        let pressed = self.send("Input.dispatchKeyEvent", KeyEvent { r#type: down, modifiers, key: &key, commands: &commands });
        key.text = None;
        let released = self.send("Input.dispatchKeyEvent", KeyEvent { r#type: "keyUp", modifiers, key: &key, commands: &[] });
        pressed.await?;
        released.await?;
        self.settle(deadline).await
    }

    pub async fn screenshot(&self, full_page: bool) -> Result<Json> {
        self.send("Page.captureScreenshot", json!({ "format": "png", "captureBeyondViewport": full_page })).await
    }
}

fn modifier_bits(names: &[impl AsRef<str>]) -> Result<u8> {
    names.iter().try_fold(0, |bits, name| {
        let name = name.as_ref();
        keys::modifier_bit(name).map(|bit| bits | bit).ok_or_else(|| PluginError::invalid(format!("unknown modifier `{name}`")))
    })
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
    mut events: mpsc::UnboundedReceiver<Event>,
) {
    while let Some(event) = events.recv().await {
        if let Some(reporter) = &*reporter.lock().unwrap()
            && let Some(problem) = describe_problem(&event)
        {
            reporter.emit("page_error", &problem);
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
