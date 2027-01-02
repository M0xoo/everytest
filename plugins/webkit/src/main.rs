//! Drives WebKit for tests, as Linux has it in WebKitGTK: in a program of our own that shows pages where nobody sees them,
//! and with the inspector of WebKit. Each session has such a program to itself, as languages and time zones are of all it shows.

mod browser;
mod cookies;
mod host;
mod input;
mod inspector;
mod network;
mod page;
mod picture;
mod scripts;
mod settings;
mod tab;

use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
    fs,
    path::PathBuf,
    process::ExitCode,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use browser::{Browser, Screen};
use everytest_plugin_sdk::{
    Action, ActionKind, Events, Forecast, Json, Plugin, PluginError, Result, from_json, phases, serve, to_json,
};
use everytest_web::{
    WORLD,
    params::{Button, Call, ClickOptions, Decision, Elements, LoadState, Point, Settings, Topic, one},
    picture::Area,
    whole,
};
use host::Ask;
use page::Page;
use serde::Deserialize;
use serde_json::{json, value::RawValue};
use settings::Surroundings;
use tokio::{
    sync::{OnceCell, mpsc},
    task::JoinHandle,
    time::Instant,
};

type PageId = u64;

/// A program that no session has right now, with a blank page in a context that keeps nothing.
struct Idle {
    browser: Arc<Browser>,
    page: Page,
    terms: Terms,
}

/// What a context has from its start on.
#[derive(Clone, PartialEq, Default)]
struct Terms {
    accepts_insecure: bool,
    downloads: Option<PathBuf>,
}

/// Ends what the program showed before.
async fn begin(browser: Arc<Browser>, around: &Surroundings, terms: Terms) -> Result<Idle> {
    let Terms { accepts_insecure, downloads } = terms.clone();
    browser.ask(&Ask::Begin { languages: around.language.iter().cloned().collect(), accepts_insecure, downloads }).await?;
    browser.forget_paths().await?;
    let page = Page::open(&browser).await?;
    Ok(Idle { browser, page, terms })
}

type Coming = JoinHandle<Result<Idle>>;

/// The browsers that no session has.
#[derive(Default)]
struct Idlers {
    by: HashMap<Surroundings, Spares>,
    /// Who waits for a browser does not say yet how it is to show pages; most do as the last did.
    usual: Surroundings,
    at_once: usize,
    /// How many sessions are about to be opened by somebody who was told that a browser runs.
    promised: usize,
}

impl Idlers {
    /// Whether a browser of the usual kind runs that nobody was told of, or as many were as there can be sessions.
    fn promise(&mut self) -> bool {
        let running = self.by.get(&self.usual).map_or(0, Spares::running);
        let is_free = running > self.promised || self.promised >= self.at_once.max(1);
        self.promised = (self.promised + 1).min(self.at_once.max(1));
        is_free
    }

    fn take_other(&mut self, around: &Surroundings) -> Option<Coming> {
        self.by.iter_mut().filter(|(other, _)| *other != around).find_map(|(_, spares)| spares.running.pop_front())
    }
}

/// Those that show pages in the same way.
#[derive(Default)]
struct Spares {
    /// Also those that still clear away what the last session left, which takes no time next to a start.
    running: VecDeque<Coming>,
    starting: VecDeque<Coming>,
}

impl Spares {
    fn running(&self) -> usize {
        self.running.len() + self.starting.iter().filter(|browser| browser.is_finished()).count()
    }

    /// The one that is there first.
    fn take(&mut self) -> Option<Coming> {
        for browsers in [&mut self.running, &mut self.starting] {
            if let Some(at) = browsers.iter().position(JoinHandle::is_finished) {
                return browsers.remove(at);
            }
        }
        self.running.pop_front().or_else(|| self.starting.pop_front())
    }

    fn take_starting(&mut self) -> Option<Coming> {
        let at = self.starting.iter().position(|browser| !browser.is_finished())?;
        self.starting.remove(at)
    }
}

#[derive(Default)]
struct WebKit {
    idle: Mutex<Idlers>,
    screen: Arc<OnceCell<Screen>>,
    /// All that were started, to be stopped in the end.
    browsers: Arc<Mutex<Vec<Arc<Browser>>>>,
}

