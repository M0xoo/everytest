//! Drives Chromium for tests. Each session is an isolated browser context.

#[cfg(target_os = "linux")]
mod addresses;
mod browser;
mod cdp;
mod electron;
mod film;
mod input;
mod keys;
mod network;
mod order;
mod page;
mod picture;
mod process;
mod scripts;
mod settings;
mod socket;
mod tab;
mod trace;
mod windows;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
    mem,
    path::PathBuf,
    pin::Pin,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use browser::{Browser, Launch, Proxy};
use cdp::{Cdp, ContextId, News, SERVICE_WORKER};
use everytest_plugin_sdk::{
    Action, ActionKind, ErrorCode, Events, Forecast, Json, Plugin, PluginError, Result, Setting, Typed, from_json, phases,
    settings, to_json,
};
pub use everytest_web::params::LoadState;
use everytest_web::{
    params::{Button, Call, ClickOptions, Credentials, Decision, Elements, Point, Settings, Topic, one},
    picture::Area,
};
use film::Film;
pub use page::Page;
use serde::Deserialize;
use serde_json::{json, value::RawValue};
use settings::usual;
pub use tab::{State, World};
use tokio::{
    sync::{Mutex as AsyncMutex, mpsc},
    task::JoinHandle,
    time::Instant,
};
use trace::{Tracing, Wanted};
use windows::{Watch, keep_downloads};

/// A page that takes longer to leave is replaced instead.
const RESET_TIMEOUT: Duration = Duration::from_secs(2);

/// How many sessions in a row make up for a second tab to share. The first page in it takes up to 100 ms longer, and each
/// session after that begins some 10 ms sooner, as it need not wait until the last one's tab is reset.
const WORTH_A_TAB: usize = 20;

pub type PageId = u64;

/// A blank context with one tab, set up before anyone asks for it.
struct Prepared {
    context: ContextId,
    page: Page,
}

async fn prepare(cdp: Arc<Cdp>, proxy: Option<Proxy>) -> Result<Prepared> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Created {
        browser_context_id: String,
    }
    let mut asked = json!({ "disposeOnDetach": true });
    if let Some(proxy) = proxy {
        asked["proxyBypassList"] = proxy.bypassed().into();
        asked["proxyServer"] = proxy.server.into();
    }
    let created: Created = cdp.request(None, "Target.createBrowserContext", asked).await?;
    let context = ContextId(Some(created.browser_context_id));
    let page = Page::open(&cdp, &context).await?;
    Ok(Prepared { context, page })
}

async fn prepare_like(cdp: Arc<Cdp>, usual: Settings) -> Result<Prepared> {
    let prepared = prepare(Arc::clone(&cdp), None).await?;
    if prepared.page.guess(usual, &prepared.context).await.is_ok() {
        return Ok(prepared);
    }
    // Whoever asks for it hears what is wrong.
    replace(cdp, &prepared).await
}

async fn replace(cdp: Arc<Cdp>, unfit: &Prepared) -> Result<Prepared> {
    drop(cdp.send(None, "Target.disposeBrowserContext", unfit.context.of(json!({}))));
    prepare(cdp, None).await
}

/// Sessions being prepared while nobody waits for them.
struct Spares {
    ready: VecDeque<JoinHandle<Result<Prepared>>>,
    forecast: Forecast,
    /// Whether sessions that share their tab take turns with two.
    takes_turns: bool,
    /// What the last session wanted of its page, which the next ones are given while they are prepared.
    usual: Settings,
}

impl Default for Spares {
    fn default() -> Self {
        Self {
            ready: VecDeque::new(),
            forecast: Forecast { sessions: 0, at_once: 0, config: None },
            takes_turns: false,
            usual: Settings::default(),
        }
    }
}

impl Spares {
    /// Only one after the other: where several run at once, the browser is busy enough without the second tab.
    fn expect(&mut self, forecast: Forecast) {
        self.takes_turns = forecast.at_once == 1 && forecast.sessions >= WORTH_A_TAB;
        self.forecast = forecast;
    }

    fn stock(&mut self, cdp: &Arc<Cdp>) {
        // A quick test can end before the next session is ready, so there is one more behind it.
        while self.ready.len() < self.forecast.sessions.min(self.forecast.at_once + 1) {
            self.ready.push_back(tokio::spawn(prepare_like(Arc::clone(cdp), self.usual.clone())));
        }
    }
}

#[derive(Default)]
pub struct Chromium {
    /// The browsers of all sessions that do not ask for one of their own, by how they are started.
    shared: Mutex<HashMap<Launch, Arc<Desk>>>,
    owned: Mutex<Vec<Owned>>,
    /// Those that get no more sessions, until the ones they have are closed.
    retired: Mutex<Vec<Arc<Desk>>>,
}

/// A browser for the sessions of one owner, one after the other.
struct Owned {
    owner: String,
    desk: Arc<Desk>,
}

/// A browser with what is ready for its next sessions.
#[derive(Default)]
struct Desk {
    launch: Launch,
    /// How many sessions it has right now.
    sessions: AtomicUsize,
    browser: AsyncMutex<Option<Browser>>,
    /// The folder that its browser needs room in.
    fills: Mutex<Option<PathBuf>>,
    spares: Mutex<Spares>,
    /// Tabs of sessions that asked not to be isolated, being reset for the next one like them.
    used: Mutex<Vec<Used>>,
    /// What happens outside the browser contexts that we made, for the session that has the whole browser.
    rest: Mutex<Option<mpsc::UnboundedReceiver<News>>>,
}

struct Used {
    config: Config,
    tab: JoinHandle<Option<Prepared>>,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    /// Whether the session gets a browser context, and with it a process, that nothing else has used.
    isolate: bool,
    settings: Settings,
    /// Whether the session gets the browser itself, with the context and the pages it has from the start, which `meet`
    /// then tells about. The browser ends with it, or is left if it was running before.
    whole: bool,
    /// Where the files go that its pages download; without one they get none.
    downloads: Option<PathBuf>,
    /// Whether windows that its pages open wait until `begin_page` sets them up.
    holds_windows: bool,
    /// Who the session belongs to, if it must not share a browser with those of anyone else. Contexts of one browser
    /// have one clipboard.
    owner: Option<String>,
    /// What its requests go through, instead of what the browser as a whole uses.
    proxy: Option<Proxy>,
    /// Which browser it is and how it is started.
    launch: Launch,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            isolate: true,
            whole: false,
            settings: Settings::default(),
            holds_windows: false,
            downloads: None,
            owner: None,
            proxy: None,
            launch: Launch::default(),
        }
    }
}

