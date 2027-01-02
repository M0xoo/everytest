//! One page, in a window of its own that nobody sees.

use std::{
    borrow::Cow,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use everytest_plugin_sdk::{ErrorCode, PluginError, Result};
use everytest_web::params::{LoadState, Viewport};
use serde_json::{Value, json, value::RawValue};
use tokio::{
    sync::{Mutex as Turns, watch},
    time::{Instant, sleep_until, timeout_at},
};

use crate::{
    browser::Browser,
    host::{Ask, Number},
    input::Held,
    inspector::is_gone,
    tab::{ROOT, State, Tab, World},
};

/// How long a page may stay busy once it is loaded.
const START_UP_TIMEOUT: Duration = Duration::from_millis(200);
/// How long nothing may be asked of the network before a page counts as idle.
const QUIET: Duration = Duration::from_millis(500);

pub struct Page {
    pub tab: Arc<Tab>,
    browser: Arc<Browser>,
    /// What the host calls it.
    pub number: Number,
    held: Mutex<Held>,
    pub viewport: Mutex<Option<Viewport>>,
    /// How many dots a pixel has.
    pub dots: u32,
    /// What every new document runs before its own scripts.
    scripts: Mutex<Vec<String>>,
    /// Whether another page opened it and it has yet to ask for its document.
    waits: AtomicBool,
    /// The test ran a script of its own, which may have begun something.
    pub has_run_script: AtomicBool,
    /// When the last input began, and what tells that it is over.
    pub last_input: Mutex<Option<(Instant, watch::Receiver<()>)>>,
    /// Elements go from one world of scripts to another one at a time.
    pub carrying: Turns<()>,
}

impl Page {
    pub async fn open(browser: &Arc<Browser>) -> Result<Self> {
        let number = browser.ask(&Ask::Open).await?.ok_or_else(|| PluginError::internal("the host opened no page"))?;
        let page = Self::join(browser, number, false).await?;
        page.goto(ROOT, "about:blank", None, LoadState::Load, Instant::now() + Duration::from_secs(30)).await?;
        page.ask(Ask::KeepHistory { page: number }).await?;
        Ok(page)
    }

    /// Takes in the page that the host calls `number`, which [`Self::let_load`] lets go on if it `waits`.
    pub async fn join(browser: &Arc<Browser>, number: Number, waits: bool) -> Result<Self> {
        let path = browser.next_path().await?;
        let tab = Tab::open(&browser.place, &path).await?;
        browser.follow(number, &tab);
        Ok(Self {
            tab,
            browser: Arc::clone(browser),
            number,
            held: Mutex::default(),
            viewport: Mutex::default(),
            dots: browser.dots,
            scripts: Mutex::default(),
            waits: AtomicBool::new(waits),
            has_run_script: AtomicBool::default(),
            last_input: Mutex::default(),
            carrying: Turns::default(),
        })
    }

    pub async fn ask(&self, ask: Ask) -> Result<()> {
        self.browser.ask(&ask).await.map(drop)
    }

    pub fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap()
    }

    /// The id of the main frame.
    pub fn root(&self) -> String {
        ROOT.to_owned()
    }

    pub fn url(&self) -> String {
        self.tab.state.borrow().main().url.clone()
    }

    /// Answers whether a page that another opened is still there when it begins to show something.
    pub async fn begin(&self, deadline: Instant) -> Result<bool> {
        let mut state = self.tab.state.subscribe();
        let begun = state.wait_for(|state| state.is_closed || state.main().scope(World::Page).is_some());
        let begun = timeout_at(deadline, begun).await.map_err(|_| PluginError::timeout("the new page did not load"))?;
        Ok(begun.is_ok_and(|state| !state.is_closed))
    }

    /// Lets a page that another opened ask for its document.
    pub async fn let_load(&self) -> Result<()> {
        self.waits.store(false, Ordering::Relaxed);
        self.ask(Ask::GoOn { page: self.number }).await
    }

    pub async fn close(&self) -> Result<()> {
        self.tab.state.send_modify(|state| state.is_closed = true);
        let closed = self.ask(Ask::Close { page: self.number }).await;
        self.tab.inspector()?.hang_up();
        closed
    }

    // --- navigation ---

    pub async fn goto(&self, frame: &str, url: &str, referrer: Option<&str>, until: LoadState, deadline: Instant) -> Result<()> {
        let is_near = url.starts_with("localhost") || url.starts_with("127.0.0.1");
        let url = &*if is_near { Cow::from(format!("http://{url}")) } else { Cow::from(url) };
        let (moves, gone) = {
            let state = self.tab.state.borrow();
            (state.moves, state.frames.get(frame).map(|frame| frame.gone))
        };
        let mut failures = self.tab.failures.subscribe();
        if frame == ROOT {
            self.ask(Ask::Load { page: self.number, url: url.to_owned(), referrer: referrer.map(str::to_owned) }).await?;
        } else {
            let function = "(url) => { location.href = url; }";
            self.start(World::Injected, frame, function, vec![json!({ "value": url })], false, deadline).await?;
        }
        let is_there = |state: &State| {
            let is_new = state.frames.get(frame).map(|frame| frame.gone) != gone;
            is_new || frame == ROOT && state.moves != moves
        };
        tokio::select! {
            biased;
            there = self.wait(deadline, || format!("{url} did not answer"), is_there) => there?,
            Ok(why) = failures.recv() => return Err(PluginError::internal(format!("{why} at {url}"))),
        }
        self.wait_for_load(frame, until, deadline).await?;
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
        let gone = self.tab.state.borrow().main().gone;
        self.tab.inspector()?.send("Page.reload", json!({})).await?;
        self.wait(deadline, || "the page did not finish reloading".into(), |state| state.main().gone != gone).await?;
        self.wait_for_load(ROOT, until, deadline).await?;
        self.start_up(ROOT, until, deadline).await
    }

    /// Moves through history; `false` when there is nowhere to go.
    pub async fn traverse(&self, delta: i64, until: LoadState, deadline: Instant) -> Result<bool> {
        let before = self.tab.state.borrow().moves;
        if self.browser.ask(&Ask::Traverse { page: self.number, delta }).await?.is_none() {
            return Ok(false);
        }
        let is_there = |state: &State| state.moves != before && state.main().navigating.is_none();
        self.wait(deadline, || "history did not move".into(), is_there).await?;
        self.wait_for_load(ROOT, until, deadline).await?;
        Ok(true)
    }

    pub async fn wait_for_load(&self, frame: &str, until: LoadState, deadline: Instant) -> Result<()> {
        // Only the main frame tells how far it is. The others are asked.
        let is_there = |state: &State| {
            let is_asked = frame != ROOT;
            state.frames.get(frame).is_none_or(|frame| frame.navigating.is_none() && (is_asked || frame.reached(until)))
        };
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
        loop {
            self.catch_up_with_host().await?;
            if !self.tab.is_deciding.swap(false, Ordering::Relaxed) {
                break;
            }
            // Once the page answers, it has asked for what the host let it go to.
            self.catch_up_with_page().await?;
        }
        let is_settled = |state: &State| {
            state.main().navigating.is_none() && state.frames.get(frame).is_none_or(|frame| frame.navigating.is_none())
        };
        self.wait(deadline, || "the navigation this started did not commit".into(), is_settled).await
    }

    /// Waits until the page has done all it was given before.
    pub async fn catch_up_with_page(&self) -> Result<()> {
        match self.tab.inspector()?.send("Runtime.evaluate", json!({ "expression": "0" })).await {
            Err(error) if !is_gone(&error) => Err(error),
            _ => Ok(()),
        }
    }

    /// Waits until we know all that the host told.
    pub async fn catch_up_with_host(&self) -> Result<()> {
        self.ask(Ask::Nothing).await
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
        let download = id.parse().map_err(|_| PluginError::invalid("no such download"))?;
        self.ask(Ask::CancelDownload { download }).await
    }

    /// Runs `source` in every document from here on, before the page's own scripts.
    pub async fn add_init_script(&self, source: &str) -> Result<()> {
        self.add_script(as_script(source)).await?;
        if self.waits.load(Ordering::Relaxed) { self.run_now(source).await } else { Ok(()) }
    }

    /// Like [`Self::add_init_script`], also in the documents that are there. The script can reach the test.
    pub async fn expose(&self, source: &str) -> Result<()> {
        let source = format!("{}\n{source}", crate::browser::TELL);
        self.add_script(as_script(&source)).await?;
        self.run_now(&source).await
    }

    /// Runs `source` in the documents that are there.
    pub async fn run_now(&self, source: &str) -> Result<()> {
        let frames: Vec<String> = self.tab.state.borrow().frames.keys().cloned().collect();
        let declaration = format!("() => {{ {} }}", as_script(source));
        for frame in frames {
            self.start(World::Page, &frame, &declaration, Vec::new(), false, Instant::now() + START_UP_TIMEOUT).await?;
        }
        Ok(())
    }

    pub async fn add_script(&self, source: String) -> Result<()> {
        let all = {
            let mut scripts = self.scripts.lock().unwrap();
            scripts.push(format!("{{ {source} }}"));
            scripts.join("\n")
        };
        self.tab.inspector()?.keep("Page.setBootstrapScript", json!({ "source": all }), |_| true).await.map(drop)
    }
}

/// `source` as a script of its own, whose variables other scripts see. Where a page forbids that, they stay inside.
fn as_script(source: &str) -> String {
    let text = Value::from(source);
    format!("try {{ (0, eval)({text}); }} catch (error) {{ if (!(error instanceof EvalError)) throw error;\n{source}\n}}")
}