#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    /// A session never uses what another one had, so there is nothing to save by sharing.
    #[serde(rename = "isolate")]
    _isolate: bool,
    settings: Settings,
    /// Whether the test hears of windows that its pages open.
    holds_windows: bool,
    /// Every session has a browser of its own anyway.
    #[serde(rename = "owner")]
    _owner: Option<String>,
    /// Where the files go that its pages download; without one they get none.
    downloads: Option<PathBuf>,
    #[serde(rename = "launch")]
    _launch: Launch,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            _isolate: true,
            settings: Settings::default(),
            holds_windows: false,
            _owner: None,
            downloads: None,
            _launch: Launch::default(),
        }
    }
}

/// There is one WebKit on a computer, always without a window, and it takes no arguments.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Launch {}

struct Session {
    around: Surroundings,
    browser: Arc<Browser>,
    accepts_insecure: bool,
    events: Events,
    pages: Arc<Pages>,
    following: JoinHandle<()>,
}

#[derive(Default)]
struct Pages {
    next: AtomicU64,
    open: Mutex<HashMap<PageId, Arc<Page>>>,
}

impl Pages {
    fn add(&self, page: Page, events: &Events) -> PageId {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        page.tab.report_to(events.clone(), id);
        self.open.lock().unwrap().insert(id, Arc::new(page));
        id
    }

    /// Takes in the pages that others open.
    async fn follow(
        self: Arc<Self>,
        browser: Arc<Browser>,
        mut news: mpsc::UnboundedReceiver<(u64, u64)>,
        events: Events,
        is_told: bool,
    ) {
        while let Some((number, opener)) = news.recv().await {
            // One that is gone already is no news.
            let Ok(page) = Page::join(&browser, number, true).await else { continue };
            let known = self.open.lock().unwrap().iter().find(|(_, page)| page.number == opener).map(|(id, _)| *id);
            let id = self.add(page, &events);
            if !is_told {
                let page = self.open.lock().unwrap().get(&id).cloned();
                tokio::spawn(async move { page?.let_load().await.ok() });
            } else if let Ok(data) = to_json(&json!({ "page": id, "opener": known })) {
                events.emit("window", data);
            }
        }
    }
}

impl Session {
    fn page(&self, id: PageId) -> Result<Arc<Page>> {
        let page = self.pages.open.lock().unwrap().get(&id).cloned();
        page.ok_or_else(|| PluginError::closed("the page is closed"))
    }
}

impl WebKit {
    /// Has a program started that shows pages as `around` says.
    fn start(&self, around: Surroundings) -> Coming {
        let (screen, browsers) = (Arc::clone(&self.screen), Arc::clone(&self.browsers));
        tokio::spawn(async move {
            let screen = screen.get_or_try_init(Screen::start).await?;
            let browser = Arc::new(Browser::launch(screen, &around).await?);
            browsers.lock().unwrap().push(Arc::clone(&browser));
            begin(browser, &around, Terms::default()).await
        })
    }

    /// Ends a program that shows pages in another way, once there are two for each session.
    fn make_room(&self, around: &Surroundings) {
        let started = self.browsers.lock().unwrap().len();
        let mut idle = self.idle.lock().unwrap();
        if started < 2 * idle.at_once.max(1) {
            return;
        }
        let Some(spare) = idle.take_other(around) else { return };
        let browsers = Arc::clone(&self.browsers);
        tokio::spawn(async move {
            if let Ok(Ok(Idle { browser, .. })) = spare.await {
                browser.stop().await;
                browsers.lock().unwrap().retain(|known| !Arc::ptr_eq(known, &browser));
            }
        });
    }

    /// A program for a new session, one that is ready if there is any.
    async fn idle(&self, around: &Surroundings, take: fn(&mut Spares) -> Option<Coming>) -> Result<Idle> {
        loop {
            let ready = self.idle.lock().unwrap().by.get_mut(around).and_then(take);
            let is_new = ready.is_none();
            if is_new {
                self.make_room(around);
            }
            let idle = ready.unwrap_or_else(|| self.start(around.clone())).await.map_err(PluginError::internal)?;
            match idle {
                Ok(idle) if !idle.browser.is_gone() => return Ok(idle),
                // What another session left may have ended with it.
                Ok(_) | Err(_) if !is_new => {}
                idle => return idle,
            }
        }
    }