impl Chromium {
    async fn answer(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        #[derive(Deserialize)]
        struct New {
            cookie: serde_json::Value,
        }
        #[derive(Deserialize)]
        struct Stored {
            cookies: Vec<serde_json::Value>,
        }
        if action == "endpoint" {
            let browser = session.desk.browser.lock().await;
            let browser = browser.as_ref().ok_or_else(|| PluginError::closed("the browser is gone"))?;
            let (address, pid) = browser.endpoint().await?;
            return to_json(&json!({ "address": address, "pid": pid }));
        }
        if action == "meet" {
            return to_json(&session.meet().await?);
        }
        if action == "begin_main" {
            return to_json(&session.begin_main().await?);
        }
        if action == "new_page" {
            let page = Page::open(&session.cdp, &session.context).await?;
            return to_json(&session.add(page).await?);
        }
        if action == "user_agent" {
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct Version {
                user_agent: String,
            }
            let version: Version = session.cdp.request(None, "Browser.getVersion", json!({})).await?;
            return to_json(&version.user_agent);
        }
        if action == "hold_worker_requests" {
            #[derive(Deserialize)]
            struct Hold {
                patterns: Vec<String>,
            }
            let Hold { patterns } = from_json(params)?;
            let workers: Vec<_> = {
                let mut pages = session.pages.lock().unwrap();
                pages.held.clone_from(&patterns);
                pages.open.values().filter(|page| page.tab.state.borrow().is_service).cloned().collect()
            };
            for worker in workers {
                worker.hold_requests(&patterns).await?;
            }
            return to_json(&());
        }
        if action == "cancel_download" {
            #[derive(Deserialize)]
            struct Unwanted {
                id: String,
            }
            let Unwanted { id } = from_json(params)?;
            let unwanted = session.context.of(json!({ "guid": id }));
            return to_json(&session.cdp.send(None, "Browser.cancelDownload", unwanted).await.map(drop)?);
        }
        if action == "save_film" {
            #[derive(Deserialize)]
            struct Save {
                page: PageId,
                path: PathBuf,
                /// Whether filming goes on.
                #[serde(default)]
                stays: bool,
            }
            let Save { page, path, stays } = from_json(params)?;
            let (film, page) = {
                let mut pages = session.pages.lock().unwrap();
                let film = if stays { pages.films.get(&page).cloned() } else { pages.films.remove(&page) };
                (film, pages.open.get(&page).cloned())
            };
            let film = film.ok_or_else(|| PluginError::invalid("this page is not filmed"))?;
            if let Some(page) = page {
                page.complete(&film).await;
                // The page may close meanwhile, and its film is there all the same.
                let _ = page.end_film().await;
            }
            return to_json(&film.save(&session.cdp, &path, stays).await?);
        }
        if action == "cookies" {
            let scope = session.context.of(json!({}));
            let stored: Stored = from_borrowed(Some(&session.cdp.send(None, "Storage.getCookies", scope).await?))?;
            return to_json(&stored.cookies);
        }
        if action == "add_cookie" {
            let New { cookie } = from_json(params)?;
            let addition = session.context.of(json!({ "cookies": [cookie] }));
            return to_json(&session.cdp.send(None, "Storage.setCookies", addition).await.map(drop)?);
        }
        let scope: Scope = from_json(params)?;
        let page = session.page(scope.page)?;
        let deadline = Instant::now() + Duration::from_millis(scope.timeout);
        if action == "emulate" {
            #[derive(Deserialize)]
            struct Changed {
                settings: Settings,
            }
            session.is_altered.store(true, Ordering::Relaxed);
            let Changed { settings } = from_json(params)?;
            return to_json(&page.apply(&settings, &session.context).await?);
        }
        if action == "trace" {
            session.is_altered.store(true, Ordering::Relaxed);
            let wanted: Tracing = from_json(params)?;
            page.trace(&wanted).await?;
            if wanted.is_on()
                && let Some(about) = session.desk.browser.lock().await.as_ref().and_then(|browser| browser.shared_memory.as_ref())
            {
                page.tab.report("browser", about);
            }
            return to_json(&());
        }
        if action == "film" {
            #[derive(Deserialize)]
            struct Size {
                width: u64,
                height: u64,
                fps: Option<f64>,
            }
            session.is_altered.store(true, Ordering::Relaxed);
            let Size { width, height, fps } = from_json(params)?;
            let film = Film::new(width, height, fps.unwrap_or(film::SPEED));
            session.pages.lock().unwrap().films.insert(scope.page, Arc::clone(&film));
            return to_json(&page.film(&film).await?);
        }
        if action == "glance" {
            return to_json(&page.glance().await?);
        }
        if action == "begin_page" {
            #[derive(Deserialize)]
            struct Begin<'a> {
                #[serde(borrow)]
                calls: Vec<(&'a str, &'a RawValue)>,
            }
            session.set_up(&page).await?;
            for (action, params) in from_borrowed::<Begin>(params)?.calls {
                self.call_within(session, action, params).await?;
            }
            return to_json(&page.begin(deadline).await?);
        }
        if matches!(action, "cdp_attach" | "expose") {
            // Nobody knows what is changed over it, and what is exposed stays.
            session.is_altered.store(true, Ordering::Relaxed);
        }
        if action == "cdp_attach" {
            #[derive(Deserialize)]
            struct Attach {
                #[serde(default)]
                browser: bool,
            }
            return to_json(&page.attach(from_json::<Attach>(params)?.browser).await?);
        }
        if action == "close_page" {
            let film = session.pages.lock().unwrap().films.get(&scope.page).cloned();
            if let Some(film) = film {
                page.complete(&film).await;
            }
            session.pages.lock().unwrap().open.remove(&scope.page);
            return to_json(&page.close().await?);
        }
        let _turn = match whole(action) {
            phases::INPUT => Some(page.take_turn().await),
            _ => None,
        };
        let answer = trace::CALL.scope(trace::call_of(params), act(&page, action, params, deadline)).await?;
        let unloaded = if action == "look" { page.tab.state.borrow().main().unloaded() } else { None };
        let Some(unloaded) = unloaded else { return Ok(answer) };
        let mut seen: serde_json::Map<String, serde_json::Value> = from_json(Some(&answer))?;
        seen.insert("unloaded".to_owned(), unloaded);
        to_json(&seen)
    }

    /// One of the calls that another is made of.
    fn call_within<'a>(
        &'a self,
        session: &'a Session,
        action: &'a str,
        params: &'a RawValue,
    ) -> Pin<Box<dyn Future<Output = Result<Json>> + Send + 'a>> {
        Box::pin(self.call(session, action, Some(params)))
    }

    /// The browser for a new session, which counts from now on.
    fn desk(&self, owner: Option<&str>, launch: &Launch) -> Arc<Desk> {
        let Some(owner) = owner else {
            return self.shared(launch, 1);
        };
        let mut owned = self.owned.lock().unwrap();
        let is_free = |known: &Owned| known.desk.launch == *launch && known.desk.sessions.load(Ordering::Relaxed) == 0;
        let known = owned
            .iter()
            .position(|known| known.owner == owner && known.desk.launch == *launch)
            .or_else(|| owned.iter().position(is_free));
        let at = known.unwrap_or_else(|| {
            owned.push(Owned { owner: String::new(), desk: self.desk_for_one(launch) });
            owned.len() - 1
        });
        owner.clone_into(&mut owned[at].owner);
        self.renew(&mut owned[at].desk);
        owned[at].desk.sessions.fetch_add(1, Ordering::Relaxed);
        Arc::clone(&owned[at].desk)
    }

    /// A browser that no other session uses: the shared one with all that is ready there, while nobody has it.
    fn desk_for_one(&self, launch: &Launch) -> Arc<Desk> {
        let mut shared = self.shared.lock().unwrap();
        let known = shared.remove(launch);
        let forecast = known.as_ref().map(|desk| desk.spares.lock().unwrap().forecast.clone());
        let fresh = Desk::new(launch);
        if let Some(forecast) = forecast {
            fresh.spares.lock().unwrap().forecast = forecast;
        }
        let (own, others) = match known {
            Some(desk) if desk.sessions.load(Ordering::Relaxed) == 0 => (desk, fresh),
            Some(desk) => (fresh, desk),
            None => return fresh,
        };
        shared.insert(launch.clone(), others);
        own.spares.lock().unwrap().forecast.at_once = 1;
        own
    }

    /// The browser for sessions without an owner, of which `more` count from now on.
    fn shared(&self, launch: &Launch, more: usize) -> Arc<Desk> {
        let mut shared = self.shared.lock().unwrap();
        let desk = shared.entry(launch.clone()).or_insert_with(|| Desk::new(launch));
        self.renew(desk);
        desk.sessions.fetch_add(more, Ordering::Relaxed);
        Arc::clone(desk)
    }

    /// Has another browser take over if this one's files may soon find no more room.
    fn renew(&self, desk: &mut Arc<Desk>) {
        let is_filling = desk.fills.lock().unwrap().as_deref().is_some_and(browser::is_filling);
        if is_filling && desk.launch.number.is_none() {
            let next = Desk::new(&desk.launch);
            next.spares.lock().unwrap().forecast = desk.spares.lock().unwrap().forecast.clone();
            self.retired.lock().unwrap().push(mem::replace(desk, next));
        }
    }

    /// Ends the browsers that get no more sessions and have none left.
    async fn end_retired(&self) {
        let left: Vec<_> = {
            let mut retired = self.retired.lock().unwrap();
            retired.extract_if(.., |desk| desk.sessions.load(Ordering::Relaxed) == 0).collect()
        };
        for desk in left {
            desk.stop().await;
        }
    }
}

