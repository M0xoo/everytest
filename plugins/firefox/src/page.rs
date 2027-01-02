//! One page, which has a window of its own: Firefox hardly draws tabs that are not in front.

use std::{
    borrow::Cow,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{ErrorCode, PluginError, Result};
use everytest_web::params::{LoadState, Media, Viewport};
use serde::Deserialize;
use serde_json::{Map, Value, json, value::RawValue};
use tokio::{
    sync::{OnceCell, watch},
    time::{Instant, sleep_until, timeout_at},
};

use crate::{
    bidi::{Bidi, Pending},
    browser::CHANNEL,
    input::Held,
    settings::{AS_IT_WAS, forced},
    tab::{State, Tab, World},
};

/// How long a page may stay busy once it is loaded.
const START_UP_TIMEOUT: Duration = Duration::from_millis(200);
/// How long nothing may be asked of the network before a page counts as idle.
const QUIET: Duration = Duration::from_millis(500);
/// The next document that a frame loads is told that somebody followed a link there.
const COME_FROM: &str = "(page, [frame, referrer]) => {
    const { NavigableManager } = ChromeUtils.importESModule('chrome://remote/content/shared/NavigableManager.sys.mjs');
    const referrerInfo = Cc['@mozilla.org/referrer-info;1'].createInstance(Ci.nsIReferrerInfo);
    referrerInfo.init(Ci.nsIReferrerInfo.UNSAFE_URL, true, Services.io.newURI(referrer));
    const shown = NavigableManager.getBrowsingContextById(frame);
    shown.loadURI = function (url, options) {
        delete this.loadURI;
        this.loadURI(url, { ...options, referrerInfo });
    };
}";
/// No two files that are on their way have the same name.
const CANCEL: &str = "async (page, name) => {
  const { Downloads } = ChromeUtils.importESModule('resource://gre/modules/Downloads.sys.mjs');
  const all = await (await Downloads.getList(Downloads.ALL)).getAll();
  const download = all.find(({ stopped, target }) => !stopped && PathUtils.filename(target.path) === name);
  await download?.finalize(true);
  if (download) await IOUtils.remove(download.target.path, { ignoreAbsent: true });
}";

pub struct Page {
    pub tab: Arc<Tab>,
    held: Mutex<Held>,
    pub viewport: Mutex<Option<Viewport>>,
    /// How many dots a pixel has.
    pub dots: Mutex<f64>,
    /// What it is made to believe of the media it is shown on.
    pub forced: Mutex<Map<String, Value>>,
    pub java_script_disabled: AtomicBool,
    /// Whether it is a window that has yet to ask for its document.
    waits: AtomicBool,
    /// The test ran a script of its own, which may have begun something.
    pub has_run_script: AtomicBool,
    /// When the last input began, and what tells that it is over.
    pub last_input: Mutex<Option<(Instant, watch::Receiver<()>)>>,
    /// The browser's own window around the page.
    chrome: OnceCell<String>,
}

#[derive(Deserialize)]
pub struct Tree {
    pub contexts: Vec<Context>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Context {
    pub context: String,
    client_window: String,
}

impl Page {
    /// Opens a page in the user context `user`: in the window of the page `beside`, which takes far less than one of its own.
    /// Only one page of a window can be seen, and Firefox hardly ever draws the others.
    pub async fn open(bidi: &Arc<Bidi>, user: &str, beside: Option<&str>) -> Result<Self> {
        let mut asked = json!({ "type": "window", "userContext": user });
        if let Some(beside) = beside {
            (asked["type"], asked["referenceContext"]) = ("tab".into(), beside.into());
        }
        let page = Self::of(bidi.create(asked).await?);
        if beside.is_some() {
            page.chrome(AS_IT_WAS, &Value::Null).await?;
        }
        page.make_room().await?;
        Ok(page)
    }

    /// The window of a page that another opened, which waits for [`Self::let_load`].
    pub fn opened(tab: Arc<Tab>) -> Self {
        Self { waits: AtomicBool::new(true), ..Self::of(tab) }
    }