    async fn answer(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        match action {
            "new_page" => {
                let page = Page::open(&session.browser).await?;
                return to_json(&session.pages.add(page, &session.events));
            }
            // The inspector of a page does not see what its service workers ask for.
            "hold_worker_requests" => return to_json(&()),
            "cookies" | "add_cookie" => return cookies::act(session, action, params).await,
            _ => {}
        }
        let scope: Scope = from_json(params)?;
        let page = session.page(scope.page)?;
        let deadline = Instant::now() + Duration::from_millis(scope.timeout);
        match action {
            "begin_page" => {
                #[derive(Deserialize)]
                struct Begin<'a> {
                    #[serde(borrow)]
                    calls: Vec<(&'a str, &'a RawValue)>,
                }
                let prepared = async {
                    for (action, params) in from_borrowed::<Begin>(params)?.calls {
                        act(&page, action, Some(params), deadline).await?;
                    }
                    Ok(())
                }
                .await;
                page.let_load().await?;
                prepared?;
                to_json(&page.begin(deadline).await?)
            }
            "close_page" => {
                session.pages.open.lock().unwrap().remove(&scope.page);
                to_json(&page.close().await?)
            }
            _ => {
                let _turn = match whole(action) {
                    phases::INPUT => Some(page.take_turn().await),
                    _ => None,
                };
                act(&page, action, params, deadline).await
            }
        }
    }
}

/// What every page action carries.
#[derive(Deserialize)]
struct Scope {
    #[serde(default)]
    page: PageId,
    #[serde(default = "Scope::default_timeout")]
    timeout: u64,
}

impl Scope {
    fn default_timeout() -> u64 {
        30_000
    }
}

const ACTIONS: &[(&str, &str)] = &[
    ("hold_worker_requests", "Does nothing: what service workers ask for cannot be held in WebKitGTK"),
    ("new_page", "Open another page; answers its id"),
    ("close_page", "Close a page"),
    (
        "begin_page",
        "Let the page of a `window` event load, once the `calls` that set it up are made; answers whether it is there",
    ),
    ("cancel_download", "Stop the download `id`"),
    ("cookies", "The cookies of every page of the session"),
    ("add_cookie", "Add or replace `cookie`"),
    ("goto", "Load `url`, until `until`"),
    ("reload", "Reload the page"),
    ("traverse", "Move `delta` entries through history, until `until`"),
    ("wait_for_load", "Wait for the load state `until`"),
    ("url", "The current address"),
    ("click", "Click `target` once it is visible, enabled, still and uncovered"),
    ("hover", "Move the pointer over `target`"),
    ("drag", "Drag `target` onto `to`"),
    ("mouse_move", "Move the pointer to `x`, `y` in `steps`"),
    ("mouse_down", "Press a mouse `button`"),
    ("mouse_up", "Release a mouse `button`"),
    ("wheel", "Turn the mouse wheel by `x`, `y`"),
    ("scroll_into_view", "Scroll until `target` is in view"),
    ("fill", "Replace the value of `target` with `text`"),
    ("insert_text", "Type `text` into the focused element"),
    ("types_secret", "Whether the focused element hides what is typed"),
    ("press", "Press the chord `key`, on `target` when given"),
    ("key_down", "Hold `key` down"),
    ("key_up", "Release `key`"),
    ("select", "Choose `options` in the <select> `target`"),
    ("focus", "Focus `target`"),
    ("blur", "Remove focus from `target`"),
    ("select_text", "Select the text of `target`"),
    ("dispatch_event", "Dispatch a DOM event of `type` on `target`"),
    ("wait_for", "Wait until `target` is attached, detached, visible or hidden"),
    ("expect", "Wait until `matcher` holds for `target`, or for the page"),
    ("read", "Read a `property` of `target`"),
    ("forget_history", "Make the current document the only one in the history"),
    ("look", "The page as an outline, and what is similar when nothing matches `target`"),
    ("set_files", "Choose the files at `paths` in the file input `target`"),
    ("set_headers", "Send `headers` with every request of the page"),
    ("watch", "Send events of the `topic` network, console, dialog, filechooser or lifecycle"),
    ("hold_requests", "Send a `route` event for requests matching `patterns`, and hold them until decided"),
    ("decide_request", "Continue, fulfill or abort the held request `id`"),
    ("response_body", "The body of the answer to the request `id`"),
    ("answer_dialog", "Accept or dismiss the open dialog"),
    ("title", "The document title"),
    ("content", "The document's HTML"),
    ("rest", "Wait until `timeout` is over, and say since when the document has not changed"),
    (
        "evaluate",
        "Run a JavaScript `function` in the page with `argument`, the elements of `target` and `handles`; `keep` its answer there",
    ),
    ("release", "Forget an `object` that `evaluate` kept"),
    ("frame_element", "The element that shows the `frame`, kept in the page"),
    ("node_element", "The element with the number `node` in `frame`, kept in the page"),
    ("content_frame", "The id of the frame that the kept `object` shows"),
    ("wait_for_function", "Call a JavaScript `function` until it answers something other than null"),
    ("add_init_script", "Run `source` in every new document"),
    ("expose", "Run `source` in every document, where `__everytest_call(text)` sends a `call` event"),
    ("answer_call", "Run a JavaScript `function` with `argument` in the `context` a `call` event came from"),
    ("emulate", "Change the `settings` a session can be opened with"),
    ("tap", "Touch `target`"),
    ("tap_at", "Touch the page at `x`, `y`"),
    ("set_viewport", "Resize the page to `width` by `height`"),
    ("bring_to_front", "Give the page the focus"),
    ("screenshot", "A picture of the page or of `target`, base64 encoded"),
];