impl Desk {
    fn new(launch: &Launch) -> Arc<Self> {
        Arc::new(Self { launch: launch.clone(), ..Self::default() })
    }

    async fn stop(&self) {
        if let Some(browser) = self.browser.lock().await.take() {
            browser.stop().await;
        }
    }

    /// A reset tab that was set up the same way. It waits for one that is still being reset unless they take turns.
    async fn reuse(&self, config: &Config) -> Option<Prepared> {
        loop {
            let has_spare = config.proxy.is_none() && {
                let spares = self.spares.lock().unwrap();
                spares.takes_turns && spares.ready.iter().any(JoinHandle::is_finished)
            };
            let used = {
                let mut used = self.used.lock().unwrap();
                let is_like_it = |used: &Used| used.config == *config;
                let is_reset = |used: &Used| is_like_it(used) && used.tab.is_finished();
                let next = used.iter().position(is_reset);
                let position = next.or_else(|| if has_spare { None } else { used.iter().position(is_like_it) })?;
                used.remove(position)
            };
            if let Ok(Some(prepared)) = used.tab.await {
                return Some(prepared);
            }
        }
    }

    async fn open(self: &Arc<Self>, config: Config, events: Events) -> Result<Session> {
        let opened = async { self.open_in(self.connection().await?, config, events).await }.await;
        if let Err(error) = &opened
            && error.code == ErrorCode::Closed
            && let Some(trouble) = self.launch.trouble().await
        {
            return Err(trouble);
        }
        opened
    }