    fn of(tab: Arc<Tab>) -> Self {
        Self {
            tab,
            held: Mutex::default(),
            viewport: Mutex::default(),
            dots: Mutex::new(1.0),
            forced: Mutex::new(forced(&Media::default())),
            java_script_disabled: AtomicBool::default(),
            waits: AtomicBool::default(),
            has_run_script: AtomicBool::default(),
            last_input: Mutex::default(),
            chrome: OnceCell::new(),
        }
    }

    /// Sends a command about the page as a whole.
    pub fn send(&self, method: &str, mut params: Value) -> Pending {
        params["context"] = self.tab.root.as_str().into();
        self.tab.bidi.send(method, params)
    }

    pub fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap()
    }

    /// The id of the main frame.
    pub fn root(&self) -> String {
        self.tab.root.clone()
    }

    pub fn url(&self) -> String {
        self.tab.state.borrow().main().url.clone()
    }

    /// Answers whether a page that another opened is still there when it begins to show something.
    pub async fn begin(&self, deadline: Instant) -> Result<bool> {
        let mut state = self.tab.state.subscribe();
        let begun = state.wait_for(|state| state.is_closed || state.main().has(World::Page));
        let begun = timeout_at(deadline, begun).await.map_err(|_| PluginError::timeout("the new page did not load"))?;
        Ok(begun.is_ok_and(|state| !state.is_closed))
    }

    /// Lets a window that a page opened ask for its document, for which [`crate::browser::HOLD`] has it wait.
    pub async fn let_load(&self) -> Result<()> {
        self.waits.store(false, Ordering::Relaxed);
        let ready = "(page) => Services.obs.notifyObservers(null, 'everytest-ready', String(page.browserId))";
        match self.make_room().await.and(self.chrome(ready, &Value::Null).await.map(drop)) {
            // Some are only there until a download starts.
            Err(_) if self.tab.state.borrow().is_closed => Ok(()),
            done => done,
        }
    }

    pub async fn close(&self) -> Result<()> {
        self.tab.state.send_modify(|state| state.is_closed = true);
        self.send("browsingContext.close", json!({})).await.map(drop)
    }

    /// Runs `function` in the browser's own window, for what the protocol has no words for. It is given the page as the
    /// browser itself knows it, then `argument`.
    pub async fn chrome(&self, function: &str, argument: &Value) -> Result<Value> {
        let window = self.chrome.get_or_try_init(|| async {
            let bidi = &self.tab.bidi;
            let ours: Tree = bidi.request("browsingContext.getTree", json!({ "root": self.tab.root, "maxDepth": 0 })).await?;
            let all: Tree = bidi.request("browsingContext.getTree", json!({ "moz:scope": "chrome", "maxDepth": 0 })).await?;
            let ours = ours.contexts.into_iter().next().map(|context| context.client_window);
            let around = all.contexts.into_iter().find(|window| Some(&window.client_window) == ours.as_ref());
            around.map(|window| window.context).ok_or_else(|| PluginError::internal("the page has no window"))
        });
        let declaration = format!(
            "async (given) => {{ return await ({function})(gBrowser.selectedBrowser.browsingContext, JSON.parse(given)); }}"
        );
        let call = json!({
            "functionDeclaration": declaration, "awaitPromise": true, "target": { "context": window.await? },
            "arguments": [{ "type": "string", "value": argument.to_string() }],
        });
        let mut answer: Value = self.tab.bidi.request("script.callFunction", call).await?;
        match answer["exceptionDetails"]["text"].as_str() {
            Some(problem) => Err(PluginError::internal(problem)),
            None => Ok(answer["result"]["value"].take()),
        }
    }

    // --- navigation ---