impl Plugin for WebKit {
    type Session = Session;

    fn name(&self) -> &str {
        "webkit"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn actions(&self) -> Vec<Action> {
        ACTIONS
            .iter()
            .map(|(name, about)| Action { name: (*name).into(), description: (*about).into(), kind: ActionKind::Act })
            .collect()
    }

    async fn prepare(&self, forecast: Forecast) -> Result<()> {
        let config: Config = forecast.config.as_ref().and_then(|config| from_json(Some(config)).ok()).unwrap_or_default();
        if forecast.sessions == 0 {
            // Someone waits for a program that runs, and is the next to have it.
            let around = {
                let mut idle = self.idle.lock().unwrap();
                if idle.promise() {
                    return Ok(());
                }
                idle.usual.clone()
            };
            let ready = self.idle(&around, Spares::take_starting).await?;
            let mut idle = self.idle.lock().unwrap();
            idle.by.entry(around).or_default().running.push_front(tokio::spawn(async { Ok(ready) }));
            return Ok(());
        }
        let around = Surroundings::of(&config.settings)?;
        let mut idle = self.idle.lock().unwrap();
        idle.usual.clone_from(&around);
        idle.at_once = idle.at_once.max(forecast.at_once);
        let spares = idle.by.entry(around.clone()).or_default();
        while spares.running.len() + spares.starting.len() < forecast.sessions.min(forecast.at_once) {
            spares.starting.push_back(self.start(around.clone()));
        }
        Ok(())
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Session> {
        let Config { settings, holds_windows, downloads, .. } =
            if config.is_some() { from_json(config)? } else { Config::default() };
        let around = Surroundings::of(&settings)?;
        let mut idle = self.idle(&around, Spares::take).await?;
        {
            let mut idlers = self.idle.lock().unwrap();
            idlers.promised = idlers.promised.saturating_sub(1);
            idlers.usual.clone_from(&around);
        }
        let accepts_insecure = settings.ignore_https_errors;
        if idle.terms.accepts_insecure != accepts_insecure {
            idle = begin(idle.browser, &around, Terms { accepts_insecure, downloads: downloads.clone() }).await?;
        }
        let Idle { browser, page, .. } = idle;
        if let Some(downloads) = &downloads {
            // WebKit gives a download up when its folder is not there.
            fs::create_dir_all(downloads).map_err(PluginError::internal)?;
        }
        browser.ask(&Ask::KeepDownloads { directory: downloads }).await?;
        page.apply(&settings).await?;
        page.ask(Ask::Focus { page: page.number, is_in: true }).await?;
        let pages = Arc::<Pages>::default();
        pages.add(page, &events);
        let following =
            tokio::spawn(Arc::clone(&pages).follow(Arc::clone(&browser), browser.watch(), events.clone(), holds_windows));
        Ok(Session { around, browser, accepts_insecure, events, pages, following })
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        {
            trace("=>", &format!("{action} {}", params.map_or("", RawValue::get)));
            let answer = phases::spend(whole(action), self.answer(session, action, params)).await;
            trace("<=", &format!("{action} {:?}", answer.as_ref().map(|answer| answer.get().to_owned())));
            answer
        }
    }

    async fn close(&self, session: &Session) -> Result<()> {
        let (browser, around) = (Arc::clone(&session.browser), session.around.clone());
        let terms = Terms { accepts_insecure: session.accepts_insecure, downloads: None };
        session.following.abort();
        session.pages.open.lock().unwrap().clear();
        let next = tokio::spawn(async move { begin(browser, &around, terms).await });
        self.idle.lock().unwrap().by.entry(session.around.clone()).or_default().running.push_back(next);
        Ok(())
    }

    async fn shutdown(&self) {
        let idle = std::mem::take(&mut *self.idle.lock().unwrap());
        // Those that are still starting go with their tasks.
        idle.by.into_values().flat_map(|spares| spares.running.into_iter().chain(spares.starting)).for_each(|task| task.abort());
        let browsers = std::mem::take(&mut *self.browsers.lock().unwrap());
        for browser in browsers {
            browser.stop().await;
        }
    }
}

async fn act(page: &Page, action: &str, params: Option<&RawValue>, deadline: Instant) -> Result<Json> {
    #[derive(Deserialize)]
    struct Target<'a> {
        #[serde(borrow)]
        target: &'a RawValue,
    }
    #[derive(Deserialize)]
    struct Within<'a> {
        #[serde(borrow)]
        within: Option<&'a RawValue>,
    }
    let target = || from_borrowed::<Target>(params).map(|t| t.target);
    // The frame an action on a whole document is about.
    let within = || from_borrowed::<Within>(params).map(|w| w.within);