    async fn open_in(self: &Arc<Self>, cdp: Arc<Cdp>, config: Config, events: Events) -> Result<Session> {
        if config.whole {
            if self.launch.is_public {
                // No context has this name, so all it hears is that the browser is gone.
                let news = cdp.watch("");
                let session = Session::new(self, cdp, ContextId::default(), config, events);
                tokio::spawn(session.watch().run(news));
                return Ok(session);
            }
            keep_downloads(&cdp, &ContextId::default(), config.downloads.as_deref());
            return Ok(Session::new(self, cdp, ContextId::default(), config, events));
        }
        if !config.isolate
            && let Some(prepared) = self.reuse(&config).await
        {
            return Session::begin(self, cdp, prepared, config, events).await;
        }
        if config.proxy.is_some() {
            let prepared = prepare(Arc::clone(&cdp), config.proxy.clone()).await?;
            return Session::begin(self, cdp, prepared, config, events).await;
        }
        let spare = {
            let mut spares = self.spares.lock().unwrap();
            let spare = spares.ready.pop_front();
            // Later sessions that share a tab need no new ones.
            spares.forecast.sessions = if config.isolate { spares.forecast.sessions.saturating_sub(1) } else { 0 };
            spares.usual = Settings { follows_requests: spares.usual.follows_requests, ..usual(&config.settings) };
            spares.stock(&cdp);
            spare
        };
        let prepared = match spare {
            Some(task) => task.await.map_err(PluginError::internal)??,
            None => prepare(Arc::clone(&cdp), None).await?,
        };
        let prepared =
            if prepared.page.suits(&config.settings) { prepared } else { replace(Arc::clone(&cdp), &prepared).await? };
        Session::begin(self, cdp, prepared, config, events).await
    }

    /// The running browser, started when there is none or the last one died.
    async fn connection(&self) -> Result<Arc<Cdp>> {
        let mut browser = self.browser.lock().await;
        if let Some(browser) = browser.as_ref().filter(|browser| !browser.cdp.is_closed()) {
            return Ok(Arc::clone(&browser.cdp));
        }
        self.spares.lock().unwrap().ready.clear();
        self.used.lock().unwrap().clear();
        let launched = Browser::launch(&self.launch).await?;
        let cdp = Arc::clone(&launched.cdp);
        let is_whole = self.launch.number.is_some() && !self.launch.is_public;
        if is_whole {
            *self.rest.lock().unwrap() = Some(cdp.watch_rest());
        }
        // Windows that pages open wait for us before they load anything.
        let windows = json!({
            "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true,
            "filter": [{ "type": "page" }, { "type": SERVICE_WORKER }],
        });
        let attached = cdp.send(None, "Target.setAutoAttach", windows);
        if is_whole {
            // What is there already is told before this is answered.
            attached.await?;
            cdp.has_met();
        }
        self.fills.lock().unwrap().clone_from(&launched.fills);
        *browser = Some(launched);
        Ok(cdp)
    }
}

pub struct Session {
    desk: Arc<Desk>,
    cdp: Arc<Cdp>,
    context: ContextId,
    config: Config,
    events: Events,
    pages: Arc<Mutex<Pages>>,
    /// Its settings were changed on the way, so the next one would not start from the same.
    is_altered: AtomicBool,
}

#[derive(Default)]
struct Pages {
    next: PageId,
    open: HashMap<PageId, Arc<Page>>,
    /// Of its pages, also of those that are closed.
    films: HashMap<PageId, Arc<Film>>,
    /// The files on their way here.
    downloads: HashSet<String>,
    /// Which requests of its service workers are held, also of those that are yet to come.
    held: Vec<String>,
}

impl Pages {
    fn add(&mut self, page: Page, events: &Events) -> PageId {
        let id = self.next;
        self.next += 1;
        page.report_to(events.clone(), id);
        self.open.insert(id, Arc::new(page));
        id
    }

    fn find(&self, fits: impl Fn(&Page) -> bool) -> Option<PageId> {
        self.open.iter().find(|(_, page)| fits(page)).map(|(id, _)| *id)
    }
}

impl Session {
    async fn begin(
        desk: &Arc<Desk>,
        cdp: Arc<Cdp>,
        Prepared { context, page }: Prepared,
        config: Config,
        events: Events,
    ) -> Result<Self> {
        let news = context.0.as_ref().map(|context| cdp.watch(context));
        keep_downloads(&cdp, &context, config.downloads.as_deref());
        let session = Self::new(desk, cdp, context, config, events);
        session.add(page).await?;
        // Only now, as the first page is the one that was asked for: a service worker of an extension may come at any time.
        if let Some(news) = news {
            tokio::spawn(session.watch().run(news));
        }
        Ok(session)
    }

    fn new(desk: &Arc<Desk>, cdp: Arc<Cdp>, context: ContextId, config: Config, events: Events) -> Self {
        let (desk, pages) = (Arc::clone(desk), Arc::default());
        Self { desk, cdp, context, config, events, pages, is_altered: AtomicBool::default() }
    }

    fn watch(&self) -> Watch {
        Watch {
            cdp: Arc::clone(&self.cdp),
            events: self.events.clone(),
            pages: Arc::clone(&self.pages),
            holds_windows: self.config.holds_windows,
        }
    }

    /// Finds out what a whole browser shows already, and follows what comes.
    async fn meet(&self) -> Result<Vec<serde_json::Value>> {
        let news = self.desk.rest.lock().unwrap().take();
        let mut news = news.ok_or_else(|| PluginError::invalid("only a session with a whole browser can meet it, once"))?;
        let watch = self.watch();
        let mut found = watch.catch_up(&mut news).await;
        let has_page = found.iter().any(|page| !page.tab.state.borrow().is_service);
        if !has_page && !self.config.launch.has_own_pages() {
            found.push(Page::open(&self.cdp, &self.context).await?);
        }
        let mut known = Vec::new();
        for page in found {
            let id = self.add(page).await?;
            let mut told = self.page(id)?.tab.state.borrow().describe();
            told["page"] = id.into();
            known.push(told);
        }
        tokio::spawn(watch.run(news));
        Ok(known)
    }

    /// Lets an app made with Electron begin, and answers the page that stands for its main process.
    async fn begin_main(&self) -> Result<serde_json::Value> {
        let browser = self.desk.browser.lock().await;
        let (browser, main) = browser
            .as_ref()
            .and_then(|browser| Some((browser, browser.main.as_ref()?)))
            .ok_or_else(|| PluginError::invalid("only an app made with Electron has a main process"))?;
        let page = main.page().await?;
        let id = self.pages.lock().unwrap().add(page, &self.events);
        main.begin().await?;
        Ok(json!({ "page": id, "pid": browser.number().await }))
    }