    pub async fn goto(&self, frame: &str, url: &str, referrer: Option<&str>, until: LoadState, deadline: Instant) -> Result<()> {
        let is_near = url.starts_with("localhost") || url.starts_with("127.0.0.1");
        let url = &*if is_near { Cow::from(format!("http://{url}")) } else { Cow::from(url) };
        let (scheme, rest) = url.split_once(':').unwrap_or_default();
        if matches!(scheme, "chrome" | "resource") || scheme == "about" && rest != "blank" {
            return Err(PluginError::invalid(format!("{url} is a page of the browser itself, which tests cannot open")));
        }
        if let Some(referrer) = referrer {
            self.chrome(COME_FROM, &json!([frame, referrer])).await?;
        }
        let before = self.tab.state.borrow().frames.get(frame).map(|frame| frame.loader.clone());
        let asked =
            self.tab.bidi.send("browsingContext.navigate", json!({ "context": frame, "url": url, "wait": readiness(until) }));
        let committed = async {
            let is_there = |state: &State| state.frames.get(frame).map(|frame| &frame.loader) != before.as_ref();
            match until {
                LoadState::Commit => self.wait(deadline, || format!("{url} did not answer"), is_there).await,
                _ => std::future::pending().await,
            }
        };
        tokio::select! {
            biased;
            reply = timeout_at(deadline, asked) => {
                let reply = reply.map_err(|_| PluginError::timeout(format!("{url} did not finish loading")))?;
                reply.map_err(|error| PluginError { message: format!("{} at {url}", error.message), ..error })?;
            }
            committed = committed => committed?,
        }
        self.start_up(frame, until, deadline).await
    }

    /// Lets a page that was loaded run the scripts that bring it to life, which a person would not be ahead of either.
    async fn start_up(&self, frame: &str, until: LoadState, deadline: Instant) -> Result<()> {
        if until == LoadState::NetworkIdle {
            self.wait_for_quiet(deadline).await?;
        }
        if matches!(until, LoadState::Load | LoadState::NetworkIdle) {
            let deadline = Instant::now() + START_UP_TIMEOUT;
            // One that stays busy is taken as it is.
            let _: Result<Option<()>> = self.inject_in(frame, "idle", RawValue::NULL, deadline).await;
        }
        Ok(())
    }

    async fn wait_for_quiet(&self, deadline: Instant) -> Result<()> {
        let mut state = self.tab.state.subscribe();
        let late = |_| PluginError::timeout("the network did not become idle");
        loop {
            let quiet_since = {
                let state = timeout_at(deadline, state.wait_for(|state| state.is_closed || state.requests.is_empty()));
                let state = state.await.map_err(late)?.map_err(PluginError::internal)?;
                if state.is_closed {
                    return Err(PluginError::closed("the page is closed"));
                }
                state.quiet_since
            };
            let Some(quiet_since) = quiet_since else { return Ok(()) };
            timeout_at(deadline, sleep_until(quiet_since + QUIET)).await.map_err(late)?;
            let state = self.tab.state.borrow();
            if state.requests.is_empty() && state.quiet_since == Some(quiet_since) {
                return Ok(());
            }
        }
    }

    pub async fn reload(&self, until: LoadState, deadline: Instant) -> Result<()> {
        let asked = self.send("browsingContext.reload", json!({ "wait": readiness(until) }));
        timeout_at(deadline, asked).await.map_err(|_| PluginError::timeout("the page did not finish reloading"))??;
        self.start_up(&self.tab.root, until, deadline).await
    }

    /// Moves through history; `false` when there is nowhere to go.
    pub async fn traverse(&self, delta: i64, until: LoadState, deadline: Instant) -> Result<bool> {
        let before = self.tab.state.borrow().moves;
        match self.send("browsingContext.traverseHistory", json!({ "delta": delta })).await {
            Err(error) if error.message.starts_with("no such history entry") => return Ok(false),
            outcome => outcome?,
        };
        let is_there = |state: &State| state.moves != before && state.main().navigating.is_none() && state.main().reached(until);
        self.wait(deadline, || "history did not move".into(), is_there).await?;
        Ok(true)
    }

    pub async fn wait_for_load(&self, frame: &str, until: LoadState, deadline: Instant) -> Result<()> {
        let is_there =
            |state: &State| state.frames.get(frame).is_none_or(|frame| frame.navigating.is_none() && frame.reached(until));
        let late = || format!("the page did not reach {until:?}");
        loop {
            self.wait(deadline, late, is_there).await?;
            if until == LoadState::Commit || !self.tab.state.borrow().frames.contains_key(frame) {
                return Ok(());
            }
            // Documents that a script writes load without a word about it.
            match self.loaded(frame, until, deadline).await {
                Ok(None) => {}
                Err(error) if error.code == ErrorCode::Timeout => return Err(PluginError::timeout(late())),
                loaded => break loaded.map(drop)?,
            }
        }
        if until == LoadState::NetworkIdle { self.wait_for_quiet(deadline).await } else { Ok(()) }
    }