    match action {
        "emulate" => {
            #[derive(Deserialize)]
            struct Changed {
                settings: Settings,
            }
            to_json(&page.apply(&from_json::<Changed>(params)?.settings).await?)
        }
        "tap" => to_json(&page.tap(target()?, &from_json(params)?, deadline).await?),
        "tap_at" => to_json(&page.tap_at(from_json(params)?, deadline).await?),
        "forget_history" => to_json(&page.ask(Ask::ForgetHistory { page: page.number }).await?),
        "goto" => {
            #[derive(Deserialize)]
            struct Goto {
                url: String,
                referrer: Option<String>,
                #[serde(default)]
                until: LoadState,
            }
            let Goto { url, referrer, until } = from_json(params)?;
            let frame = page.frame(within()?, deadline).await?;
            to_json(&page.goto(&frame, &url, referrer.as_deref(), until, deadline).await?)
        }
        "reload" | "wait_for_load" => {
            #[derive(Deserialize)]
            struct Until {
                #[serde(default)]
                until: LoadState,
            }
            let Until { until } = from_json(params)?;
            if action == "reload" {
                page.reload(until, deadline).await?
            } else {
                page.wait_for_load(&page.frame(within()?, deadline).await?, until, deadline).await?
            }
            to_json(&())
        }
        "traverse" => {
            #[derive(Deserialize)]
            struct Traverse {
                delta: i64,
                #[serde(default)]
                until: LoadState,
            }
            let Traverse { delta, until } = from_json(params)?;
            to_json(&page.traverse(delta, until, deadline).await?)
        }
        "url" => to_json(&page.url()),
        "click" => {
            let options: ClickOptions = from_json(params)?;
            to_json(&page.click(target()?, &from_json(params)?, &options, deadline).await?)
        }
        "hover" => {
            #[derive(Deserialize)]
            struct Modified {
                #[serde(default)]
                modifiers: Vec<String>,
            }
            let Modified { modifiers } = from_json(params)?;
            to_json(&page.hover(target()?, &from_json(params)?, &modifiers, deadline).await?)
        }
        "drag" => to_json(&page.drag(&from_borrowed(params)?, deadline).await?),
        "mouse_move" => {
            #[derive(Deserialize)]
            struct Move {
                x: f64,
                y: f64,
                #[serde(default = "one")]
                steps: u32,
            }
            let Move { x, y, steps } = from_json(params)?;
            to_json(&page.move_to(Point { x, y }, steps).await?)
        }
        "mouse_down" | "mouse_up" => {
            #[derive(Deserialize)]
            struct Press {
                #[serde(default)]
                button: Button,
            }
            let Press { button } = from_json(params)?;
            if action == "mouse_down" {
                page.mouse_down(button).await?
            } else {
                page.mouse_up(button, deadline).await?
            }
            to_json(&())
        }
        "wheel" => {
            let Point { x, y } = from_json(params)?;
            to_json(&page.wheel(x, y).await?)
        }
        "key_down" | "key_up" => {
            #[derive(Deserialize)]
            struct Named {
                key: String,
            }
            let Named { key } = from_json(params)?;
            to_json(&page.key(&key, action == "key_down", deadline).await?)
        }
        "fill" | "insert_text" => {
            #[derive(Deserialize)]
            struct Text {
                text: String,
            }
            let Text { text } = from_json(params)?;
            if action == "fill" {
                return to_json(&page.fill(target()?, &text, deadline).await?);
            }
            to_json(&page.insert_text(&text, deadline).await?)
        }
        "types_secret" => to_json(&page.types_secret(deadline).await?),
        "press" => {
            #[derive(Deserialize)]
            struct Press<'a> {
                key: String,
                #[serde(borrow)]
                target: Option<&'a RawValue>,
            }
            let Press { key, target } = from_borrowed(params)?;
            let mut typed = None;
            if let Some(target) = target {
                page.focus(target, deadline).await?;
                if key.chars().count() == 1 || key.contains('+') {
                    typed = Some(page.types_secret(deadline).await?);
                }
            }
            page.press(&key, deadline).await?;
            to_json(&typed)
        }
        "focus" => to_json(&page.focus(target()?, deadline).await?),
        "select_text" => to_json(&page.select_text(target()?, deadline).await?),
        "blur" | "scroll_into_view" => Ok(page.inject_at(target()?, action, RawValue::to_owned, deadline).await?.0),
        "select" | "dispatch_event" | "wait_for" | "expect" | "read" | "look" | "title" | "content" | "rest" => {
            if matches!(action, "read" | "select" | "dispatch_event") {
                page.let_draw().await;
            }
            let mut asked: serde_json::Map<String, serde_json::Value> = from_json(params)?;
            // Without a target it is about a whole document.
            let Some(given) = asked.remove("target").filter(|target| !target.is_null()) else {
                let (frame, asked) = (page.frame(within()?, deadline).await?, to_json(&asked)?);
                loop {
                    if let Some(answer) = page.inject_in(&frame, action, &asked, deadline).await? {
                        return Ok(answer);
                    }
                }
            };
            let argument = |target: &RawValue| {
                let mut asked = asked.clone();
                asked.insert("target".to_owned(), serde_json::from_str(target.get()).unwrap_or_default());
                asked
            };
            let given = to_json(&given)?;
            if asked.get("property").is_some_and(|property| property == "box") {
                let (area, frame) = page.inject_at::<Option<Area>, _>(&given, action, argument, deadline).await?;
                return match area {
                    Some(area) => to_json(&page.in_window(area, &frame).await?),
                    None => to_json(&()),
                };
            }
            Ok(page.inject_at(&given, action, argument, deadline).await?.0)
        }
        "evaluate" | "wait_for_function" => {
            let call: Call = from_borrowed(params)?;
            let elements: Elements = from_borrowed(params)?;
            let frame = page.frame(within()?, deadline).await?;
            if page.tab.state.borrow().frames.contains_key(&frame) {
                page.load_fonts().await;
            }
            if action == "wait_for_function" {
                page.wait_for_function(within()?, &call, deadline).await
            } else if elements.target.is_some() || elements.node.is_some() {
                page.evaluate_on(&elements, &call, deadline).await
            } else {
                page.evaluate(&frame, &call, deadline).await
            }
        }
        "frame_element" => {
            #[derive(Deserialize)]
            struct Shown<'a> {
                frame: &'a str,
            }
            page.frame_element(from_borrowed::<Shown>(params)?.frame).await
        }
        "node_element" => {
            #[derive(Deserialize)]
            struct Numbered<'a> {
                frame: &'a str,
                node: i64,
            }
            let Numbered { frame, node } = from_borrowed(params)?;
            page.node_element(frame, node).await
        }
        "release" | "content_frame" => {
            #[derive(Deserialize)]
            struct Held<'a> {
                #[serde(borrow)]
                object: Cow<'a, str>,
                frame: Option<&'a str>,
            }
            let Held { object, frame } = from_borrowed(params)?;
            if action == "content_frame" {
                return to_json(&page.content_frame(frame, &object).await?);
            }
            page.release(&object);
            to_json(&())
        }
        "add_init_script" | "expose" => {
            #[derive(Deserialize)]
            struct Script {
                source: String,
            }
            let Script { source } = from_json(params)?;
            to_json(&if action == "expose" { page.expose(&source).await? } else { page.add_init_script(&source).await? })
        }
        "answer_call" => {
            #[derive(Deserialize)]
            struct Answer<'a> {
                context: &'a str,
                function: String,
                #[serde(borrow)]
                argument: &'a RawValue,
            }
            let Answer { context, function, argument } = from_borrowed(params)?;
            to_json(&page.answer_call(context, &function, argument).await?)
        }
        "set_files" => {
            #[derive(Deserialize)]
            struct Files {
                paths: Vec<String>,
            }
            let Files { paths } = from_json(params)?;
            to_json(&page.set_files(&from_borrowed(params)?, &paths, deadline).await?)
        }
        "bring_to_front" => to_json(&page.ask(Ask::Focus { page: page.number, is_in: true }).await?),
        "set_headers" => {
            #[derive(Deserialize)]
            struct Headers {
                headers: serde_json::Map<String, serde_json::Value>,
            }
            to_json(&page.set_headers(&from_json::<Headers>(params)?.headers).await?)
        }
        "watch" => {
            #[derive(Deserialize)]
            struct Watch {
                topic: Topic,
            }
            page.watch(from_json::<Watch>(params)?.topic);
            to_json(&())
        }
        "hold_requests" => {
            #[derive(Deserialize)]
            struct Hold {
                patterns: Vec<String>,
            }
            to_json(&page.hold_requests(&from_json::<Hold>(params)?.patterns).await?)
        }
        "cancel_download" => {
            #[derive(Deserialize)]
            struct Unwanted {
                id: String,
            }
            to_json(&page.cancel_download(&from_json::<Unwanted>(params)?.id).await?)
        }
        "decide_request" => {
            #[derive(Deserialize)]
            struct Decide {
                id: String,
                decision: Decision,
            }
            let Decide { id, decision } = from_json(params)?;
            to_json(&page.decide(&id, decision).await?)
        }
        "response_body" => {
            #[derive(Deserialize)]
            struct Answered {
                id: String,
            }
            page.response_body(&from_json::<Answered>(params)?.id).await
        }
        "answer_dialog" => {
            #[derive(Deserialize)]
            struct Answer {
                accept: bool,
                text: Option<String>,
            }
            let Answer { accept, text } = from_json(params)?;
            to_json(&page.answer_dialog(accept, text.as_deref()).await?)
        }
        "set_viewport" => to_json(&page.set_viewport(from_json(params)?).await?),
        "screenshot" => page.take_picture(&from_json(params)?, deadline).await,
        _ => Err(PluginError::unsupported(action)),
    }
}

fn from_borrowed<'a, T: Deserialize<'a>>(params: Option<&'a RawValue>) -> Result<T> {
    serde_json::from_str(params.map_or("null", RawValue::get))
        .map_err(|e| PluginError::invalid(format!("invalid parameters: {e}")))
}

pub fn trace(way: &str, text: &str) {
    use std::io::Write;
    static BEGAN: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let Ok(path) = std::env::var("EVERYTEST_WEBKIT_TRACE") else { return };
    let at = BEGAN.get_or_init(std::time::Instant::now).elapsed().as_millis();
    let text: String = text.chars().take(700).collect();
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(format!("{at:>6} {way} {text}\n").as_bytes());
    }
}

#[tokio::main]
async fn drive() -> std::io::Result<()> {
    serve(WebKit::default()).await
}

fn main() -> ExitCode {
    let outcome = match std::env::args().nth(1).as_deref() {
        Some("host") => host::run(&browser::early()),
        _ => drive().map_err(|error| error.to_string()),
    };
    if let Err(error) = outcome {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