    /// Gives a page the settings of the session.
    pub async fn set_up(&self, page: &Page) -> Result<()> {
        if let Some(proxy) = self.config.proxy.as_ref().or(self.config.launch.proxy.as_ref())
            && let Some(username) = &proxy.username
        {
            let password = proxy.password.clone();
            page.sign_in_at_proxy(Credentials { username: username.clone(), password, origin: None }).await?;
        }
        page.apply(&self.config.settings, &self.context).await?;
        Ok(())
    }

    async fn add(&self, page: Page) -> Result<PageId> {
        self.set_up(&page).await?;
        Ok(self.pages.lock().unwrap().add(page, &self.events))
    }

    /// The session's only tab, when it may be shared and nothing is using it any more.
    fn reusable_page(&self) -> Option<Page> {
        let mut pages = self.pages.lock().unwrap();
        if self.config.isolate || pages.next != 1 || self.is_altered.load(Ordering::Relaxed) {
            return None;
        }
        Arc::into_inner(pages.open.remove(&0)?)
    }

    /// The page that was opened last, of those that are still there and have a window.
    pub fn newest_page(&self) -> Option<(PageId, Arc<Page>)> {
        let pages = self.pages.lock().unwrap();
        let there = pages.open.iter().filter(|(_, page)| !page.is_closed() && !page.is_service());
        there.max_by_key(|(id, _)| **id).map(|(id, page)| (*id, Arc::clone(page)))
    }

    fn page(&self, id: PageId) -> Result<Arc<Page>> {
        let page = self.pages.lock().unwrap().open.get(&id).cloned();
        page.ok_or_else(|| PluginError::closed("the page is closed"))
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
    ("endpoint", "Where others can join the browser of a session that has a whole public one"),
    ("meet", "Begin with a session that has a whole browser; answers the pages it shows already"),
    ("begin_main", "Let an app made with Electron begin; answers the page id of its main process, which runs scripts"),
    ("hold_worker_requests", "Like `hold_requests`, for every service worker of the session"),
    ("new_page", "Open another tab; answers its page id"),
    ("close_page", "Close a tab"),
    ("begin_page", "Let the tab of a `window` event load, once the `calls` that set it up are made; answers whether it is there"),
    ("cancel_download", "Stop the download `id`"),
    ("cookies", "The cookies of every page of the session"),
    ("add_cookie", "Add or replace `cookie`"),
    ("goto", "Load `url` as if opened from `referrer`, until `until`"),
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
    ("glance", "The window as it is right now, as a base64 encoded JPEG"),
    ("look", "The page as an outline, and what is similar when nothing matches `target`"),
    ("set_files", "Choose the files at `paths` in the file input `target`"),
    ("forget_history", "Make the current document the only one in the history"),
    ("set_headers", "Send `headers` with every request of the page"),
    ("watch", "Send events of the `topic` network, console, dialog, filechooser or lifecycle"),
    ("hold_requests", "Send a `route` event for requests matching `patterns`, and hold them until decided"),
    ("decide_request", "Continue, fulfill or abort the held request `id`"),
    ("response_body", "The body of the answer to the request `id`"),
    ("answer_dialog", "Accept or dismiss the open dialog"),
    ("title", "The document title"),
    ("rest", "Wait until `timeout` is over, and say since when the document has not changed"),
    ("content", "The document's HTML"),
    (
        "evaluate",
        "Run a JavaScript `function` in the page with `argument`, the elements of `target` and `handles`; `keep` its answer there",
    ),
    ("release", "Forget an `object` that `evaluate` kept"),
    ("collect_garbage", "Free what the page no longer uses"),
    ("frame_element", "The element that shows the `frame`, kept in the page"),
    ("node_element", "The element with the browser's number `node` in `frame`, kept in the page"),
    ("content_frame", "The id of the frame that the kept `object` shows"),
    ("cdp_attach", "Open a connection that speaks the browser's own protocol, to the page or the `browser`; answers its id"),
    ("cdp_send", "Send the command `method` with `params` over the connection `session`"),
    ("cdp_detach", "Close the connection `session`"),
    ("wait_for_function", "Call a JavaScript `function` until it answers something other than null"),
    ("add_init_script", "Run `source` in every new document"),
    ("expose", "Run `source` in every document, where `__everytest_call(text)` sends a `call` event"),
    ("answer_call", "Run a JavaScript `function` with `argument` in the `context` a `call` event came from"),
    ("user_agent", "How the browser introduces itself when nobody asks for something else"),
    ("emulate", "Change the `settings` a session can be opened with"),
    ("tap", "Touch `target`"),
    ("tap_at", "Touch the page at `x`, `y`"),
    ("set_viewport", "Resize the page to `width` by `height`"),
    ("bring_to_front", "Make the tab the one in front"),
    ("pdf", "The page printed on `paper`, base64 encoded"),
    ("film", "Make a video of the page, `width` by `height`"),
    ("trace", "Begin the trace `recording` of the page, with `snapshots` and `pictures`; without a `recording`, end it"),
    ("snapshot", "Tell what the page looks like in the `phase` before or after `call`"),
    (
        "save_film",
        "Write the video of a page to `path`, also when the page is closed; with `stays` it goes on; answers when it begins, in seconds since 1970",
    ),
    ("screenshot", "A picture of the page or of `target`, base64 encoded"),
];

impl Plugin for Chromium {
    type Session = Session;

    fn name(&self) -> &str {
        "chromium"
    }

    fn version(&self) -> &str {
        env!("CARGO_PKG_VERSION")
    }

    fn kinds(&self) -> Vec<String> {
        vec!["browser".to_owned()]
    }

    fn options(&self) -> Option<Vec<Setting>> {
        settings(&[
            ("isolate", "Whether the session gets a context of the browser that nothing else has used"),
            ("settings", "What its pages see of the world: their size, language, place, permissions and more"),
            ("whole", "Whether it gets the browser itself, with the pages that are open from the start"),
            ("downloads", "The folder for the files that its pages download. Without one they get none"),
            ("holds_windows", "Whether windows that its pages open wait for `begin_page`"),
            ("owner", "Sessions with different owners never share a browser"),
            ("proxy", "What its requests go through: `server`, and maybe `bypass`, `username` and `password`"),
            ("launch", "Which browser it is, and how it is started"),
        ])
    }