    /// Lets a navigation that the last action, in `frame`, started commit, so the next one sees the new page.
    pub async fn settle(&self, frame: &str, deadline: Instant) -> Result<()> {
        let is_settled = |state: &State| {
            state.main().navigating.is_none() && state.frames.get(frame).is_none_or(|frame| frame.navigating.is_none())
        };
        self.wait(deadline, || "the navigation this started did not commit".into(), is_settled).await
    }

    pub async fn wait(&self, deadline: Instant, what: impl FnOnce() -> String, done: impl Fn(&State) -> bool) -> Result<()> {
        let mut state = self.tab.state.subscribe();
        match timeout_at(deadline, state.wait_for(|state| state.is_closed || done(state))).await {
            Err(_) => Err(PluginError::timeout(what())),
            Ok(Ok(state)) if !state.is_closed => Ok(()),
            Ok(_) => Err(PluginError::closed("the page is closed")),
        }
    }

    pub async fn cancel_download(&self, id: &str) -> Result<()> {
        let Some(name) = self.tab.state.borrow().downloads.get(id).cloned() else { return Ok(()) };
        self.chrome(CANCEL, &name.into()).await.map(drop)
    }

    /// Makes the current document the only one in the history.
    pub async fn forget_history(&self) -> Result<()> {
        let purge =
            "({ sessionHistory }) => { if (sessionHistory.count > 1) sessionHistory.purgeHistory(sessionHistory.count - 1); }";
        self.chrome(purge, &Value::Null).await.map(drop)
    }

    /// Runs `source` in every document from here on, before the page's own scripts.
    pub async fn add_init_script(&self, source: &str) -> Result<()> {
        let script = format!("() => {{ {} }}", as_script(source));
        self.add_script(&script, json!([])).await?;
        if self.waits.load(Ordering::Relaxed) {
            // A page of the same site takes over the window of the empty document, for which Firefox runs no scripts again.
            self.run_now(&script, &json!([])).await?;
        }
        Ok(())
    }

    /// Like [`Self::add_init_script`], also in the documents that are there. The script can reach the test.
    pub async fn expose(&self, source: &str) -> Result<()> {
        // Every script has a way of its own to reach us, and the last one is as good as the first.
        let script =
            format!("(tell) => {{ globalThis.{} = (text) => tell(text); {} }}", everytest_web::BINDING, as_script(source));
        let channel = json!([{ "type": "channel", "value": { "channel": format!("{CHANNEL} call") } }]);
        self.add_script(&script, channel.clone()).await?;
        self.run_now(&script, &channel).await
    }

    /// Runs `script` in the documents that are there.
    async fn run_now(&self, script: &str, arguments: &Value) -> Result<()> {
        let frames: Vec<String> = self.tab.state.borrow().frames.keys().cloned().collect();
        for frame in frames {
            let call = json!({
                "functionDeclaration": script, "arguments": arguments, "awaitPromise": false, "target": { "context": frame },
            });
            match self.tab.bidi.send("script.callFunction", call).await {
                Err(error) if !crate::bidi::is_gone(&error) => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    async fn add_script(&self, function: &str, arguments: Value) -> Result<()> {
        let script = json!({ "functionDeclaration": function, "arguments": arguments, "contexts": [self.tab.root] });
        self.tab.bidi.send("script.addPreloadScript", script).await.map(drop)
    }
}

/// `source` as a script of its own, whose variables other scripts see. Where a page forbids that, they stay inside.
fn as_script(source: &str) -> String {
    let text = Value::from(source);
    format!("try {{ (0, eval)({text}); }} catch (error) {{ if (!(error instanceof EvalError)) throw error;\n{source}\n}}")
}

fn readiness(until: LoadState) -> &'static str {
    match until {
        LoadState::Commit | LoadState::DomContentLoaded => "interactive",
        LoadState::Load | LoadState::NetworkIdle => "complete",
    }
}
