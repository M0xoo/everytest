//! One browser tab: opening, navigating and resetting it.

use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{Events, PluginError, Result, from_json, phases};
use everytest_web::{
    BINDING,
    params::{LoadState, Settings, Viewport},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue};
use tokio::{
    sync::{Mutex as AsyncMutex, watch},
    time::{Instant, sleep, timeout_at},
};

use crate::{
    cdp::{Cdp, ContextId, Pending, SESSION_GONE},
    input::Held,
    tab::{Frame, Reporter, State, Tab},
};

/// How long a page may stay busy once it is loaded.
const START_UP_TIMEOUT: Duration = Duration::from_millis(200);
/// How long a window that was opened may take to get the document it was opened for, before it gets another one.
const FIRST_DOCUMENT_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Page {
    pub target: String,
    pub tab: Arc<Tab>,
    held: Mutex<Held>,
    /// What the test added to run in new documents.
    init_scripts: Mutex<Vec<String>>,
    /// How many dots a pixel has, and whether it is that of a phone or tablet.
    screen: Mutex<(f64, bool)>,
    /// The size it was given.
    viewport: Mutex<Option<(f64, f64)>>,
    is_touched: AtomicBool,
    /// What it was given before anyone asked for it.
    pub guessed: Mutex<Settings>,
    has_binding: AtomicBool,
    /// It was opened by somebody else, who may have it load something.
    is_opened: AtomicBool,
    /// The test ran a script of its own, which may have begun something.
    pub has_run_script: AtomicBool,
    /// The frame that was loaded and when, until something looks at the page.
    loaded: AsyncMutex<Option<(String, Instant)>>,
    /// When the last input began, and what tells that it is over.
    pub last_input: Mutex<Option<(Instant, watch::Receiver<()>)>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attached {
    session_id: String,
}

impl Page {
    /// Opens a tab in `context` with our script installed in every document it will load.
    pub async fn open(cdp: &Arc<Cdp>, context: &ContextId) -> Result<Self> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Created {
            target_id: String,
        }
        cdp.expect_tab();
        let created: Result<Created> =
            cdp.request(None, "Target.createTarget", context.of(json!({ "url": "about:blank" }))).await;
        // The browser attaches us to new tabs before it says that they are there.
        let session = cdp.take_tab(created.as_ref().ok().map(|created| created.target_id.as_str()));
        let created = created?;
        let session = match session {
            Some(session) => session,
            None => {
                let asked = json!({ "targetId": created.target_id, "flatten": true });
                cdp.request::<Attached>(None, "Target.attachToTarget", asked).await?.session_id
            }
        };
        let tab = Tab::follow(cdp, &created.target_id, session).await?;
        Ok(Self::of(created.target_id, tab))
    }

    /// A tab that a page opened, which waits for [`Self::begin`].
    pub fn waiting(cdp: &Arc<Cdp>, target: String, session: String) -> Self {
        let tab = Tab::hold(cdp, &target, session);
        Self { is_opened: true.into(), ..Self::of(target, tab) }
    }

    /// A tab that was there before us.
    pub async fn old(cdp: &Arc<Cdp>, target: String, session: String) -> Result<Self> {
        let tab = Tab::meet(cdp, &target, session).await?;
        Ok(Self::of(target, tab))
    }

    /// Stands for a service worker, which runs scripts without a document. It waits until it is let go.
    pub fn service(cdp: &Arc<Cdp>, target: String, session: String, url: String) -> Self {
        let page = Self::waiting(cdp, target, session);
        page.tab.state.send_modify(|state| {
            state.is_service = true;
            state.main_mut().url = url;
        });
        page
    }

    fn of(target: String, tab: Arc<Tab>) -> Self {
        Self {
            target,
            tab,
            held: Mutex::default(),
            init_scripts: Mutex::default(),
            screen: Mutex::new((1.0, false)),
            viewport: Mutex::default(),
            is_touched: AtomicBool::default(),
            guessed: Mutex::default(),
            has_binding: AtomicBool::default(),
            is_opened: AtomicBool::default(),
            has_run_script: AtomicBool::default(),
            loaded: AsyncMutex::default(),
            last_input: Mutex::default(),
        }
    }

    /// Lets the page load what it was opened for, and answers whether it is still there when that begins to show.
    pub async fn begin(&self, deadline: Instant) -> Result<bool> {
        let mut state = self.tab.state.subscribe();
        self.tab.let_go();
        let begun = state.wait_for(|state| state.closed || !state.main().url.is_empty());
        let begun = timeout_at(deadline, begun).await.map_err(|_| PluginError::timeout("the new page did not load"))?;
        Ok(begun.is_ok_and(|state| !state.closed))
    }

    /// Reports address changes, console errors and uncaught exceptions from here on.
    pub fn report_to(&self, events: Events, page: u64) {
        *self.tab.reporter.lock().unwrap() = Some(Reporter { events, page });
    }

    /// Makes the page this big, on the screen it was given with [`Self::set_screen`].
    pub fn set_viewport(&self, viewport: &Viewport, screen: Option<&Viewport>) -> Pending {
        let (scale, is_mobile) = *self.screen.lock().unwrap();
        let Viewport { width, height } = viewport;
        *self.viewport.lock().unwrap() = Some((f64::from(*width), f64::from(*height)));
        let screen = screen.unwrap_or(viewport);
        let kind = if is_mobile && height >= width { "portraitPrimary" } else { "landscapePrimary" };
        let metrics = json!({
            "width": width, "height": height, "deviceScaleFactor": scale, "mobile": is_mobile,
            "screenWidth": screen.width, "screenHeight": screen.height,
            "screenOrientation": { "type": kind, "angle": if is_mobile && height < width { 90 } else { 0 } },
        });
        self.send("Emulation.setDeviceMetricsOverride", metrics)
    }

    pub fn set_screen(&self, scale: f64, is_mobile: bool) {
        *self.screen.lock().unwrap() = (scale, is_mobile);
    }

    pub fn viewport(&self) -> Option<(f64, f64)> {
        *self.viewport.lock().unwrap()
    }

    /// How many dots a pixel has.
    pub fn dots(&self) -> f64 {
        self.screen.lock().unwrap().0
    }

    pub fn is_touched(&self) -> bool {
        self.is_touched.load(Ordering::Relaxed)
    }

    pub fn set_touched(&self) {
        self.is_touched.store(true, Ordering::Relaxed);
    }

    pub fn send(&self, method: &str, params: impl Serialize) -> Pending {
        self.tab.send(method, params)
    }

    /// Sends a command that concerns more than this tab.
    pub async fn browser(&self, method: &str, params: impl Serialize) -> Result<()> {
        self.tab.cdp.send(None, method, params).await.map(drop)
    }

    /// Opens another connection to the tab, or to the whole browser, for a test that speaks the browser's own protocol.
    pub async fn attach(&self, to_browser: bool) -> Result<String> {
        let cdp = &self.tab.cdp;
        let Attached { session_id } = if to_browser {
            cdp.request(None, "Target.attachToBrowserTarget", json!({})).await?
        } else {
            let asked = json!({ "targetId": self.target, "flatten": true });
            cdp.request(None, "Target.attachToTarget", asked).await?
        };
        let mut events = cdp.subscribe(&session_id);
        let tab = Arc::clone(&self.tab);
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                tab.report("cdp", &event.describe());
            }
        });
        Ok(session_id)
    }

    pub async fn detach(&self, session: &str) -> Result<()> {
        self.tab.cdp.unsubscribe(session);
        self.browser("Target.detachFromTarget", json!({ "sessionId": session })).await
    }

    pub fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap()
    }

    pub fn url(&self) -> String {
        self.tab.state.borrow().main().url.clone()
    }

    /// Whether it stands for a service worker.
    pub fn is_service(&self) -> bool {
        self.tab.state.borrow().is_service
    }

    pub fn is_closed(&self) -> bool {
        self.tab.state.borrow().closed
    }

    /// The frames in it right now with those they are in, the main one without any.
    pub fn frames(&self) -> Vec<(String, Option<String>)> {
        self.tab.state.borrow().frames.iter().map(|(id, frame)| (id.clone(), frame.parent.clone())).collect()
    }

    pub async fn close(&self) -> Result<()> {
        self.tab.state.send_modify(|state| state.closed = true);
        self.tab.cdp.unsubscribe(&self.tab.session);
        self.tab.cdp.send(None, "Target.closeTarget", json!({ "targetId": self.target })).await.map(drop)
    }

    /// Makes this the blank tab it was when opened. `false` when a trace of its use could remain.
    pub async fn reset(&self, context: &ContextId, deadline: Instant) -> Result<bool> {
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
        if self.tab.cdp.keeps_cache.load(Ordering::Relaxed) {
            return Ok(false);
        }
        *self.tab.reporter.lock().unwrap() = None;
        let targets: Targets = self.tab.cdp.request(None, "Target.getTargets", json!({})).await?;
        let of_context = |target: &&Target| target.r#type == "page" && target.browser_context_id == context.0;
        if targets.target_infos.iter().filter(of_context).count() != 1 {
            return Ok(false);
        }

        self.tab.forget_commands();
        self.stop_watching().await?;
        let init_scripts = std::mem::take(&mut *self.init_scripts.lock().unwrap());
        for identifier in init_scripts {
            self.send("Page.removeScriptToEvaluateOnNewDocument", json!({ "identifier": identifier })).await?;
        }
        // Leaving first, so that nothing the page does on its way out survives.
        self.inject::<()>("leave", &(), deadline).await?;
        self.goto(&self.root(), "about:blank", None, LoadState::Load, deadline).await?;
        self.start_up().await;
        let origins = {
            let state = self.tab.state.borrow();
            if state.closed || state.had_foreign_frames {
                return Ok(false);
            }
            state.origins.clone()
        };

        let cache = self.send("Network.clearBrowserCache", json!({}));
        let mut cleanup = vec![
            self.tab.cdp.send(None, "Storage.clearCookies", context.of(json!({}))),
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
        let Ok(emptied) = timeout_at(deadline, cache).await else {
            self.tab.cdp.keeps_cache.store(true, Ordering::Relaxed);
            return Ok(false);
        };
        emptied?;
        for reply in cleanup {
            timeout_at(deadline, reply).await.map_err(|_| PluginError::timeout("the tab could not be reset"))??;
        }
        self.tab.state.send_modify(|state| state.origins.clear());
        Ok(true)
    }

    // --- navigation ---

    pub async fn goto(&self, frame: &str, url: &str, referrer: Option<&str>, until: LoadState, deadline: Instant) -> Result<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Navigated {
            loader_id: Option<String>,
            error_text: Option<String>,
        }
        if self.is_opened.swap(false, Ordering::Relaxed) {
            self.let_open(deadline.min(Instant::now() + FIRST_DOCUMENT_TIMEOUT)).await;
        }
        if matches!(until, LoadState::Load | LoadState::NetworkIdle) {
            self.tab.follow_requests().await?;
        }
        let is_bare = ["localhost", "127.0.0.1"].iter().any(|host| url.starts_with(host));
        let url = &if is_bare { format!("http://{url}") } else { url.to_owned() };
        let before = self.tab.state.borrow().frames.get(frame).map(|frame| frame.loader.clone());
        let mut wanted = json!({ "url": url, "frameId": frame });
        if let Some(referrer) = referrer {
            wanted["referrer"] = referrer.into();
            wanted["referrerPolicy"] = "unsafeUrl".into();
        }
        let asked = self.tab.send_to(frame, "Page.navigate", wanted);
        let reply = match timeout_at(deadline, asked).await {
            Err(_) => return Err(PluginError::timeout(format!("{url} did not answer"))),
            // The frame moved to another process, which its old one cannot tell about.
            Ok(Err(error)) if error.message.contains(SESSION_GONE) => {
                let is_there = |state: &State| match state.frames.get(frame) {
                    Some(frame) => before.as_ref() != Some(&frame.loader) && frame.reached(until),
                    None => true,
                };
                return self.wait(deadline, || format!("{url} did not finish loading"), is_there).await;
            }
            Ok(reply) => reply?,
        };
        let navigated: Navigated = from_json(Some(&*reply))?;
        if let Some(error) = navigated.error_text {
            return Err(PluginError::internal(format!("{error} at {url}")));
        }
        // Without a loader the document stayed the same, as when only the hash changed.
        let Some(loader) = navigated.loader_id else { return Ok(()) };
        let is_there = |state: &State| match state.frames.get(frame) {
            Some(frame) => frame.loader == loader && frame.reached(until),
            None => true,
        };
        self.wait(deadline, || format!("{url} did not finish loading"), is_there).await?;
        self.note_loaded(frame, until).await;
        Ok(())
    }

    /// Lets a window get its first document. Chromium crashes when another one takes its place before that.
    async fn let_open(&self, deadline: Instant) {
        // Once the page answers, it is known whether something is on its way.
        let _ = timeout_at(deadline, self.send("Page.getFrameTree", json!({}))).await;
        let _ = self.wait(deadline, String::new, |state| !state.main().navigating).await;
    }

    async fn note_loaded(&self, frame: &str, until: LoadState) {
        if matches!(until, LoadState::Load | LoadState::NetworkIdle) {
            *self.loaded.lock().await = Some((frame.to_owned(), Instant::now()));
        }
    }

    /// Lets a page that was loaded run the scripts that bring it to life, which a person would not be ahead of either.
    /// It had the time since then for that. Answers how long it took.
    pub async fn start_up(&self) -> Duration {
        let mut loaded = self.loaded.lock().await;
        let Some((frame, since)) = loaded.take() else { return Duration::ZERO };
        let began = Instant::now();
        // One that stays busy is taken as it is.
        let limit = |times: u32| since + START_UP_TIMEOUT * times;
        let idle = |limit: Instant| self.inject_in::<()>(&frame, "idle", RawValue::NULL, limit);
        if began < limit(1) {
            let _ = idle(limit(1)).await;
        }
        // Often what brings it to life is asked for only once it has loaded.
        let is_waiting = |state: &State| state.frames.get(&frame).is_some_and(Frame::waits_for_scripts);
        if Instant::now() < limit(2) && is_waiting(&self.tab.state.borrow()) {
            let _ = self.wait(limit(2), String::new, |state| !is_waiting(state)).await;
            let _ = idle(limit(3)).await;
        }
        phases::note(phases::NOTICE, Some("a quiet moment".to_owned()), began, began.elapsed());
        began.elapsed()
    }

    pub async fn reload(&self, until: LoadState, deadline: Instant) -> Result<()> {
        let before = loop {
            let before = self.tab.state.borrow().main().loader.clone();
            match self.send("Page.reload", json!({})).await {
                // The page is about to be replaced by the next one, which can be reloaded.
                Err(error) if error.message.contains("Not attached to an active page") && Instant::now() < deadline => {
                    sleep(Duration::from_millis(10)).await;
                }
                sent => break sent.map(|_| before)?,
            }
        };
        self.wait(
            deadline,
            || "the page did not finish reloading".into(),
            |s| s.main().loader != before && s.main().reached(until),
        )
        .await?;
        self.note_loaded(&self.root(), until).await;
        Ok(())
    }

    /// Moves through history; `false` when there is nowhere to go.
    pub async fn traverse(&self, delta: i64, until: LoadState, deadline: Instant) -> Result<bool> {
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
        self.wait(
            deadline,
            || format!("history did not reach {}", entry.url),
            |s| s.main().url == entry.url && s.main().reached(until),
        )
        .await?;
        Ok(true)
    }

    pub async fn wait_for_load(&self, frame: &str, until: LoadState, deadline: Instant) -> Result<()> {
        if matches!(until, LoadState::Load | LoadState::NetworkIdle) {
            self.tab.follow_requests().await?;
        }
        let is_there = |state: &State| state.frames.get(frame).is_none_or(|frame| !frame.navigating && frame.reached(until));
        self.wait(deadline, || format!("the page did not reach {until:?}"), is_there).await
    }

    /// Lets a navigation that the last action, in `frame`, started commit, so the next one sees the new page.
    pub async fn settle(&self, frame: &str, deadline: Instant) -> Result<()> {
        let is_settled =
            |state: &State| !state.main().navigating && state.frames.get(frame).is_none_or(|frame| !frame.navigating);
        let settled = self.wait(deadline, || "the navigation this started did not commit".into(), is_settled);
        phases::spend(phases::LOAD, settled).await
    }

    pub async fn wait(&self, deadline: Instant, what: impl FnOnce() -> String, done: impl Fn(&State) -> bool) -> Result<()> {
        let mut state = self.tab.state.subscribe();
        loop {
            // Nothing tells that a time without requests is over.
            let quiet_at = {
                let state = state.borrow_and_update();
                if state.crashed {
                    return Err(PluginError::closed("the page crashed"));
                }
                if state.closed {
                    return Err(PluginError::closed("the page is closed"));
                }
                if done(&state) {
                    return Ok(());
                }
                state.quiet_at()
            };
            let until = quiet_at.map_or(deadline, |at| at.min(deadline));
            match timeout_at(until, state.changed()).await {
                Err(_) if until == deadline => return Err(PluginError::timeout(what())),
                Err(_) => self.tab.state.send_modify(State::pass_time),
                Ok(Err(_)) => return Err(PluginError::closed("the page is closed")),
                Ok(Ok(())) => {}
            }
        }
    }

    /// Runs `source` in every document from here on, before the page's own scripts.
    pub async fn add_init_script(&self, source: &str) -> Result<()> {
        self.add_script(json!({ "source": source })).await
    }

    /// Like [`Self::add_init_script`], also in the documents that are there. The script can reach the test.
    pub async fn expose(&self, source: &str) -> Result<()> {
        if !self.has_binding.swap(true, Ordering::Relaxed) {
            self.tab.add_to_all("Runtime.addBinding", json!({ "name": BINDING })).await?;
        }
        self.add_script(json!({ "source": source, "runImmediately": true })).await
    }

    async fn add_script(&self, script: serde_json::Value) -> Result<()> {
        #[derive(Deserialize)]
        struct Added {
            identifier: String,
        }
        let added = self.tab.add_to_all("Page.addScriptToEvaluateOnNewDocument", script).await?;
        // A page that waits answers nothing, and is not reset either.
        let added: Option<Added> = from_json(Some(&*added))?;
        self.init_scripts.lock().unwrap().extend(added.map(|added| added.identifier));
        Ok(())
    }
}