    fn actions(&self) -> Vec<Action> {
        ACTIONS
            .iter()
            .map(|(name, about)| Action { name: (*name).into(), description: (*about).into(), kind: ActionKind::Act })
            .collect()
    }

    async fn prepare(&self, forecast: Forecast) -> Result<()> {
        let config: Config = forecast.config.as_ref().and_then(|config| from_json(Some(config)).ok()).unwrap_or_default();
        let desk = self.shared(&config.launch, 0);
        let cdp = desk.connection().await?;
        if forecast.sessions > 0 {
            for Owned { desk, .. } in self.owned.lock().unwrap().iter().filter(|owned| owned.desk.launch == config.launch) {
                desk.spares.lock().unwrap().forecast = Forecast { at_once: 1, ..forecast.clone() };
            }
            let mut spares = desk.spares.lock().unwrap();
            spares.expect(forecast);
            spares.usual = usual(&config.settings);
            spares.stock(&cdp);
        }
        // It has started once it answers.
        cdp.send(None, "Browser.getVersion", json!({})).await.map(drop)
    }

    async fn open(&self, config: Option<&RawValue>, events: Events) -> Result<Session> {
        let config: Config = if config.is_some() { from_json(config)? } else { Config::default() };
        let desk = self.desk(config.owner.as_deref(), &config.launch);
        self.end_retired().await;
        let session = desk.open(config, events).await;
        if session.is_err() {
            desk.sessions.fetch_sub(1, Ordering::Relaxed);
            if desk.launch.number.is_some() {
                self.shared.lock().unwrap().retain(|_, known| !Arc::ptr_eq(known, &desk));
            }
        }
        session
    }

    async fn call(&self, session: &Session, action: &str, params: Option<&RawValue>) -> Result<Json> {
        phases::spend(whole(action), self.answer(session, action, params)).await
    }

    async fn close(&self, session: &Session) -> Result<()> {
        session.desk.sessions.fetch_sub(1, Ordering::Relaxed);
        self.end_retired().await;
        let Some(context) = &session.context.0 else {
            self.shared.lock().unwrap().retain(|_, desk| !Arc::ptr_eq(desk, &session.desk));
            session.desk.stop().await;
            return Ok(());
        };
        session.cdp.ignore(context);
        if let Some(page) = session.reusable_page() {
            let (cdp, context) = (Arc::clone(&session.cdp), session.context.clone());
            let tab = tokio::spawn(async move {
                let clean = page.reset(&context, Instant::now() + RESET_TIMEOUT).await;
                if clean.is_ok_and(|clean| clean) {
                    return Some(Prepared { context, page });
                }
                drop(cdp.send(None, "Target.disposeBrowserContext", context.of(json!({}))));
                None
            });
            session.desk.used.lock().unwrap().push(Used { config: session.config.clone(), tab });
            return Ok(());
        }
        if let Some(page) = session.pages.lock().unwrap().open.get(&0) {
            session.desk.spares.lock().unwrap().usual.follows_requests = page.tab.is_followed();
        }
        let disposal = session.context.of(json!({}));
        drop(session.cdp.send(None, "Target.disposeBrowserContext", disposal));
        Ok(())
    }

    async fn shutdown(&self) {
        let owned = mem::take(&mut *self.owned.lock().unwrap()).into_iter().map(|owned| owned.desk);
        let shared = mem::take(&mut *self.shared.lock().unwrap()).into_values();
        let retired = mem::take(&mut *self.retired.lock().unwrap());
        for desk in owned.chain(shared).chain(retired) {
            desk.stop().await;
        }
    }
}

/// What the time of an action goes on if nothing more exact is known.
fn whole(action: &str) -> &'static str {
    match action {
        "goto" | "reload" | "wait_for_load" | "traverse" => phases::LOAD,
        "click" | "hover" | "drag" | "mouse_move" | "mouse_down" | "mouse_up" | "wheel" | "key_down" | "key_up" | "fill"
        | "insert_text" | "press" | "focus" | "blur" | "select_text" | "scroll_into_view" | "select" | "dispatch_event"
        | "set_files" | "tap" | "tap_at" => phases::INPUT,
        "evaluate" => phases::HANDLE,
        "wait_for_function" => phases::CONDITION,
        "rest" => phases::SLEEP,
        "screenshot" | "pdf" | "trace" | "film" | "save_film" => phases::EVIDENCE,
        "new_page" | "begin_page" => phases::START,
        "close_page" => phases::CLOSE,
        _ => phases::ENGINE,
    }
}

/// Whether an action needs a page that has come to life. The others go on beside that.
fn needs_life(action: &str) -> bool {
    match action {
        "goto" | "reload" | "traverse" | "wait_for" | "expect" | "read" | "look" | "title" | "content" | "types_secret"
        | "screenshot" | "pdf" | "frame_element" | "node_element" | "content_frame" => true,
        _ => matches!(whole(action), phases::INPUT | phases::HANDLE | phases::CONDITION),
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
    let deadline = if needs_life(action) { deadline + page.start_up().await } else { deadline };

    match action {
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
            to_json(&page.move_to(Point { x, y }, steps, deadline).await?)
        }
        "mouse_down" | "mouse_up" => {
            #[derive(Deserialize)]
            struct Press {
                #[serde(default)]
                button: Button,
                #[serde(default = "one")]
                count: u32,
            }
            let Press { button, count } = from_json(params)?;
            if action == "mouse_down" {
                page.mouse_down(button, count).await?
            } else {
                page.mouse_up(button, count, deadline).await?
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
            if action == "key_down" {
                page.catch_up_for(&key, 0).await;
            } else {
                page.catch_up().await;
            }
            let sent = if action == "key_down" { page.key_down(&key) } else { page.key_up(&key) };
            sent?.await?;
            to_json(&page.settle(&page.root(), deadline).await?)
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
            to_json(&page.insert_text(&text).await?)
        }
        "types_secret" => to_json(&page.types_secret(deadline).await?),
        "snapshot" => {
            let Wanted { call, phase, target } = from_borrowed(params)?;
            to_json(&page.snapshot(&call, phase, target).await)
        }
        "press" => {
            #[derive(Deserialize)]
            struct Press<'a> {
                key: String,
                #[serde(borrow)]
                target: Option<&'a RawValue>,
            }
            let Press { key, target } = from_borrowed(params)?;
            let Some(target) = target else {
                page.press(&key, deadline).await?;
                return to_json(&());
            };
            let known = OnceLock::new();
            let work = async {
                page.focus(target, deadline).await?;
                page.before_input(None, Some(target)).await;
                let mut typed = None;
                if key.chars().count() == 1 || key.contains('+') {
                    let is_secret = page.types_secret(deadline).await?.is_secret;
                    let _ = known.set(is_secret);
                    typed = Some(Typed { is_secret });
                }
                page.press(&key, deadline).await?;
                Ok(typed)
            };
            to_json(&page.typing(target, &key, &known, work).await?)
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
                // Pages often place what a click opened when they draw next.
                page.catch_up().await;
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
            if page.tab.state.borrow().has_document(&frame) {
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
        "collect_garbage" => page.send("HeapProfiler.collectGarbage", json!({})).await.map(drop).and_then(|()| to_json(&())),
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
                object: &'a str,
                frame: Option<&'a str>,
            }
            let Held { object, frame } = from_borrowed(params)?;
            if action == "content_frame" {
                return to_json(&page.content_frame(frame, object).await?);
            }
            page.release(frame, object);
            to_json(&())
        }
        "cdp_send" | "cdp_detach" => {
            #[derive(Deserialize)]
            struct Command<'a> {
                session: &'a str,
                #[serde(default)]
                method: Cow<'a, str>,
                #[serde(borrow)]
                params: Option<&'a RawValue>,
            }
            let Command { session, method, params } = from_borrowed(params)?;
            if action == "cdp_detach" {
                return to_json(&page.detach(session).await?);
            }
            page.tab.cdp.send(Some(session), &method, params.unwrap_or(RawValue::NULL)).await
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
        "tap" => to_json(&page.tap(target()?, &from_json(params)?, deadline).await?),
        "tap_at" => to_json(&page.tap_at(from_json(params)?, deadline).await?),
        "bring_to_front" => page.send("Page.bringToFront", json!({})).await,
        "forget_history" => page.send("Page.resetNavigationHistory", serde_json::json!({})).await,
        "set_headers" => {
            #[derive(Deserialize)]
            struct Headers {
                headers: serde_json::Value,
            }
            to_json(&page.set_headers(&from_json::<Headers>(params)?.headers).await?)
        }
        "watch" => {
            #[derive(Deserialize)]
            struct Watch {
                topic: Topic,
            }
            to_json(&page.watch(from_json::<Watch>(params)?.topic).await?)
        }
        "hold_requests" => {
            #[derive(Deserialize)]
            struct Hold {
                patterns: Vec<String>,
            }
            to_json(&page.hold_requests(&from_json::<Hold>(params)?.patterns).await?)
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
        "set_viewport" => to_json(&page.set_viewport(&from_json(params)?, None).await.map(drop)?),
        "pdf" => {
            #[derive(Deserialize)]
            struct Print<'a> {
                #[serde(borrow)]
                paper: &'a RawValue,
            }
            page.send("Page.printToPDF", from_borrowed::<Print>(params)?.paper).await
        }
        "screenshot" => page.take_picture(&from_json(params)?, deadline).await,
        _ => Err(PluginError::unsupported(action)),
    }
}

fn from_borrowed<'a, T: Deserialize<'a>>(params: Option<&'a RawValue>) -> Result<T> {
    serde_json::from_str(params.map_or("null", RawValue::get))
        .map_err(|e| PluginError::invalid(format!("invalid parameters: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIME: Duration = Duration::from_secs(5);

    fn told(method: &str, params: serde_json::Value) -> Vec<u8> {
        json!({ "method": method, "params": params }).to_string().into_bytes()
    }

    /// What Chrome says when an extension that it brings along starts its service worker.
    fn extension(context: Option<&str>) -> Vec<u8> {
        let mut target = json!({ "targetId": "worker", "type": "service_worker", "url": "chrome-extension://abc/thunk.js" });
        if let Some(context) = context {
            target["browserContextId"] = context.into();
        }
        told("Target.attachedToTarget", json!({ "sessionId": "of worker", "targetInfo": target, "waitingForDebugger": true }))
    }

    /// Lets everybody else do what they can do now.
    async fn rest() {
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
    }

    /// A browser that says yes to everything. `before` may say something before the answer to a command.
    async fn agree(cdp: Arc<Cdp>, mut commands: mpsc::UnboundedReceiver<Vec<u8>>, before: impl Fn(&str) -> Option<Vec<u8>>) {
        while let Some(command) = commands.recv().await {
            let command: serde_json::Value = serde_json::from_slice(&command).unwrap();
            let method = command["method"].as_str().unwrap();
            if let Some(message) = before(method) {
                cdp.hear(&message);
                rest().await;
            }
            let result = match method {
                "Target.createBrowserContext" => json!({ "browserContextId": "new" }),
                "Target.createTarget" => json!({ "targetId": "tab" }),
                "Target.attachToTarget" => json!({ "sessionId": "of tab" }),
                _ => json!({}),
            };
            cdp.hear(json!({ "id": command["id"], "result": result }).to_string().as_bytes());
        }
    }

    #[tokio::test]
    async fn a_service_worker_that_starts_first_is_not_taken_for_the_page() {
        let (cdp, commands) = Cdp::new();
        let is_setting_up = |method: &str| method == "Emulation.setDeviceMetricsOverride";
        tokio::spawn(agree(Arc::clone(&cdp), commands, move |method| is_setting_up(method).then(|| extension(Some("ours")))));
        let context = ContextId(Some("ours".to_owned()));
        let page = Page::open(&cdp, &context).await.unwrap();
        let config = serde_json::from_value(json!({ "settings": { "viewport": { "width": 800, "height": 600 } } })).unwrap();

        let desk = Desk::new(&Launch::default());
        let begun = Session::begin(&desk, cdp, Prepared { context, page }, config, Events::unheard());
        let session = tokio::time::timeout(TIME, begun).await.unwrap().unwrap();
        rest().await;

        let pages = session.pages.lock().unwrap();
        let mut known: Vec<_> = pages.open.iter().map(|(id, page)| (*id, page.target.as_str())).collect();
        known.sort_unstable();
        assert_eq!(known, [(0, "tab"), (1, "worker")]);
    }

    /// Opens one of `sessions` that share their tabs, while the last tab is `used` and another is ready, and says in which
    /// it is.
    async fn shared_context(
        sessions: usize,
        at_once: usize,
        used: impl FnOnce(Prepared) -> JoinHandle<Option<Prepared>>,
    ) -> ContextId {
        let (cdp, commands) = Cdp::new();
        tokio::spawn(agree(Arc::clone(&cdp), commands, |_| None));
        let tab = async |name: &str| {
            let context = ContextId(Some(name.to_owned()));
            Prepared { page: Page::open(&cdp, &context).await.unwrap(), context }
        };
        let (last, spare) = (tab("last").await, tab("spare").await);
        let config = Config { isolate: false, ..Config::default() };
        let desk = Desk::new(&Launch::default());
        desk.spares.lock().unwrap().expect(Forecast { sessions, at_once, config: None });
        desk.spares.lock().unwrap().ready.push_back(tokio::spawn(async { Ok(spare) }));
        desk.used.lock().unwrap().push(Used { config: config.clone(), tab: used(last) });
        rest().await;
        let opened = tokio::time::timeout(TIME, desk.open_in(cdp, config, Events::unheard())).await;
        opened.expect("it waits for the last tab").unwrap().context
    }

    #[tokio::test]
    async fn a_session_does_not_wait_for_a_tab_that_is_being_reset_while_one_more_is_ready() {
        let context = shared_context(80, 1, |_| tokio::spawn(std::future::pending())).await;
        assert_eq!(context.0.as_deref(), Some("spare"));
    }

    #[tokio::test]
    async fn a_session_like_the_last_one_need_not_tell_its_page_anything() {
        for (width, is_told) in [(800, false), (900, true)] {
            let (cdp, commands) = Cdp::new();
            let told = Arc::new(AtomicUsize::default());
            let count = Arc::clone(&told);
            tokio::spawn(agree(Arc::clone(&cdp), commands, move |method| {
                count.fetch_add(
                    usize::from(method.starts_with("Emulation.set") && method.ends_with("Override")),
                    Ordering::Relaxed,
                );
                None
            }));
            let config = |width| -> Config {
                let settings = json!({ "viewport": { "width": width, "height": 600 }, "locale": "en-US" });
                serde_json::from_value(json!({ "settings": settings })).unwrap()
            };
            let context = ContextId(Some("ours".to_owned()));
            let page = Page::open(&cdp, &context).await.unwrap();
            page.guess(usual(&config(800).settings), &context).await.unwrap();
            let before = told.load(Ordering::Relaxed);
            assert_eq!(before, 3);
            let desk = Desk::new(&Launch::default());
            let begun = Session::begin(&desk, cdp, Prepared { context, page }, config(width), Events::unheard());
            tokio::time::timeout(TIME, begun).await.unwrap().unwrap();
            assert_eq!(told.load(Ordering::Relaxed) > before, is_told, "{width}");
        }
    }

    #[tokio::test]
    async fn a_page_with_more_than_a_session_wants_is_not_given_to_it() {
        let given = json!({ "viewport": { "width": 390, "height": 390 }, "userAgent": "a phone", "locale": "fr-FR" });
        let other = json!({ "viewport": { "width": 800, "height": 600 }, "userAgent": "a desk", "locale": "de-DE" });
        let mut cases = vec![(other.clone(), "spare"), (json!({}), "new")];
        for name in ["viewport", "userAgent", "locale"] {
            let mut without = other.clone();
            without.as_object_mut().unwrap().remove(name);
            cases.push((without, "new"));
        }
        for (wanted, expected) in cases {
            let (cdp, commands) = Cdp::new();
            tokio::spawn(agree(Arc::clone(&cdp), commands, |_| None));
            let context = ContextId(Some("spare".to_owned()));
            let page = Page::open(&cdp, &context).await.unwrap();
            page.guess(serde_json::from_value(given.clone()).unwrap(), &context).await.unwrap();
            let desk = Desk::new(&Launch::default());
            desk.spares.lock().unwrap().ready.push_back(tokio::spawn(async { Ok(Prepared { context, page }) }));
            let config = serde_json::from_value(json!({ "settings": wanted })).unwrap();
            let opened = tokio::time::timeout(TIME, desk.open_in(cdp, config, Events::unheard())).await;
            assert_eq!(opened.unwrap().unwrap().context.0.as_deref(), Some(expected), "{wanted}");
        }
    }

    #[tokio::test]
    async fn few_sessions_and_several_at_once_wait_for_the_tab_that_is_being_reset() {
        for (sessions, at_once) in [(19, 1), (80, 4)] {
            let reset = async |last| {
                tokio::time::sleep(Duration::from_millis(50)).await;
                Some(last)
            };
            let context = shared_context(sessions, at_once, |last| tokio::spawn(reset(last))).await;
            assert_eq!(context.0.as_deref(), Some("last"), "{sessions} sessions, {at_once} at once");
        }
    }

    #[tokio::test]
    async fn a_session_prefers_a_tab_that_has_been_reset() {
        let context = shared_context(80, 1, |last| tokio::spawn(async { Some(last) })).await;
        assert_eq!(context.0.as_deref(), Some("last"));
    }

    #[tokio::test]
    async fn a_whole_browser_with_only_a_service_worker_gets_a_page() {
        let (cdp, commands) = Cdp::new();
        let desk = Desk::new(&Launch::default());
        *desk.rest.lock().unwrap() = Some(cdp.watch_rest());
        cdp.hear(&extension(None));
        cdp.has_met();
        tokio::spawn(agree(Arc::clone(&cdp), commands, |_| None));

        let session = Session::new(&desk, cdp, ContextId::default(), Config::default(), Events::unheard());
        let known = tokio::time::timeout(TIME, session.meet()).await.unwrap().unwrap();
        let pages = known.iter().filter(|page| page["is_service"] == false).count();
        assert_eq!((known.len(), pages), (2, 1));
    }
}
