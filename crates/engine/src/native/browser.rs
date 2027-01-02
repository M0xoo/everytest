//! Pages and locators, driven through the browser plugin.

use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    rc::{Rc, Weak},
    time::Duration,
};

use everytest_language::Name;
use everytest_protocol::{ErrorCode, Json, Method, PluginError, SessionId, Typed, from_json, mask::HIDDEN, phase};
use indexmap::{IndexMap, IndexSet};
use serde::Deserialize;
use serde_json::json;
use tokio::{
    sync::{Notify, OnceCell},
    time::{Instant, sleep},
};
use url::Url;

use super::{
    World,
    artifacts::{self, Filming, Video},
    cdp::CdpSession,
    clock::Clock,
    coverage::{Coverage, Recording},
    events,
    events::{ConsoleMessage, Dialog, Emitter, FileChooser, Listeners, WebError},
    exposed::{self, Exposed, Source},
    frames::{self, Frame, FrameLocator, Frames},
    glance,
    handles::{self, JsHandle, PageCall},
    har::{self, Plan, Recorder},
    history::{History, Storage},
    journal::{is_read, perform},
    launched::Browser,
    looks,
    network::{self, Routes, Traffic},
    overlays::Overlays,
    request::{Cookie, Jar, Requests, cookies_of, read_state, save_state},
    scripts, selector, settings,
    sockets::{self, Sockets},
    steps::{LastCall, Typing, Waiting, record, record_typing, spend, stop_here},
    tracing::Tracing,
    value::{Fields, Flow, Host, Local, Stop, Value},
    values::unpack,
    windows::{self, Download, Opened},
    wires::Wires,
    workers::Worker,
};
use crate::worker::PageView;

pub type Reply = Result<Option<Json>, PluginError>;

/// Turns a refused request into the error a test sees.
pub fn failed(title: &str, error: &PluginError) -> Stop {
    let name = if error.code == ErrorCode::Timeout { "TimeoutError" } else { "Error" };
    Stop::named(name, format!("{title}: {}", error.message))
}

pub fn parsed<T: serde::de::DeserializeOwned>(json: Option<&Json>) -> Result<T, PluginError> {
    from_json(json.map(AsRef::as_ref))
}

/// A browser context: one session of the plugin.
pub struct Context {
    this: Weak<Self>,
    browser: Rc<Browser>,
    /// The browser ends with it.
    is_whole: bool,
    is_closed: Cell<bool>,
    session: SessionId,
    options: Fields,
    urls: RefCell<IndexMap<u64, String>>,
    pages: RefCell<Vec<Rc<Page>>>,
    /// Errors no script on its pages caught.
    pub errors: RefCell<Vec<String>>,
    /// Where its pages have been, which is where they can have stored something.
    origins: RefCell<IndexSet<String>>,
    has_first_page: Cell<bool>,
    /// It was opened along with its first page, and ends with that.
    pub is_for_page: Cell<bool>,
    /// Sent with every request of its pages.
    headers: RefCell<Fields>,
    listeners: Listeners,
    routes: Routes,
    pub exposed: Exposed,
    pub sockets: Sockets,
    /// Who writes down what its pages ask for.
    recorders: RefCell<Vec<Rc<Recorder>>>,
    /// Events its pages have to tell, also those that are opened later.
    expected: RefCell<Vec<Name>>,
    /// The topics among them that the test asks for itself.
    needed: RefCell<HashSet<&'static str>>,
    pub init_scripts: RefCell<Vec<String>>,
    /// What the test changed about the settings it was opened with.
    changes: RefCell<Vec<serde_json::Value>>,
    /// Permissions by the origin that has them; without one, by all.
    granted: RefCell<IndexMap<Option<String>, IndexSet<String>>>,
    downloads: RefCell<Vec<Rc<Download>>>,
    agent: OnceCell<String>,
    /// The service workers, each with the page that stands for it.
    services: RefCell<Vec<(Rc<Page>, Rc<Worker>)>>,
    /// What stands for the main process of an app made with Electron.
    main: RefCell<Option<Rc<Page>>>,
    filming: Option<Filming>,
    /// Of its pages, also of those that are closed.
    pub videos: RefCell<Vec<Rc<Video>>>,
    pub tracing: Rc<Tracing>,
}

fn accepts_downloads(options: &Fields) -> bool {
    options.get("acceptDownloads").is_none_or(|accepts| accepts.is_nothing() || accepts.is_true())
}

impl Context {
    /// With `is_whole` it is the one that the browser has from the start, with the pages that are there.
    pub async fn open(browser: &Rc<Browser>, world: &Rc<World>, options: Fields, is_whole: bool) -> Flow<Rc<Self>> {
        for name in settings::MISSING {
            if options.get(*name).is_some_and(|value| !value.is_nothing()) {
                return Err(Stop::gap(format_args!("the option \"{name}\"")));
            }
        }
        browser.start(world).await?;
        let is_isolated = options.get("isolate").is_none_or(Value::is_true);
        let downloads = accepts_downloads(&options).then(|| windows::downloads_of(world));
        let settings = settings::from_options(&options);
        let mut config = json!({ "isolate": is_isolated, "settings": settings, "downloads": downloads, "holds_windows": true });
        if let Some(proxy) = options.get("proxy").map(settings::proxy).filter(|proxy| !proxy.is_nothing()) {
            config["proxy"] = proxy.to_json().unwrap_or_default();
        }
        if let Some(launch) = browser.config(world)? {
            config["launch"] = launch;
        }
        if is_whole {
            config["whole"] = true.into();
        }
        let about = config.clone();
        if world.modules.uses_clipboard.get() && !browser.is_alone() {
            config["owner"] = world.line.worker.to_string().into();
        }
        if world.modules.awaits_quiet.get() {
            config["settings"]["followsRequests"] = true.into();
        }
        let work = world.line.request(world, &browser.kind, Method::Open, None, None, &config);
        let opened = perform(world, || format!("open {about}"), false, None, work).await.unwrap_or_else(|_| Err(diverged()));
        let session =
            opened.and_then(|session| parsed(session.as_ref())).map_err(|error| failed("opening a browser context", &error))?;
        let headers = RefCell::new(self::options(options.get("extraHTTPHeaders")));
        let film = options.get("recordVideo").filter(|film| !film.is_nothing());
        let viewport = options.get("viewport").cloned().unwrap_or_default();
        let filming = film.map(|film| Filming::from_option(world, film, &viewport)).transpose()?;
        let needed = world.modules.needed_events.borrow().clone();
        let context = Rc::new_cyclic(|this| Self {
            this: Weak::clone(this),
            browser: Rc::clone(browser),
            is_whole,
            is_closed: Cell::new(false),
            session,
            options,
            urls: RefCell::default(),
            pages: RefCell::default(),
            errors: RefCell::default(),
            origins: RefCell::default(),
            has_first_page: Cell::new(!is_whole),
            is_for_page: Cell::default(),
            headers,
            listeners: Listeners::default(),
            routes: Routes::default(),
            exposed: Exposed::default(),
            sockets: Sockets::default(),
            recorders: RefCell::default(),
            needed: RefCell::new(needed.iter().filter_map(|event| events::topic_of(event).ok().flatten()).collect()),
            expected: needed.into(),
            init_scripts: RefCell::default(),
            changes: RefCell::default(),
            granted: RefCell::default(),
            downloads: RefCell::default(),
            agent: OnceCell::new(),
            services: RefCell::default(),
            main: RefCell::default(),
            filming,
            videos: RefCell::default(),
            tracing: Tracing::of_context(this),
        });
        world.line.contexts.borrow_mut().insert((Name::clone(&browser.kind), session), Rc::downgrade(&context));
        browser.note(&context);
        if let Some(test) = world.test() {
            test.contexts.borrow_mut().push(Rc::clone(&context));
        }
        let stored = context.options.get("storageState").cloned().unwrap_or_default();
        if !stored.is_nothing() {
            let stored = read_state(world, &stored)?;
            context.add_cookies(world, cookies_of(&stored)?).await?;
            context.fill_storage(world, &stored.field("origins")).await?;
        }
        let archive = context.options.get("recordHar").cloned().unwrap_or_default();
        if !archive.is_nothing() {
            context.record(world, Rc::new(Recorder::from_option(world, &context, &archive)?))?;
        }
        artifacts::trace_context(world, &context).await?;
        if world.console.is_followed() {
            context.expect(world, "request")?;
        }
        if is_whole {
            context.meet(world).await?;
        }
        Ok(context)
    }

    /// Finds the pages that are there already.
    async fn meet(self: &Rc<Self>, world: &Rc<World>) -> Flow<()> {
        #[derive(Deserialize)]
        struct Known {
            page: u64,
            url: String,
            is_service: bool,
            frames: Vec<frames::Told>,
        }
        let known = self.ask(world, "meet", &json!({})).await;
        let known: Vec<Known> =
            known.and_then(|known| parsed(known.as_ref())).map_err(|error| failed("meeting a browser", &error))?;
        for Known { page: id, url, is_service, frames } in known {
            if is_service {
                self.meet_service(world, id, url);
                continue;
            }
            let page = self.add_page(id);
            self.urls.borrow_mut().insert(id, url);
            for frame in frames {
                page.frames.update(frame);
            }
            self.equip(world, &page).await?;
        }
        Ok(())
    }

    fn meet_service(self: &Rc<Self>, world: &Rc<World>, id: u64, url: String) -> Rc<Worker> {
        let page = self.make_page(id);
        let worker = Worker::new(&page, None, url);
        self.services.borrow_mut().push((Rc::clone(&page), Rc::clone(&worker)));
        let expected = self.expected.borrow().clone();
        expected.iter().for_each(|event| drop(page.expect(world, event)));
        worker
    }

    /// Lets an app made with Electron begin. Answers a page that runs scripts in its main process, and the number of that.
    pub async fn begin_main(self: &Rc<Self>, world: &World) -> Flow<(Rc<Page>, Option<u32>)> {
        #[derive(Deserialize)]
        struct Begun {
            page: u64,
            pid: Option<u32>,
        }
        let begun = self.ask(world, "begin_main", &json!({})).await;
        let begun = begun.and_then(|begun| parsed(begun.as_ref())).map_err(|error| failed("electron.launch", &error));
        let Begun { page, pid } = begun?;
        let page = self.make_page(page);
        *self.main.borrow_mut() = Some(Rc::clone(&page));
        Ok((page, pid))
    }

    /// Lets a recorder hear of what goes on, until the context is closed.
    fn record(self: &Rc<Self>, world: &Rc<World>, recorder: Rc<Recorder>) -> Flow<()> {
        world.cannot_repeat();
        self.recorders.borrow_mut().push(recorder);
        self.need("request");
        self.need("load");
        self.expect(world, "request")?;
        self.expect(world, "load")
    }

    pub fn hear(&self, world: &Rc<World>, event: &str, data: Option<&Json>) {
        #[derive(Deserialize)]
        struct Told {
            page: u64,
            data: serde_json::Value,
        }
        #[derive(Deserialize)]
        struct Moved {
            page: u64,
            #[serde(default)]
            url: String,
            /// The document stays.
            #[serde(default)]
            within: bool,
        }
        match event {
            "page_error" => self.errors.borrow_mut().extend(parsed::<String>(data)),
            "url" => {
                if let Ok(Moved { page, url, within }) = parsed(data) {
                    if let Some(origin) = Url::parse(&url).ok().map(|url| url.origin()).filter(url::Origin::is_tuple) {
                        self.origins.borrow_mut().insert(origin.ascii_serialization());
                    }
                    self.urls.borrow_mut().insert(page, url);
                    if let Some(page) = self.page(page) {
                        if !within {
                            page.history.turn();
                        }
                        page.emit(world, "framenavigated", Value::Host(Frame::of(&page, None)));
                    }
                }
            }
            "window" => {
                if let Ok(Opened { page, opener }) = parsed(data)
                    && let Some(this) = self.this.upgrade()
                {
                    // A later attempt would have no such window.
                    world.cannot_repeat();
                    let opener = opener.and_then(|id| self.page(id));
                    let page = this.add_page(page);
                    page.preparing.set(1);
                    *page.opener.borrow_mut() = opener.as_ref().map(Rc::downgrade);
                    tokio::task::spawn_local(windows::welcome(Rc::clone(world), page, opener));
                }
            }
            "service_worker" => {
                #[derive(Deserialize)]
                struct Met {
                    page: u64,
                    url: String,
                }
                if let (Ok(Met { page, url }), Some(this)) = (parsed(data), self.this.upgrade()) {
                    let worker = this.meet_service(world, page, url);
                    self.tell(world, "serviceworker", &Value::Host(worker));
                }
            }
            "browser_gone" => self.browser.lose(world),
            "download_over" => {
                #[derive(Deserialize)]
                struct Over {
                    id: String,
                    completed: bool,
                }
                if let Ok(Over { id, completed }) = parsed(data) {
                    self.downloads
                        .borrow()
                        .iter()
                        .filter(|download| download.is(&id))
                        .for_each(|download| download.end(completed));
                }
            }
            "worker" | "worker_gone" => {
                #[derive(Deserialize)]
                struct Changed {
                    page: u64,
                    worker: String,
                    url: Option<String>,
                }
                if let Ok(Changed { page, worker, url }) = parsed(data)
                    && let Some(page) = self.page(page)
                {
                    page.follow_worker(world, worker, url);
                }
            }
            "frame" | "frame_gone" => {
                let Ok(Moved { page, .. }) = parsed(data) else { return };
                if let Some(page) = self.page(page) {
                    page.follow_frame(world, data);
                }
            }
            _ => {
                let Ok(Told { page, data }) = parsed(data) else { return };
                if let Some(page) = self.page(page) {
                    if matches!(event, "browser" | "input" | "picture" | "snapshot") {
                        return self.tracing.take(&page, event, &data);
                    }
                    page.hear(world, event, data);
                }
            }
        }
    }

    fn page(&self, id: u64) -> Option<Rc<Page>> {
        let services = self.services.borrow();
        let known = self.pages.borrow();
        let main = self.main.borrow();
        known.iter().chain(services.iter().map(|(page, _)| page)).chain(&*main).find(|page| page.id == id).cloned()
    }

    /// Something the test does.
    async fn request(self: &Rc<Self>, world: &World, action: &str, params: serde_json::Value) -> Reply {
        let page = params.get("page").and_then(serde_json::Value::as_u64).unwrap_or(0);
        let place = PagePlace { context: Rc::clone(self), id: page };
        let key = || {
            let mut asked = params.clone();
            // It depends on how much time was left, and on how much happened before.
            asked.as_object_mut().map(|asked| ["timeout", "traced"].map(|name| asked.remove(name)));
            json!([self.session, action, asked]).to_string()
        };
        let work = self.ask(world, action, &params);
        perform(world, key, is_read(action), Some(place), work).await.unwrap_or_else(|_| Err(diverged()))
    }

    /// Straight to the plugin, as no part of what the test does.
    pub async fn ask(&self, world: &World, action: &str, params: &serde_json::Value) -> Reply {
        world.line.request(world, &self.browser.kind, Method::Call, Some(self.session), Some(action), params).await
    }

    /// For requests that share the cookies of the pages.
    /// How the browser introduces itself. It is asked once.
    pub async fn user_agent(&self, world: &World) -> Flow<String> {
        let ask = async || {
            let agent = self.ask(world, "user_agent", &json!({})).await;
            agent.and_then(|agent| parsed(agent.as_ref())).map_err(|error| failed("reading the user agent", &error))
        };
        self.agent.get_or_try_init(ask).await.cloned()
    }

    pub async fn read_cookies(&self, world: &World) -> Flow<Vec<Cookie>> {
        let cookies = self.ask(world, "cookies", &json!({})).await;
        cookies.and_then(|cookies| parsed(cookies.as_ref())).map_err(|error| failed("reading the cookies", &error))
    }

    pub async fn write_cookie(&self, world: &World, cookie: &Cookie) {
        // A browser drops a cookie it does not accept without a word.
        let _ = self.ask(world, "add_cookie", &json!({ "cookie": cookie })).await;
    }

    async fn cookies(self: &Rc<Self>, world: &World) -> Flow<Vec<Cookie>> {
        let cookies = self.request(world, "cookies", json!({})).await;
        cookies.and_then(|cookies| parsed(cookies.as_ref())).map_err(|error| failed("context.cookies()", &error))
    }

    async fn add_cookies(self: &Rc<Self>, world: &World, cookies: Vec<Cookie>) -> Flow<()> {
        for cookie in cookies {
            let added = self.request(world, "add_cookie", json!({ "cookie": cookie })).await;
            added.map_err(|error| failed("context.addCookies()", &error))?;
        }
        Ok(())
    }

    async fn clear_cookies(self: &Rc<Self>, world: &World, only: &Value) -> Flow<()> {
        let [name, domain, path] = ["name", "domain", "path"].map(|part| only.field(part));
        for cookie in self.cookies(world).await? {
            if matches(&name, &cookie.name)? && matches(&domain, &cookie.domain)? && matches(&path, &cookie.path)? {
                // One that expired long ago replaces it, and is gone.
                self.add_cookies(world, vec![Cookie { value: String::new(), expires: 1.0, ..cookie }]).await?;
            }
        }
        Ok(())
    }

    async fn storage_state(self: &Rc<Self>, world: &Rc<World>) -> Flow<Value> {
        const READ: &str = "() => Object.entries({ ...localStorage }).map(([name, value]) => ({ name, value }))";
        let cookies = self.cookies(world).await?;
        let mut origins = Vec::new();
        let visited = self.origins.borrow().clone();
        for origin in visited {
            let is_there = |page: &&Rc<Page>| {
                !page.is_closed.get() && Url::parse(&page.url()).is_ok_and(|url| url.origin().ascii_serialization() == origin)
            };
            let page = self.pages.borrow().iter().find(is_there).cloned();
            let stored: Vec<serde_json::Value> = if let Some(page) = page {
                let stored = page.ask(world, "evaluate", params([("function", READ.into())]), None).await;
                let stored = stored.and_then(|stored| parsed(stored.as_ref()));
                stored.map_err(|error| failed("context.storageState()", &error))?
            } else {
                let page = self.open_page(world).await?;
                let stored = page.use_origin(world, &origin, READ, json!(null)).await;
                page.discard(world).await?;
                let stored = stored.and_then(|stored| parsed(stored.as_ref()));
                stored.map_err(|error| failed("context.storageState()", &error))?
            };
            if !stored.is_empty() {
                origins.push(json!({ "origin": origin, "localStorage": stored }));
            }
        }
        Ok(Value::from_json(&json!({ "cookies": cookies, "origins": origins })))
    }

    /// Starts its origins with what an earlier session had stored there.
    async fn fill_storage(self: &Rc<Self>, world: &Rc<World>, origins: &Value) -> Flow<()> {
        const WRITE: &str = "(items) => { for (const { name, value } of items) localStorage.setItem(name, value); }";
        let origins = if let Value::List(origins) = origins { origins.borrow().clone() } else { Vec::new() };
        let stored = |origin: &Value| origin.field("localStorage").to_json().filter(|items| items.get(0).is_some());
        let mut filled = origins.iter().filter_map(|origin| Some((origin.field("origin").to_text(), stored(origin)?))).peekable();
        if filled.peek().is_none() {
            return Ok(());
        }
        // In the first tab, before the test gets it.
        let page = self.add_page(0);
        let work = async {
            for (origin, items) in filled {
                page.use_origin(world, &origin, WRITE, items).await?;
            }
            page.ask(world, "goto", params([("url", "about:blank".into())]), None).await?;
            page.ask(world, "forget_history", Params::new(), None).await
        };
        let outcome = work.await.map(drop).map_err(|error| failed("restoring a stored session", &error));
        self.pages.borrow_mut().clear();
        outcome
    }

    /// Has its sites start over with what `stored` says.
    async fn replace_storage(self: &Rc<Self>, world: &Rc<World>, stored: &Value) -> Flow<()> {
        const REPLACE: &str = "async (items) => {
            localStorage.clear();
            for (const { name } of await indexedDB.databases()) indexedDB.deleteDatabase(name);
            for (const { name, value } of items) localStorage.setItem(name, value);
        }";
        self.clear_cookies(world, &Value::Undefined).await?;
        self.add_cookies(world, cookies_of(stored)?).await?;
        let mut origins: IndexMap<String, serde_json::Value> =
            self.origins.borrow().iter().map(|origin| (origin.clone(), json!([]))).collect();
        if let Value::List(given) = stored.field("origins") {
            for origin in &*given.borrow() {
                let items = origin.field("localStorage").to_json().filter(serde_json::Value::is_array);
                origins.insert(origin.field("origin").to_text(), items.unwrap_or_else(|| json!([])));
            }
        }
        if origins.is_empty() {
            return Ok(());
        }
        let page = self.open_page(world).await?;
        for (origin, items) in origins {
            let replaced = page.use_origin(world, &origin, REPLACE, items).await;
            replaced.map_err(|error| failed("context.setStorageState()", &error))?;
        }
        page.discard(world).await
    }

    /// Changes the settings of every page, also of those opened later.
    async fn change(self: &Rc<Self>, world: &World, method: &str, settings: serde_json::Value) -> Flow<Value> {
        self.changes.borrow_mut().push(settings.clone());
        let title = || format!("context.{method}()");
        let work = async {
            for page in self.open_pages() {
                page.ask(world, "emulate", params([("settings", settings.clone())]), None).await?;
            }
            Ok(())
        };
        record(world, title, "call", async { work.await.map_err(|error| failed(&title(), &error)) }).await?;
        Ok(Value::Undefined)
    }

    async fn grant(self: &Rc<Self>, world: &World, names: &Value, origin: &Value) -> Flow<Value> {
        let texts = |list: &Value| match list {
            Value::List(names) => names.borrow().iter().map(Value::to_text).collect(),
            _ => Vec::new(),
        };
        let origin = origin.as_text().map(ToString::to_string);
        let all: Vec<_> = {
            let mut granted = self.granted.borrow_mut();
            let known = granted.entry(origin.clone()).or_insert_with(|| match (&origin, self.options.get("permissions")) {
                (None, Some(given)) => texts(given).into_iter().collect(),
                _ => IndexSet::new(),
            });
            known.extend(texts(names));
            known.iter().cloned().collect()
        };
        self.change(world, "grantPermissions", json!({ "permissions": all, "origin": origin })).await
    }

    /// The service worker that is gone when `page` is, if that stands for one.
    fn forget_service(&self, page: &Rc<Page>) -> Option<Rc<Worker>> {
        let mut services = self.services.borrow_mut();
        services.extract_if(.., |(known, _)| Rc::ptr_eq(known, page)).next().map(|(_, worker)| worker)
    }

    fn add_page(self: &Rc<Self>, id: u64) -> Rc<Page> {
        let page = self.make_page(id);
        self.pages.borrow_mut().push(Rc::clone(&page));
        self.videos.borrow_mut().extend(self.filming.as_ref().map(|filming| filming.video(&self.this, id)));
        page
    }

    fn make_page(self: &Rc<Self>, id: u64) -> Rc<Page> {
        let limit = |name| self.options.get(name).and_then(Value::as_number);
        Rc::new(Page {
            id,
            context: Rc::clone(self),
            viewport: RefCell::new(self.options.get("viewport").cloned().unwrap_or(Value::Null)),
            action_timeout: Cell::new(limit("actionTimeout")),
            navigation_timeout: Cell::new(limit("navigationTimeout")),
            is_closed: Cell::new(false),
            opener: RefCell::default(),
            headers: RefCell::default(),
            listeners: Listeners::default(),
            topics: RefCell::default(),
            preparing: Cell::new(0),
            refused: RefCell::default(),
            needed: RefCell::default(),
            prepared: Notify::new(),
            traffic: Traffic::default(),
            sessions: RefCell::default(),
            routes: Routes::default(),
            exposed: Exposed::default(),
            sockets: Sockets::default(),
            overlays: Overlays::default(),
            recording: Recording::default(),
            frames: Frames::default(),
            media: RefCell::default(),
            workers: RefCell::default(),
            wires: Wires::default(),
            shown: looks::Shown::default(),
            history: History::default(),
            dialog: RefCell::default(),
        })
    }

    /// Another tab, after the first one that every session comes with.
    async fn open_page(self: &Rc<Self>, world: &World) -> Flow<Rc<Page>> {
        let opened = self.request(world, "new_page", json!({})).await;
        let id = opened.and_then(|page| parsed(page.as_ref())).map_err(|error| failed("context.newPage()", &error))?;
        Ok(self.add_page(id))
    }

    pub async fn new_page(self: &Rc<Self>, world: &Rc<World>) -> Flow<Rc<Page>> {
        let page = if self.has_first_page.replace(false) { self.add_page(0) } else { self.open_page(world).await? };
        self.equip(world, &page).await?;
        self.tell(world, "page", &Value::Host(Rc::clone(&page) as _));
        Ok(page)
    }

    /// Makes a page what those of this context are to be.
    async fn equip(self: &Rc<Self>, world: &Rc<World>, page: &Rc<Page>) -> Flow<()> {
        if let Some(filming) = &self.filming {
            page.tell_plugin(world, "film", filming.request()).await?;
        }
        if self.tracing.is_on() {
            self.tracing.meet(page);
            page.tell_plugin(world, "trace", self.tracing.request()).await?;
        }
        let scripts = self.init_scripts.borrow().clone();
        for source in scripts {
            let added = page.ask(world, "add_init_script", params([("source", source.into())]), None).await;
            added.map_err(|error| failed("context.addInitScript()", &error))?;
        }
        for source in self.exposed.scripts() {
            let exposed = page.ask(world, "expose", params([("source", source.into())]), None).await;
            exposed.map_err(|error| failed("context.exposeFunction()", &error))?;
        }
        let changes = self.changes.borrow().clone();
        for settings in changes {
            let changed = page.ask(world, "emulate", params([("settings", settings)]), None).await;
            changed.map_err(|error| failed("context.newPage()", &error))?;
        }
        for event in &*self.expected.borrow() {
            page.expect(world, event)?;
        }
        if !self.headers.borrow().is_empty() {
            page.send_headers(world).await?;
        }
        if !self.routes.patterns().is_empty() {
            page.hold_requests(world).await?;
        }
        Ok(())
    }

    pub fn accepts_downloads(&self) -> bool {
        accepts_downloads(&self.options)
    }

    /// Tells whoever listens to the context itself.
    pub fn tell(&self, world: &Rc<World>, event: &str, value: &Value) {
        self.listeners.emit(world, event, value);
    }

    pub fn open_pages(&self) -> Vec<Rc<Page>> {
        self.pages.borrow().iter().filter(|page| !page.is_closed.get()).cloned().collect()
    }

    pub fn is_closed(&self) -> bool {
        self.is_closed.get()
    }

    pub fn option(&self, name: &str) -> Value {
        self.options.get(name).cloned().unwrap_or_default()
    }

    /// What Playwright calls its browser.
    pub fn browser_name(&self) -> &str {
        &self.browser.kind
    }

    pub fn session(&self) -> SessionId {
        self.session
    }

    /// Whether the videos of its pages are what the `video` option of the test asks for.
    pub fn is_filmed_for_test(&self) -> bool {
        self.filming.as_ref().is_some_and(Filming::is_of_test)
    }

    /// Closes it for the test, which hears of it.
    pub async fn end(self: &Rc<Self>, world: &Rc<World>) -> Flow<()> {
        if self.is_closed.get() {
            return Ok(());
        }
        let pages = self.open_pages();
        artifacts::before_close(world, self).await;
        self.close(world).await?;
        pages.iter().for_each(|page| page.end(world));
        self.tell(world, "close", &Value::Host(Rc::clone(self) as _));
        // Listeners hear of it before the test goes on.
        tokio::task::yield_now().await;
        Ok(())
    }

    pub async fn close(&self, world: &Rc<World>) -> Flow<()> {
        let recorders = self.recorders.take();
        for recorder in recorders {
            recorder.finish(world, self).await?;
        }
        let videos = self.videos.borrow().clone();
        for video in videos {
            // A page that never showed anything has none.
            let _ = video.save(world).await;
            video.end();
        }
        self.is_closed.set(true);
        world.line.contexts.borrow_mut().remove(&(Name::clone(&self.browser.kind), self.session));
        // Its pages know it and it knows them.
        self.pages.borrow().iter().for_each(|page| page.history.forget());
        self.pages.borrow_mut().clear();
        self.services.borrow_mut().clear();
        self.main.take();
        self.downloads.take().iter().for_each(|download| download.forget());
        let closed = world.line.request(world, &self.browser.kind, Method::Close, Some(self.session), None, &json!(null)).await;
        if self.is_whole {
            self.browser.lose(world);
        }
        closed.map(drop).map_err(|error| failed("closing the browser context", &error))
    }

    fn base(&self) -> Option<Url> {
        Url::parse(self.options.get("baseURL")?.as_text()?).ok()
    }

    pub fn resolve(&self, url: &str) -> String {
        match self.base() {
            Some(base) => base.join(url).map(Into::into),
            None => Url::parse(url).map(Into::into),
        }
        .unwrap_or_else(|_| url.to_owned())
    }

    /// What a page's address has to be like: a pattern, or an address with its glob characters turned into one.
    pub fn url_pattern(&self, expected: &Value) -> Flow<Value> {
        let Some(text) = expected.as_text() else { return Ok(expected.clone()) };
        let is_glob = text.contains('*') || (text.contains('{') && text.contains('}'));
        if !is_glob {
            return Ok(self.resolve(text).into());
        }
        let glob = if text.starts_with('*') || self.base().is_none() {
            text.to_string()
        } else {
            self.resolve(text).replace("%7B", "{").replace("%7D", "}")
        };
        super::builtins::regex(format!("^{}$", selector::glob(&glob)).into(), "".into())
    }
}

/// Whether `text` is what a filter asks for: a text, a pattern, or nothing in particular.
fn matches(wanted: &Value, text: &str) -> Flow<bool> {
    match wanted {
        Value::Undefined => Ok(true),
        Value::Text(wanted) => Ok(&**wanted == text),
        Value::Regex(regex) => Ok(regex.matches(text)),
        _ => Err(Stop::type_error("expected a text or a pattern")),
    }
}

/// The cookies a test adds, each with a url or a domain and a path.
fn placed_cookies(cookies: &Value) -> Flow<Vec<Cookie>> {
    let Value::List(cookies) = cookies else { return Err(Stop::type_error("expected a list of cookies")) };
    let place = |cookie: &Value| {
        let mut given = cookie.to_json().unwrap_or_default();
        let is_placed = ["domain", "path"].iter().all(|part| given[part].as_str().is_some_and(|part| !part.is_empty()));
        if let Some(url) = cookie.field("url").as_text() {
            let url = Url::parse(url).map_err(|_| Stop::error(format!("{url} is not an address")))?;
            let folder = &url.path()[..=url.path().rfind('/').unwrap_or(0)];
            let place = [("domain", json!(url.host_str())), ("path", json!(folder)), ("secure", json!(url.scheme() == "https"))];
            for (name, value) in place {
                if given[name].is_null() {
                    given[name] = value;
                }
            }
        } else if !is_placed {
            return Err(Stop::error("context.addCookies(): Cookie should have a url or a domain/path pair"));
        }
        serde_json::from_value(given).map_err(|error| Stop::error(format!("context.addCookies(): {error}")))
    };
    cookies.borrow().iter().map(place).collect()
}

/// The answer to a call that no longer matches the one it repeats. The run is given up, so nobody reads it.
pub fn diverged() -> PluginError {
    PluginError::closed("the test changed before the step it stopped at")
}

/// A page, whichever object stands for it.
#[derive(Clone)]
pub struct PagePlace {
    context: Rc<Context>,
    id: u64,
}

impl PagePlace {
    pub fn is_same(&self, other: &Self) -> bool {
        self.context.session == other.context.session && self.id == other.id
    }

    pub fn url(&self) -> Option<String> {
        self.context.urls.borrow().get(&self.id).cloned()
    }

    pub fn restore(&self, url: Option<String>) {
        let mut urls = self.context.urls.borrow_mut();
        match url {
            Some(url) => drop(urls.insert(self.id, url)),
            None => drop(urls.shift_remove(&self.id)),
        }
    }

    async fn call(&self, world: &World, action: &str, mut asked: Params) -> Reply {
        asked.insert("page".to_owned(), self.id.into());
        asked.insert("timeout".to_owned(), world.time_left(None).into());
        self.context.ask(world, action, &asked.into()).await
    }

    /// What its document has in its storages.
    pub async fn stored(&self, world: &World) -> Option<serde_json::Value> {
        const READ: &str = "() => [{ ...localStorage }, { ...sessionStorage }]";
        parsed(self.call(world, "evaluate", params([("function", READ.into())])).await.ok()?.as_ref()).ok()
    }

    /// Loads the page again, with what it had stored.
    pub async fn reload(&self, world: &World, stored: Option<serde_json::Value>) {
        const WRITE: &str = "(stored) => {
            for (const [index, storage] of [localStorage, sessionStorage].entries()) {
                storage.clear();
                for (const [name, value] of Object.entries(stored[index])) storage.setItem(name, value);
            }
        }";
        // Whatever goes wrong here shows in the next step.
        if let Some(stored) = stored {
            let _ = self.call(world, "evaluate", params([("function", WRITE.into()), ("argument", stored)])).await;
        }
        let _ = self.call(world, "reload", Params::new()).await;
    }
}

impl Host for Context {
    fn kind(&self) -> &'static str {
        "context"
    }

    fn get(&self, name: &str) -> Option<Value> {
        let this = self.this.upgrade()?;
        match name {
            "request" => Requests::with(self.options.clone(), Jar::Browser(this)).ok(),
            "clock" => Some(Value::Host(Rc::new(Clock(this)))),
            "tracing" => Some(Value::Host(Rc::clone(&self.tracing) as _)),
            _ => None,
        }
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "newPage" => Value::Host(self.new_page(&world).await?),
                "newCDPSession" => match argument(&arguments, 0).as_host::<Page>() {
                    Some(page) => Value::Host(CdpSession::open(&page, &world, false).await?),
                    None => return Err(Stop::gap("newCDPSession() for a frame")),
                },
                "browser" => Value::Host(Rc::clone(&self.browser) as _),
                "serviceWorkers" => {
                    Value::list(self.services.borrow().iter().map(|(_, worker)| Value::Host(Rc::clone(worker) as _)))
                }
                "pages" => Value::list(self.open_pages().into_iter().map(|page| Value::Host(page))),
                "setExtraHTTPHeaders" => {
                    *self.headers.borrow_mut() = options(arguments.first());
                    for page in self.open_pages() {
                        page.send_headers(&world).await?;
                    }
                    Value::Undefined
                }
                "addInitScript" => {
                    let source = scripts::init_script(&world, &argument(&arguments, 0), &argument(&arguments, 1))?;
                    self.init_scripts.borrow_mut().push(source.clone());
                    let title = || "context.addInitScript()".to_owned();
                    for page in self.open_pages() {
                        page.step(&world, title, "add_init_script", params([("source", source.as_str().into())]), None).await?;
                    }
                    Value::Undefined
                }
                "routeFromHAR" => {
                    play_back(&self, &self.routes, &self, None, &world, &arguments).await?;
                    Value::Undefined
                }
                "route" | "unroute" | "unrouteAll" => {
                    change_routes(&self, &self.routes, &world, &method, &arguments, &self).await?;
                    Value::Undefined
                }
                "routeWebSocket" => {
                    let asked = route_sockets(&self.sockets, &self.exposed, &self, &world, &arguments)?;
                    for page in self.open_pages() {
                        page.step(&world, || "context.routeWebSocket()".into(), "expose", asked.clone(), None).await?;
                    }
                    Value::Undefined
                }
                "exposeBinding" | "exposeFunction" => {
                    let script = expose(&self.exposed, &world, &method, &arguments, &self.open_pages())?;
                    let title = || format!("context.{method}('{}')", argument(&arguments, 0).label());
                    for page in self.open_pages() {
                        page.step(&world, title, "expose", params([("source", script.as_str().into())]), None).await?;
                    }
                    Value::Undefined
                }
                "close" => {
                    self.end(&world).await?;
                    Value::Undefined
                }
                "grantPermissions" => {
                    let origin = argument(&arguments, 1).field("origin");
                    self.grant(&world, &argument(&arguments, 0), &origin).await?
                }
                "clearPermissions" => {
                    self.granted.borrow_mut().clear();
                    self.change(&world, &method, json!({ "permissions": [] })).await?
                }
                "setGeolocation" => {
                    let place = argument(&arguments, 0).to_json();
                    self.change(&world, &method, json!({ "geolocation": place })).await?
                }
                "setHTTPCredentials" => {
                    let known = argument(&arguments, 0);
                    // Without a name there are none.
                    let known = if known.is_nothing() {
                        json!({ "username": "", "password": "" })
                    } else {
                        settings::credentials(&known)
                    };
                    self.change(&world, &method, json!({ "httpCredentials": known })).await?
                }
                "setStorageState" => {
                    let stored = read_state(&world, &argument(&arguments, 0))?;
                    self.replace_storage(&world, &stored).await?;
                    Value::Undefined
                }
                "setOffline" => {
                    let is_offline = argument(&arguments, 0).is_true();
                    self.change(&world, &method, json!({ "offline": is_offline })).await?
                }
                "cookies" => {
                    let first = argument(&arguments, 0);
                    let urls = match &first {
                        Value::List(urls) => urls.borrow().iter().map(Value::to_text).collect(),
                        Value::Undefined => Vec::new(),
                        url => vec![url.to_text()],
                    };
                    let urls: Vec<_> = urls.iter().filter_map(|url| Url::parse(url).ok()).collect();
                    let mut cookies = record(&world, || "context.cookies()".into(), "call", self.cookies(&world)).await?;
                    cookies.retain(|cookie| first.is_nothing() || urls.iter().any(|url| cookie.is_sent_to(url)));
                    Value::from_json(&json!(cookies))
                }
                "addCookies" => {
                    let added = async { self.add_cookies(&world, placed_cookies(&argument(&arguments, 0))?).await };
                    record(&world, || "context.addCookies()".into(), "call", added).await?;
                    Value::Undefined
                }
                "clearCookies" => {
                    let only = argument(&arguments, 0);
                    record(&world, || "context.clearCookies()".into(), "call", self.clear_cookies(&world, &only)).await?;
                    Value::Undefined
                }
                "storageState" => {
                    let state = record(&world, || "context.storageState()".into(), "call", self.storage_state(&world)).await?;
                    save_state(&world, state, &argument(&arguments, 0).field("path"))?
                }
                _ => match events::call(&self, &world, &method, &arguments).await {
                    Some(outcome) => outcome?,
                    None => return Err(Stop::gap(format_args!("context.{method}()"))),
                },
            })
        })
    }
}

impl Emitter for Context {
    fn listeners(&self) -> &Listeners {
        &self.listeners
    }

    fn expect(self: &Rc<Self>, world: &Rc<World>, event: &str) -> Flow<()> {
        events::topic_of(event)?;
        self.expected.borrow_mut().push(event.into());
        self.open_pages().iter().try_for_each(|page| page.expect(world, event))
    }

    fn need(&self, event: &str) {
        self.needed.borrow_mut().extend(events::topic_of(event).ok().flatten());
    }

    fn patience(&self) -> Option<f64> {
        self.options.get("actionTimeout").and_then(Value::as_number)
    }
}

/// Notes a function that `pages` are to call, and answers with the script that lets them.
fn expose(exposed: &Exposed, world: &World, method: &str, arguments: &[Value], pages: &[Rc<Page>]) -> Flow<String> {
    let name = argument(arguments, 0).to_text();
    // Whatever it remembers would be missing when the test goes on without its first steps.
    world.cannot_repeat();
    if argument(arguments, 2).field("handle").is_true() {
        return Err(Stop::gap("exposeBinding() with a handle"));
    }
    if pages.iter().any(|page| page.exposed.has(&name) || page.context.exposed.has(&name)) {
        return Err(Stop::error(format!("{method}: Function \"{name}\" has been already registered")));
    }
    let source = if method == "exposeBinding" { Source::Described } else { Source::Nothing };
    exposed.add(&name, argument(arguments, 1), source);
    Ok(exposed::script(&name))
}

/// `routeFromHAR` of a page or a context.
async fn play_back(
    owner: &Rc<impl Host>,
    routes: &Routes,
    context: &Rc<Context>,
    page: Option<u64>,
    world: &Rc<World>,
    arguments: &[Value],
) -> Flow<()> {
    match har::plan(world, context, page, arguments)? {
        Plan::Record(recorder) => context.record(world, recorder),
        Plan::Play { url, handler } => {
            let url = if url.is_nothing() { "**/*".into() } else { url };
            change_routes(owner, routes, world, "route", &[url, handler], context).await
        }
    }
}

/// Notes a rule about web sockets, and answers with what lets a page follow it.
fn route_sockets(
    sockets: &Sockets,
    exposed: &Exposed,
    context: &Rc<Context>,
    world: &World,
    arguments: &[Value],
) -> Flow<Params> {
    world.cannot_repeat();
    sockets.add(world, sockets::pattern(context, &argument(arguments, 0))?, argument(arguments, 1));
    if !exposed.has(sockets::LINE) {
        exposed.add(sockets::LINE, Value::native("socket", sockets::hear), Source::Caller);
    }
    Ok(params([("source", exposed::script(sockets::LINE).into())]))
}

/// `route`, `unroute` and `unrouteAll` of a page or a context.
async fn change_routes(
    owner: &Rc<impl Host>,
    routes: &Routes,
    world: &Rc<World>,
    method: &str,
    arguments: &[Value],
    context: &Rc<Context>,
) -> Flow<()> {
    let (url, handler) = (argument(arguments, 0), argument(arguments, 1));
    match method {
        "route" => {
            let times = argument(arguments, 2).field("times");
            let wanted = context.url_pattern(&url)?;
            routes.add(world, url.clone(), wanted, handler, super::builtins::index(&times));
        }
        "unroute" => routes.remove(&url, &handler),
        _ => {}
    }
    let shown = if method == "unrouteAll" { String::new() } else { format!("'{}'", url.label()) };
    record(world, || format!("{}.{method}({shown})", owner.kind()), "call", async {
        if method == "unrouteAll" {
            routes.clear_as(&url.field("behavior")).await;
        }
        for page in context.open_pages() {
            page.hold_requests(world).await?;
        }
        if owner.kind() == "context" {
            let held = context.ask(world, "hold_worker_requests", &json!({ "patterns": routes.patterns() })).await;
            held.map_err(|error| failed("context.route()", &error))?;
        }
        Ok(())
    })
    .await
}

pub struct Page {
    id: u64,
    pub context: Rc<Context>,
    viewport: RefCell<Value>,
    pub action_timeout: Cell<Option<f64>>,
    pub navigation_timeout: Cell<Option<f64>>,
    is_closed: Cell<bool>,
    /// The page that opened this one.
    opener: RefCell<Option<Weak<Page>>>,
    /// Sent with its requests, besides those of the context.
    headers: RefCell<Fields>,
    listeners: Listeners,
    /// What the plugin watches for it.
    topics: RefCell<HashSet<&'static str>>,
    /// How much there still is to do before the next step of the test.
    preparing: Cell<usize>,
    /// What the browser cannot do, and the topic if it is about events. The next step fails for it if the test needs it.
    refused: RefCell<Vec<(Option<String>, PluginError)>>,
    /// The topics that the test asks for itself. Others are only for what EveryTest shows.
    needed: RefCell<HashSet<&'static str>>,
    prepared: Notify,
    pub traffic: Traffic,
    pub sessions: RefCell<Vec<Weak<CdpSession>>>,
    routes: Routes,
    pub exposed: Exposed,
    pub sockets: Sockets,
    overlays: Overlays,
    pub recording: Recording,
    pub frames: Frames,
    /// What `emulateMedia` was asked for.
    media: RefCell<Fields>,
    workers: RefCell<Vec<Rc<Worker>>>,
    wires: Wires,
    pub shown: looks::Shown,
    pub history: History,
    /// The one that is open.
    dialog: RefCell<Option<Rc<Dialog>>>,
}

impl Emitter for Page {
    fn listeners(&self) -> &Listeners {
        &self.listeners
    }

    fn expect(self: &Rc<Self>, world: &Rc<World>, event: &str) -> Flow<()> {
        if let Some(topic) = events::topic_of(event)?
            && self.topics.borrow_mut().insert(topic)
        {
            self.prepare(world, "watch", json!({ "topic": topic }));
        }
        Ok(())
    }

    fn need(&self, event: &str) {
        self.needed.borrow_mut().extend(events::topic_of(event).ok().flatten());
    }

    fn patience(&self) -> Option<f64> {
        self.action_timeout.get()
    }
}

/// What `launchOptions.slowMo` makes slower.
const SLOWED: &[&str] = &[
    "blur",
    "check",
    "clear",
    "click",
    "dblclick",
    "dispatchEvent",
    "down",
    "dragAndDrop",
    "dragTo",
    "fill",
    "focus",
    "goBack",
    "goForward",
    "goto",
    "hover",
    "insertText",
    "move",
    "press",
    "pressSequentially",
    "reload",
    "scrollIntoViewIfNeeded",
    "selectOption",
    "selectText",
    "setChecked",
    "setInputFiles",
    "tap",
    "type",
    "uncheck",
    "up",
    "wheel",
];

/// Waits after an action for as long as the project wants, so that a person can follow, or a slow page.
pub async fn slow_down(world: &World, kind: &str, method: &str) {
    let is_action = matches!(kind, "page" | "frame" | "locator" | "elementHandle" | "keyboard" | "mouse" | "touchscreen");
    if is_action
        && SLOWED.contains(&method)
        && let Some(pause) = world.option("launchOptions").field("slowMo").as_number().filter(|pause| *pause > 0.0)
    {
        let work = async {
            spend(world, phase::SLEEP, Some("slowMo"), sleep(milliseconds(pause))).await;
            Flow::Ok(())
        };
        let _ = perform(world, || "slowMo".into(), false, None, work).await;
    }
}

/// The fields of an options argument.
pub fn options(value: Option<&Value>) -> Fields {
    match value {
        Some(Value::Object(object)) => object.fields.borrow().clone(),
        _ => Fields::default(),
    }
}

pub fn milliseconds(number: f64) -> Duration {
    Duration::try_from_secs_f64(number / 1000.0).unwrap_or_default()
}

pub type Params = serde_json::Map<String, serde_json::Value>;

/// The fields that are set, for sending them on.
pub fn sent(fields: &Fields) -> Params {
    fields.iter().filter_map(|(name, value)| Some((name.to_string(), value.to_json()?))).collect()
}

/// Leaves out what is null, which plugins take for a missing field anyway.
pub fn params<const N: usize>(fields: [(&str, serde_json::Value); N]) -> Params {
    fields.into_iter().filter(|(_, value)| !value.is_null()).map(|(name, value)| (name.to_owned(), value)).collect()
}

/// A result as it is in JSON.
pub fn plain(reply: Option<Json>) -> Value {
    parsed::<serde_json::Value>(reply.as_ref()).map(|json| Value::from_json(&json)).unwrap_or_default()
}

pub fn argument(arguments: &[Value], at: usize) -> Value {
    arguments.get(at).cloned().unwrap_or_default()
}

impl Page {
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Straight to the plugin, as no step of the test.
    pub async fn tell_plugin(&self, world: &World, action: &str, asked: serde_json::Value) -> Flow<Option<Json>> {
        self.request_plugin(world, action, asked).await.map_err(|error| failed(action, &error))
    }

    async fn request_plugin(&self, world: &World, action: &str, mut asked: serde_json::Value) -> Reply {
        asked["page"] = self.id.into();
        asked["timeout"] = world.time_left(None).into();
        self.context.ask(world, action, &asked).await
    }

    /// Does nothing for a while. The plugin says since when the page has not changed.
    async fn rest(&self, world: &World, pause: Duration) {
        const LONG: Duration = Duration::from_millis(100);
        const WAY_BACK: Duration = Duration::from_millis(20);
        let pause = sleep(pause);
        tokio::pin!(pause);
        let left = pause.deadline().saturating_duration_since(Instant::now());
        if left >= LONG {
            let asked = json!({ "page": self.id, "timeout": (left - WAY_BACK).as_millis() });
            tokio::select! {
                () = &mut pause => return,
                _ = self.context.ask(world, "rest", &asked) => {}
            }
        }
        pause.await;
    }

    /// Asks for something that has to be in place before the next step.
    fn prepare(self: &Rc<Self>, world: &Rc<World>, action: &'static str, asked: serde_json::Value) {
        self.preparing.set(self.preparing.get() + 1);
        let (page, world) = (Rc::clone(self), Rc::clone(world));
        tokio::task::spawn_local(async move {
            // A page that is gone says so in the next step.
            let topic = asked["topic"].as_str().map(str::to_owned);
            if let Err(error) = page.request_plugin(&world, action, asked).await
                && error.code == ErrorCode::Unsupported
            {
                let problem = format!("the browser answered `{action}`, which the test needs, with: {}", error.message);
                page.refused.borrow_mut().push((topic, PluginError::new(error.code, problem)));
            }
            page.is_ready();
        });
    }

    async fn is_prepared(&self) -> Result<(), PluginError> {
        loop {
            let prepared = self.prepared.notified();
            if self.preparing.get() == 0 {
                return self.what_is_missing().map_or(Ok(()), Err);
            }
            prepared.await;
        }
    }

    /// The next refusal that matters to the test.
    fn what_is_missing(&self) -> Option<PluginError> {
        let mut refused = self.refused.borrow_mut();
        let is_needed = |topic: &str| self.needed.borrow().contains(topic) || self.context.needed.borrow().contains(topic);
        let at = refused.iter().position(|(topic, _)| topic.as_deref().is_none_or(is_needed))?;
        let (topic, error) = refused.remove(at);
        // Whoever asks for it again hears the same.
        if let Some(topic) = topic {
            self.topics.borrow_mut().remove(topic.as_str());
        }
        Some(error)
    }

    async fn hold_requests(self: &Rc<Self>, world: &Rc<World>) -> Flow<()> {
        // What a route changed about the page cannot be had again without it.
        world.cannot_repeat();
        let patterns: Vec<_> = self.routes().iter().flat_map(|routes| routes.patterns()).collect();
        self.prepare(world, "hold_requests", json!({ "patterns": patterns }));
        self.is_prepared().await.map_err(|error| failed("page.route()", &error))
    }

    pub fn routes(&self) -> [&Routes; 2] {
        [&self.routes, &self.context.routes]
    }

    pub async fn read_response<T: serde::de::DeserializeOwned>(
        self: &Rc<Self>,
        world: &World,
        id: &str,
        is_step: bool,
    ) -> Flow<T> {
        const ACTION: &str = "response_body";
        if !is_step {
            let body = self.tell_plugin(world, ACTION, json!({ "id": id })).await?;
            return parsed(body.as_ref()).map_err(|error| failed("reading a response", &error));
        }
        let body = self.ask(world, ACTION, params([("id", id.into())]), None).await;
        body.and_then(|body| parsed(body.as_ref())).map_err(|error| failed("reading a response", &error))
    }

    fn hear(self: &Rc<Self>, world: &Rc<World>, event: &str, data: serde_json::Value) {
        let page = Rc::downgrade(self);
        match event {
            "page_gone" => {
                if let Some(worker) = self.context.forget_service(self) {
                    return worker.end(world);
                }
                self.end(world);
            }
            "download" => {
                world.cannot_repeat();
                let download = Download::new(world, self, &data);
                self.context.downloads.borrow_mut().push(Rc::clone(&download));
                self.emit(world, event, Value::Host(download));
            }
            "route" => network::handle(world, self, &data),
            "cdp" => {
                let sessions = self.sessions.borrow().clone();
                sessions.iter().filter_map(Weak::upgrade).for_each(|session| session.hear(world, &data));
            }
            "console" => {
                let worker = self.worker_of(data["frame"].as_str());
                let message = Value::Host(Rc::new(ConsoleMessage { page, worker: worker.clone(), sent: data }));
                if let Some(worker) = worker {
                    worker.tell(world, event, &message);
                }
                self.emit(world, event, message);
            }
            "call" => drop(tokio::task::spawn_local(exposed::answer(Rc::clone(world), Rc::clone(self), data))),
            "domcontentloaded" | "load" => {
                let this = Value::Host(Rc::clone(self) as _);
                self.emit(world, event, this.clone());
                if event == "load" {
                    self.context.tell(world, "pageload", &this);
                }
            }
            "crash" => {
                self.emit(world, event, Value::Host(Rc::clone(self) as _));
                self.listeners.end_waits(event, &Stop::error("Page crashed"));
            }
            "socket" => {
                if let Some(socket) = self.wires.hear(world, self, data) {
                    self.emit(world, "websocket", socket);
                }
            }
            "dialog_closed" => {
                if let Some(dialog) = self.dialog.take() {
                    self.emit(world, "dialogclosed", Value::Host(dialog));
                }
            }
            "exception" => {
                let error = events::thrown(&data);
                self.context.tell(world, "weberror", &Value::Host(Rc::new(WebError { page, error: error.clone() })));
                self.emit(world, "pageerror", error);
            }
            "file_chooser" => drop(self.emit(world, "filechooser", Value::Host(Rc::new(FileChooser { page, sent: data })))),
            "dialog" => {
                let dialog = Rc::new(Dialog { page, sent: data });
                *self.dialog.borrow_mut() = Some(Rc::clone(&dialog));
                if !self.emit(world, event, Value::Host(Rc::clone(&dialog) as _)) {
                    let world = Rc::clone(world);
                    // Nobody would answer it, and the page waits.
                    tokio::task::spawn_local(async move { dialog.answer(&world, false, &Value::Undefined).await });
                }
            }
            _ => {
                for (event, value) in self.traffic.hear(self, event, &data) {
                    self.emit(world, event, value);
                }
            }
        }
    }

    fn follow_frame(self: &Rc<Self>, world: &Rc<World>, data: Option<&Json>) {
        #[derive(Deserialize)]
        struct Gone {
            frame: String,
        }
        if let Ok(told) = parsed::<frames::Told>(data) {
            let id = told.frame.clone();
            let event = self.frames.update(told);
            self.emit(world, event, Value::Host(Frame::of(self, Some(&id))));
        } else if let Ok(Gone { frame }) = parsed(data) {
            let value = Value::Host(Frame::of(self, Some(&frame)) as _);
            self.frames.remove(&frame);
            self.emit(world, "framedetached", value);
        }
    }

    fn follow_worker(self: &Rc<Self>, world: &Rc<World>, id: String, url: Option<String>) {
        if let Some(url) = url {
            let worker = Worker::new(self, Some(id), url);
            self.workers.borrow_mut().push(Rc::clone(&worker));
            self.emit(world, "worker", Value::Host(worker));
        } else {
            let gone = self.workers.borrow_mut().extract_if(.., |worker| worker.is(&id)).next();
            gone.iter().for_each(|worker| worker.end(world));
        }
    }

    /// The worker that `frame` stands for, or that this page stands for.
    fn worker_of(self: &Rc<Self>, frame: Option<&str>) -> Option<Rc<Worker>> {
        let service = || {
            let services = self.context.services.borrow();
            services.iter().find(|(page, _)| Rc::ptr_eq(page, self)).map(|(_, worker)| Rc::clone(worker))
        };
        let is_it = |worker: &&Rc<Worker>| frame.is_some_and(|frame| worker.is(frame));
        self.workers.borrow().iter().find(is_it).cloned().or_else(service)
    }

    /// The page is gone, whoever closed it.
    fn end(self: &Rc<Self>, world: &Rc<World>) {
        if !self.is_closed.replace(true) {
            self.video().iter().for_each(|video| video.end());
            let this = Value::Host(Rc::clone(self) as _);
            self.emit(world, "close", this.clone());
            self.context.tell(world, "pageclose", &this);
            let stop = Stop::error("Target page, context or browser has been closed");
            self.listeners.end_waits("close", &stop);
            self.wires.end_waits(&stop);
        }
    }

    pub fn is_closed(&self) -> bool {
        self.is_closed.get()
    }

    fn video(&self) -> Option<Rc<Video>> {
        self.context.videos.borrow().iter().find(|video| video.is_of(self.id)).cloned()
    }

    /// Tells whoever listens to the page itself.
    pub fn tell(&self, world: &Rc<World>, event: &str, value: &Value) {
        self.listeners.emit(world, event, value);
    }

    /// The calls that make a page of `context` what it is to be, for one that the plugin holds until then.
    pub fn what_to_prepare(&self, context: &Context) -> Vec<(&'static str, serde_json::Value)> {
        let mut calls: Vec<_> = context.filming.iter().map(|filming| ("film", filming.request())).collect();
        calls.extend(context.init_scripts.borrow().iter().map(|source| ("add_init_script", json!({ "source": source }))));
        calls.extend(context.exposed.scripts().into_iter().map(|source| ("expose", json!({ "source": source }))));
        calls.extend(context.changes.borrow().iter().map(|settings| ("emulate", json!({ "settings": settings }))));
        if context.tracing.is_on() {
            context.tracing.meet(self);
            calls.push(("trace", context.tracing.request()));
        }
        for event in &*context.expected.borrow() {
            if let Ok(Some(topic)) = events::topic_of(event)
                && self.topics.borrow_mut().insert(topic)
            {
                calls.push(("watch", json!({ "topic": topic })));
            }
        }
        let headers = Value::object(context.headers.borrow().clone()).to_json();
        calls.extend(
            headers.filter(|headers| *headers != json!({})).map(|headers| ("set_headers", json!({ "headers": headers }))),
        );
        let patterns = context.routes.patterns();
        if !patterns.is_empty() {
            calls.push(("hold_requests", json!({ "patterns": patterns })));
        }
        calls.iter_mut().for_each(|(_, asked)| asked["page"] = self.id.into());
        calls
    }

    /// Lets steps on the page go ahead.
    pub fn is_ready(&self) {
        self.preparing.set(self.preparing.get() - 1);
        self.prepared.notify_waiters();
    }

    /// Tells whoever listens to the page or its context; answers whether anyone did.
    fn emit(self: &Rc<Self>, world: &Rc<World>, event: &str, value: Value) -> bool {
        self.context.recorders.borrow().iter().for_each(|recorder| recorder.hear(world, self, event, &value));
        if let ("requestfinished" | "requestfailed", Some(request)) = (event, value.as_host::<network::Request>()) {
            glance::request(world, &request);
        }
        if let ("request" | "requestfinished" | "requestfailed", Some(test)) = (event, world.test()) {
            test.requested(event != "request");
        }
        self.context.tracing.hear(world, self, event, &value);
        self.history.note(event, &value);
        const SHARED: &[&str] = &["console", "dialog", "dialogclosed", "request", "requestfailed", "requestfinished", "response"];
        let tell_context = || SHARED.contains(&event) && self.context.listeners.emit(world, event, &value);
        if event == "console" {
            return self.listeners.emit(world, event, &value) | tell_context();
        }
        tell_context() | self.listeners.emit(world, event, &value)
    }

    /// Runs `function` where `origin` stores things, answering all requests with an empty document instead of the site.
    async fn use_origin(self: &Rc<Self>, world: &Rc<World>, origin: &str, function: &str, given: serde_json::Value) -> Reply {
        let empty = Value::native("empty", |world, arguments| async move {
            let Some(Value::Host(route)) = arguments.into_iter().next() else { return Ok(Value::Undefined) };
            let answer = Value::from_json(&json!({ "contentType": "text/html", "body": "" }));
            route.call(world, "fulfill".into(), vec![answer]).await
        });
        let everything = super::builtins::regex(".*".into(), "".into()).unwrap_or_default();
        self.routes.add(world, everything.clone(), everything, empty, None);
        self.prepare(world, "hold_requests", json!({ "patterns": ["*"] }));
        let went = self.ask(world, "goto", params([("url", origin.into())]), None).await;
        let answer = match went {
            Ok(_) => self.ask(world, "evaluate", params([("function", function.into()), ("argument", given)]), None).await,
            Err(error) => Err(error),
        };
        self.routes.clear();
        self.prepare(world, "hold_requests", json!({ "patterns": [] }));
        answer
    }

    /// Closes a page the test never saw.
    async fn discard(self: &Rc<Self>, world: &World) -> Flow<()> {
        let closed = self.ask(world, "close_page", Params::new(), None).await;
        self.context.pages.borrow_mut().retain(|page| page.id != self.id);
        self.context.urls.borrow_mut().shift_remove(&self.id);
        closed.map(drop).map_err(|error| failed("closing a page", &error))
    }

    pub async fn ask(self: &Rc<Self>, world: &World, action: &str, mut params: Params, timeout: Option<f64>) -> Reply {
        self.is_prepared().await?;
        let target = params.get("target").cloned();
        if self.context.tracing.is_on()
            && let Some(call) = self.context.tracing.claim(world, self, target.clone()).await
        {
            params.insert("traced".to_owned(), call.into());
        }
        params.insert("page".to_owned(), self.id.into());
        params.insert("timeout".to_owned(), world.time_left(timeout).into());
        let waits = world.test().filter(|_| target.is_some() && world.console.wants_hints());
        if let Some(test) = &waits {
            let waiting = Waiting { page: Rc::clone(self), action: action.to_owned(), target: target.clone() };
            *test.waiting.borrow_mut() = Some(waiting);
        }
        let reply = self.context.request(world, action, params.into());
        let reply = if self.overlays.matter_to(action) { self.overlays.during(self, reply).await } else { reply.await };
        if let Some(test) = &waits {
            test.waiting.take();
        }
        if let Some(test) = world.test() {
            let target = target.filter(|_| reply.is_err());
            *test.last_call.borrow_mut() = Some(LastCall { page: Rc::clone(self), target });
        }
        reply
    }

    /// One call as one step of the test.
    pub async fn step(
        self: &Rc<Self>,
        world: &World,
        title: impl Fn() -> String,
        action: &str,
        params: Params,
        timeout: Option<f64>,
    ) -> Flow<Option<Json>> {
        let work = async { self.ask(world, action, params, timeout).await.map_err(|error| failed(&title(), &error)) };
        record(world, &title, "call", work).await
    }

    /// Brings another document into `frame`, and answers with the response it came with if the test wants to know.
    pub async fn navigate(
        self: &Rc<Self>,
        world: &Rc<World>,
        frame: Option<&String>,
        title: impl Fn() -> String,
        action: &str,
        params: Params,
        timeout: Option<f64>,
    ) -> Flow<Value> {
        let is_wanted = world.is_answer_used();
        if is_wanted {
            self.watch_document(world, frame)?;
        }
        self.step(world, title, action, params, timeout).await?;
        if is_wanted { self.traffic.document(frame).await } else { Ok(Value::Null) }
    }

    /// Notes the answer that brings the next document into `frame`.
    pub fn watch_document(self: &Rc<Self>, world: &Rc<World>, frame: Option<&String>) -> Flow<()> {
        world.cannot_repeat();
        self.expect(world, "response")?;
        self.traffic.forget_document(frame);
        Ok(())
    }

    /// Where the next document is told that it was opened from.
    pub fn referer(&self, given: &Fields) -> Flow<Option<String>> {
        let header = |headers: &RefCell<Fields>| {
            let headers = headers.borrow();
            headers.iter().find(|(name, _)| name.eq_ignore_ascii_case("referer")).map(|(_, value)| value.to_text().to_string())
        };
        let header = header(&self.headers).or_else(|| header(&self.context.headers));
        let given = given.get("referer").and_then(Value::as_text).map(|referer| referer.to_string());
        if given.is_some() && header.is_some() && given != header {
            return Err(Stop::error("\"referer\" is already specified as extra HTTP header"));
        }
        Ok(given.or(header))
    }

    async fn send_headers(self: &Rc<Self>, world: &World) -> Flow<()> {
        let mut headers = self.context.headers.borrow().clone();
        headers.extend(self.headers.borrow().clone());
        let headers = Value::object(headers).to_json().unwrap_or_default();
        let sent = self.ask(world, "set_headers", params([("headers", headers)]), None).await;
        sent.map(drop).map_err(|error| failed("setting extra headers", &error))
    }

    /// What the page shows, for the report of a failure.
    pub async fn look(&self, world: &World, target: Option<serde_json::Value>) -> Option<PageView> {
        let asked = json!({ "page": self.id, "target": target, "timeout": 1000 });
        parsed(self.context.ask(world, "look", &asked).await.ok()?.as_ref()).ok()
    }

    /// The window as it is right now, as a JPEG in base64.
    pub async fn glance(&self, world: &World, patience: Duration) -> Option<String> {
        let asked = json!({ "page": self.id, "timeout": patience.as_millis() as u64 });
        parsed(self.context.ask(world, "glance", &asked).await.ok()?.as_ref()).ok()
    }

    pub fn has_dialog(&self) -> bool {
        self.dialog.borrow().is_some()
    }

    pub fn url(&self) -> String {
        self.context.urls.borrow().get(&self.id).cloned().unwrap_or_else(|| "about:blank".to_owned())
    }

    async fn press(self: &Rc<Self>, world: &World, text: &str, delay: Option<f64>) -> Reply {
        for character in text.chars() {
            let key = match character {
                '\n' => "Enter".to_owned(),
                '\t' => "Tab".to_owned(),
                other => other.to_string(),
            };
            self.ask(world, "press", params([("key", key.into())]), None).await?;
            if let Some(delay) = delay {
                spend(world, phase::SLEEP, Some("delay"), sleep(milliseconds(delay))).await;
            }
        }
        Ok(None)
    }
}

impl Host for Page {
    fn kind(&self) -> &'static str {
        "page"
    }

    fn get(&self, name: &str) -> Option<Value> {
        // The page has to outlive what is taken from it, so it is looked up again.
        let this = self.context.pages.borrow().iter().find(|page| page.id == self.id).cloned();
        match name {
            "request" | "clock" => self.context.get(name),
            "coverage" => Some(Value::Host(Rc::new(Coverage(this?)))),
            "keyboard" => Some(Value::Host(Rc::new(Keyboard(this?)))),
            "mouse" => Some(Value::Host(Rc::new(Mouse(this?)))),
            "localStorage" => Some(Value::Host(Rc::new(Storage { page: this?, name: "localStorage" }))),
            "sessionStorage" => Some(Value::Host(Rc::new(Storage { page: this?, name: "sessionStorage" }))),
            "touchscreen" => Some(Value::Host(Rc::new(Touchscreen(this?)))),
            _ => None,
        }
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            if let Some(answer) = Frame::of(&self, None).try_call(&world, &method, &arguments).await? {
                return Ok(answer);
            }
            let first = argument(&arguments, 0);
            if let Some(answer) = self.history.call(&world, &method, &first) {
                return Ok(answer);
            }
            let shown = first.label();
            let given = options(Some(&first));
            let limit = given.get("timeout").and_then(Value::as_number).or(self.navigation_timeout.get());
            let until = given.get("waitUntil").and_then(Value::to_json);
            Ok(match &*method {
                "getByRef" => Value::Host(Rc::new(Frame::of(&self, None).find(&world, &format!("aria-ref={shown}"))?)),
                "ariaSnapshot" | "ariaSnapshotJSON" => {
                    let body =
                        Locator { page: Rc::clone(&self), parts: vec![selector::css(looks::ROOT)], title: "page".to_owned() };
                    return Rc::new(body).call(world, method, arguments).await;
                }
                "reload" => {
                    let asked = params([("until", until.unwrap_or_default())]);
                    self.navigate(&world, None, || "page.reload()".into(), "reload", asked, limit).await?
                }
                "goBack" | "goForward" => {
                    let delta = if &*method == "goBack" { -1 } else { 1 };
                    let asked = params([("delta", delta.into()), ("until", until.unwrap_or_default())]);
                    self.navigate(&world, None, || format!("page.{method}()"), "traverse", asked, limit).await?
                }
                "waitForTimeout" => {
                    let pause = milliseconds(first.to_number());
                    record(&world, || format!("page.waitForTimeout({shown})"), "call", async {
                        let work = async {
                            spend(&world, phase::SLEEP, None, self.rest(&world, pause)).await;
                            Flow::Ok(())
                        };
                        perform(&world, || format!("wait {shown}"), false, None, work)
                            .await
                            .unwrap_or_else(|_| Err(Stop::error("")))
                    })
                    .await?;
                    Value::Undefined
                }
                "hideHighlight" => {
                    self.ask(&world, "evaluate", params([("function", HIDE_HIGHLIGHT.into())]), None)
                        .await
                        .map_err(|error| failed("page.hideHighlight()", &error))?;
                    Value::Undefined
                }
                "requestGC" => {
                    plain(self.step(&world, || "page.requestGC()".into(), "collect_garbage", Params::new(), None).await?)
                }
                "workers" => Value::list(self.workers.borrow().iter().map(|worker| Value::Host(Rc::clone(worker) as _))),
                "pause" => {
                    stop_here(&world).await;
                    Value::Undefined
                }
                "viewportSize" => self.viewport.borrow().clone(),
                "setViewportSize" => {
                    *self.viewport.borrow_mut() = Value::object(options(Some(&first)));
                    let asked = sent(&options(Some(&first)));
                    plain(self.step(&world, || "page.setViewportSize()".into(), "set_viewport", asked, None).await?)
                }
                "emulateMedia" => {
                    // Only what is mentioned changes.
                    self.media.borrow_mut().extend(options(Some(&first)));
                    let mut all = self.context.options.clone();
                    all.extend(self.media.borrow().clone());
                    let asked = params([("settings", json!({ "media": settings::media(&all) }))]);
                    self.step(&world, || "page.emulateMedia()".into(), "emulate", asked, None).await?;
                    Value::Undefined
                }
                "setDefaultTimeout" => {
                    self.action_timeout.set(first.as_number());
                    self.navigation_timeout.set(first.as_number());
                    Value::Undefined
                }
                "setDefaultNavigationTimeout" => {
                    self.navigation_timeout.set(first.as_number());
                    Value::Undefined
                }
                "context" => Value::Host(Rc::clone(&self.context) as _),
                "mainFrame" => Value::Host(Frame::of(&self, None)),
                "frames" => Value::list(frames::all(&self).into_iter().map(|frame| Value::Host(frame as _))),
                "frame" => frames::named(&self, &world, &first).await?,
                "isClosed" => self.is_closed.get().into(),
                "video" => self.video().map_or(Value::Null, |video| Value::Host(video)),
                "opener" => {
                    let opener = self.opener.borrow().as_ref().and_then(Weak::upgrade).filter(|opener| !opener.is_closed.get());
                    opener.map_or(Value::Null, |opener| Value::Host(opener))
                }
                "bringToFront" => {
                    self.step(&world, || "page.bringToFront()".into(), "bring_to_front", Params::new(), None).await?;
                    Value::Undefined
                }
                "close" => {
                    if self.id == 0 && self.context.is_for_page.get() {
                        self.context.end(&world).await?;
                    } else if !self.is_closed.get() {
                        self.ask(&world, "close_page", Params::new(), None)
                            .await
                            .map_err(|error| failed("page.close()", &error))?;
                        self.end(&world);
                    }
                    // Listeners hear of it before the test goes on.
                    tokio::task::yield_now().await;
                    Value::Undefined
                }
                "setExtraHTTPHeaders" => {
                    *self.headers.borrow_mut() = options(Some(&first));
                    record(&world, || "page.setExtraHTTPHeaders()".into(), "call", self.send_headers(&world)).await?;
                    Value::Undefined
                }
                "routeFromHAR" => {
                    play_back(&self, &self.routes, &self.context, Some(self.id), &world, &arguments).await?;
                    Value::Undefined
                }
                "route" | "unroute" | "unrouteAll" => {
                    change_routes(&self, &self.routes, &world, &method, &arguments, &self.context).await?;
                    Value::Undefined
                }
                "routeWebSocket" => {
                    let asked = route_sockets(&self.sockets, &self.exposed, &self.context, &world, &arguments)?;
                    self.step(&world, || format!("page.routeWebSocket('{shown}')"), "expose", asked, None).await?;
                    Value::Undefined
                }
                "exposeBinding" | "exposeFunction" => {
                    let script = expose(&self.exposed, &world, &method, &arguments, &[Rc::clone(&self)])?;
                    let title = || format!("page.{method}('{shown}')");
                    self.step(&world, title, "expose", params([("source", script.into())]), None).await?;
                    Value::Undefined
                }
                "addLocatorHandler" | "removeLocatorHandler" => {
                    let locator = first.as_host::<Locator>().ok_or_else(|| Stop::type_error("expected a locator"))?;
                    // What the handler does comes at any time, so no later attempt can count on it.
                    world.cannot_repeat();
                    if &*method == "addLocatorHandler" {
                        self.overlays.add(&world, locator, argument(&arguments, 1), &argument(&arguments, 2));
                    } else {
                        self.overlays.remove(&locator);
                    }
                    Value::Undefined
                }
                "waitForRequest" | "waitForResponse" => {
                    let event = if &*method == "waitForRequest" { "request" } else { "response" };
                    let title = match &first {
                        Value::Text(url) => format!("{method}('{url}')"),
                        Value::Regex(_) => format!("{method}({shown})"),
                        _ => format!("{method}()"),
                    };
                    let accepts = if first.is_function() {
                        events::by_function(first)
                    } else {
                        let wanted = self.context.url_pattern(&first)?;
                        let accepts: events::Accepts = Rc::new(move |world, seen| {
                            let wanted = wanted.clone();
                            Box::pin(async move {
                                let Value::Host(seen) = seen else { return Ok(false) };
                                let url = seen.call(Rc::clone(&world), "url".into(), Vec::new()).await?;
                                network::is_meant(&world, &wanted, &url.to_text()).await
                            })
                        });
                        accepts
                    };
                    let limit = argument(&arguments, 1).field("timeout").as_number();
                    let what = format!("matching {event}");
                    return events::wait_for(&self, &world, &title, event, accepts, limit, &what).await;
                }
                name if scripts::METHODS.contains(&name) => return scripts::call(&self, &world, name, &arguments).await,
                _ => match events::call(&self, &world, &method, &arguments).await {
                    Some(outcome) => outcome?,
                    None => return Err(Stop::gap(format_args!("page.{method}()"))),
                },
            })
        })
    }
}

pub const DELEGATED: &[&str] = &[
    "blur",
    "check",
    "click",
    "dblclick",
    "dispatchEvent",
    "fill",
    "focus",
    "getAttribute",
    "hover",
    "innerHTML",
    "innerText",
    "inputValue",
    "isChecked",
    "isDisabled",
    "isEditable",
    "isEnabled",
    "isHidden",
    "isVisible",
    "press",
    "selectOption",
    "setChecked",
    "setInputFiles",
    "tap",
    "textContent",
    "type",
    "uncheck",
];

/// Every method of the things in this file, for telling whether a file can run before it does.
pub const METHODS: &[&str] = &[
    "$$eval",
    "$eval",
    "all",
    "allInnerTexts",
    "allTextContents",
    "and",
    "ariaSnapshot",
    "ariaSnapshotJSON",
    "blur",
    "boundingBox",
    "check",
    "clear",
    "click",
    "close",
    "content",
    "frameElement",
    "getProperties",
    "headerValues",
    "hideHighlight",
    "highlight",
    "localStorage",
    "requestGC",
    "sessionStorage",
    "setHTTPCredentials",
    "setStorageState",
    "context",
    "count",
    "dblclick",
    "dispatchEvent",
    "down",
    "dragTo",
    "evaluate",
    "evaluateAll",
    "fill",
    "filter",
    "first",
    "focus",
    "getAttribute",
    "getByAltText",
    "getByRef",
    "getByLabel",
    "getByPlaceholder",
    "getByRole",
    "getByTestId",
    "getByText",
    "getByTitle",
    "goBack",
    "goForward",
    "goto",
    "hover",
    "innerHTML",
    "innerText",
    "inputValue",
    "insertText",
    "isChecked",
    "isClosed",
    "isDisabled",
    "isEditable",
    "isEnabled",
    "isHidden",
    "isVisible",
    "last",
    "locator",
    "move",
    "newPage",
    "nth",
    "or",
    "page",
    "pages",
    "press",
    "pressSequentially",
    "reload",
    "scrollIntoViewIfNeeded",
    "selectOption",
    "selectText",
    "setChecked",
    "setDefaultNavigationTimeout",
    "setDefaultTimeout",
    "setExtraHTTPHeaders",
    "setViewportSize",
    "textContent",
    "title",
    "type",
    "uncheck",
    "up",
    "url",
    "viewportSize",
    "waitFor",
    "waitForLoadState",
    "waitForSelector",
    "waitForTimeout",
    "waitForURL",
    "wheel",
    "addCookies",
    "clearCookies",
    "cookies",
    "accept",
    "addInitScript",
    "addListener",
    "addScriptTag",
    "addStyleTag",
    "abort",
    "allHeaders",
    "contexts",
    "continue",
    "defaultValue",
    "dismiss",
    "dragAndDrop",
    "failure",
    "fallback",
    "finished",
    "fromServiceWorker",
    "fulfill",
    "headerValue",
    "isMultiple",
    "isNavigationRequest",
    "jsonValue",
    "location",
    "message",
    "method",
    "newContext",
    "off",
    "on",
    "once",
    "postData",
    "postDataBuffer",
    "postDataJSON",
    "redirectedFrom",
    "redirectedTo",
    "prependListener",
    "removeAllListeners",
    "removeListener",
    "request",
    "resourceType",
    "response",
    "route",
    "screenshot",
    "setContent",
    "setFiles",
    "setInputFiles",
    "unroute",
    "unrouteAll",
    "waitForEvent",
    "waitForFunction",
    "waitForRequest",
    "contentFrame",
    "emulateMedia",
    "frame",
    "frameLocator",
    "frames",
    "grantPermissions",
    "mainFrame",
    "setGeolocation",
    "setOffline",
    "tap",
    "$",
    "$$",
    "asElement",
    "dispose",
    "elementHandle",
    "elementHandles",
    "evaluateHandle",
    "getProperty",
    "ownerFrame",
    "waitForElementState",
    "childFrames",
    "clearPermissions",
    "isDetached",
    "name",
    "owner",
    "parentFrame",
    "waitForResponse",
    "detach",
    "newCDPSession",
    "pause",
    "send",
    "opener",
    "bringToFront",
    "args",
    "exposeBinding",
    "exposeFunction",
    "waitForNavigation",
    "routeFromHAR",
    "timing",
    "sizes",
    "securityDetails",
    "serverAddr",
    "httpVersion",
    "existingResponse",
    "serviceWorker",
];

/// Methods of Playwright that are not there yet, for telling them from those of other things.
pub const MISSING_METHODS: &[&str] = &["toHaveScreenshot", "toMatchSnapshot"];

/// How to find elements on a page.
#[derive(Clone)]
pub struct Locator {
    pub page: Rc<Page>,
    pub parts: Vec<serde_json::Value>,
    pub title: String,
}

/// Lays a colored box over the element, which lets clicks through.
const HIGHLIGHT: &str = "(element) => {
    const { left, top, width, height } = element.getBoundingClientRect();
    const known = document.querySelectorAll('x-everytest-highlight');
    for (const box of known) if (box.target === element) box.remove();
    const box = document.createElement('x-everytest-highlight');
    box.target = element;
    box.style.cssText = `all: initial; position: fixed; left: ${left}px; top: ${top}px; width: ${width}px; height: ${height}px;
        z-index: 2147483647; pointer-events: none; background: #6fa8dc7f; outline: 1px solid #1c5fd0`;
    document.documentElement.append(box);
}";

const HIDE_HIGHLIGHT: &str = "(element) => {
    const known = document.querySelectorAll('x-everytest-highlight');
    for (const box of known) if (!element || box.target === element) box.remove();
}";

/// What the plugin calls the things a locator can tell about its element.
const PROPERTIES: &[(&str, &str)] = &[
    ("allInnerTexts", "all_inner_text"),
    ("allTextContents", "all_text"),
    ("boundingBox", "box"),
    ("count", "count"),
    ("getAttribute", "attribute"),
    ("innerHTML", "html"),
    ("innerText", "inner_text"),
    ("inputValue", "value"),
    ("isChecked", "checked"),
    ("isDisabled", "disabled"),
    ("isEditable", "editable"),
    ("isEnabled", "enabled"),
    ("isHidden", "hidden"),
    ("isVisible", "visible"),
    ("textContent", "text"),
];

impl Locator {
    fn narrowed(&self, part: serde_json::Value, title: &str) -> Flow<Value> {
        self.then(vec![part], title)
    }

    fn then(&self, parts: Vec<serde_json::Value>, title: &str) -> Flow<Value> {
        let (page, title) = (Rc::clone(&self.page), format!("{}.{title}", self.title));
        Ok(Value::Host(Rc::new(Self { page, parts: selector::join(&self.parts, parts)?, title })))
    }

    /// Does something with the element as one step of the test.
    pub async fn act(
        &self,
        world: &World,
        name: &str,
        action: &str,
        fields: Params,
        given: &Fields,
        shown: &str,
    ) -> Flow<Option<Json>> {
        let (asked, timeout) = self.asked(fields, given);
        self.page.step(world, || format!("{}.{name}({shown})", self.title), action, asked, timeout).await
    }

    /// The parameters of an action, and how long it may take.
    fn asked(&self, fields: Params, given: &Fields) -> (Params, Option<f64>) {
        let timeout = given.get("timeout").and_then(Value::as_number).or(self.page.action_timeout.get());
        let mut asked = sent(given);
        asked.remove("timeout");
        asked.extend(fields);
        asked.insert("target".to_owned(), self.parts.clone().into());
        (asked, timeout)
    }

    /// Runs JavaScript of ours on the element, which is no step of its own.
    pub async fn run_script(&self, world: &World, code: &str, argument: Value, limit: Option<f64>) -> Flow<Value> {
        let mut asked = PageCall::new(&Value::InPage(code.into()), "elements[0], argument", argument).params(world)?;
        asked.insert("target".to_owned(), self.parts.clone().into());
        let answer = self.page.ask(world, "evaluate", asked, limit).await;
        Ok(unpack(answer.map_err(|error| failed(&self.title, &error))?.as_ref()))
    }

    async fn read(&self, world: &World, name: &str, given: &Fields, extra: Params) -> Flow<Value> {
        let property = PROPERTIES.iter().find(|(method, _)| *method == name).map_or(name, |(_, property)| property);
        let mut asked = extra;
        asked.insert("property".to_owned(), property.into());
        Ok(plain(self.act(world, name, "read", asked, given, "").await?))
    }

    async fn set_checked(&self, world: &World, checked: bool, given: &Fields) -> Flow<()> {
        if self.read(world, "isChecked", given, Params::new()).await?.is_true() == checked {
            return Ok(());
        }
        self.act(world, "click", "click", Params::new(), given, "").await?;
        if given.get("trial").is_some_and(Value::is_true) {
            return Ok(());
        }
        if self.read(world, "isChecked", given, Params::new()).await?.is_true() != checked {
            return Err(Stop::error(format!("{}: clicking did not change whether it is checked", self.title)));
        }
        Ok(())
    }
}

impl Host for Locator {
    fn kind(&self) -> &'static str {
        "locator"
    }

    fn describe(&self) -> String {
        self.title.strip_prefix("page.").unwrap_or(&self.title).to_owned()
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            if let Some((parts, title)) = selector::find(&world, &method, &arguments)? {
                return self.then(parts, &title);
            }
            let first = argument(&arguments, 0);
            let shown = first.show();
            let (own, second) = (options(arguments.first()), options(arguments.get(1)));
            let none = Params::new;
            let done = |_: Option<Json>| Value::Undefined;
            Ok(match &*method {
                "filter" => self.narrowed(selector::filter(&own), &format!("filter({})", selector::show_options(&own)))?,
                "nth" => self.narrowed(json!({ "kind": "nth", "index": first.to_json() }), &format!("nth({shown})"))?,
                "first" => self.narrowed(json!({ "kind": "nth", "index": 0 }), "first()")?,
                "last" => self.narrowed(json!({ "kind": "nth", "index": -1 }), "last()")?,
                "and" | "or" => {
                    let Some(other) = first.as_host::<Self>() else { return Err(Stop::type_error("expected a locator")) };
                    self.narrowed(json!({ "kind": &*method, "other": other.parts }), &format!("{method}({})", other.title))?
                }
                "page" => Value::Host(Rc::clone(&self.page) as _),
                "all" => {
                    let count = self.read(&world, "count", &Fields::default(), none()).await?;
                    let count = super::builtins::index(&count).unwrap_or(0);
                    let each = |index| self.narrowed(json!({ "kind": "nth", "index": index }), &format!("nth({index})"));
                    Value::list((0..count).map(each).collect::<Flow<Vec<_>>>()?)
                }
                "contentFrame" => Value::Host(Rc::new(FrameLocator::of(&self))),
                "frameLocator" => {
                    let Value::Host(owner) =
                        self.then(selector::parse(&first.to_text(), &world.selectors)?, &format!("frameLocator({shown})"))?
                    else {
                        return Ok(Value::Undefined);
                    };
                    return owner.call(world, "contentFrame".into(), Vec::new()).await;
                }
                "tap" => done(self.act(&world, "tap", "tap", none(), &own, "").await?),
                "click" => done(self.act(&world, "click", "click", none(), &own, "").await?),
                "dblclick" => done(self.act(&world, "dblclick", "click", params([("clickCount", 2.into())]), &own, "").await?),
                "hover" => done(self.act(&world, "hover", "hover", none(), &own, "").await?),
                "focus" => done(self.act(&world, "focus", "focus", none(), &own, "").await?),
                "blur" => done(self.act(&world, "blur", "blur", none(), &own, "").await?),
                "scrollIntoViewIfNeeded" => done(self.act(&world, &method, "scroll_into_view", none(), &own, "").await?),
                "highlight" => {
                    self.run_script(&world, HIGHLIGHT, Value::Undefined, None).await?;
                    Value::Undefined
                }
                "hideHighlight" => {
                    self.run_script(&world, HIDE_HIGHLIGHT, Value::Undefined, None).await?;
                    Value::Undefined
                }
                "selectText" => done(self.act(&world, &method, "select_text", none(), &own, "").await?),
                "clear" => done(self.act(&world, "clear", "fill", params([("text", "".into())]), &own, "").await?),
                "fill" => {
                    let text = first.to_text();
                    let typing = Typing::new(&world, &text, format!("{}.fill('{HIDDEN}')", self.title));
                    let title = || format!("{}.fill({shown})", self.title);
                    let (asked, timeout) = self.asked(params([("text", text.as_str().into())]), &second);
                    let work = async {
                        let answer = self.page.ask(&world, "fill", asked, timeout).await;
                        let typed = answer.and_then(|typed| parsed(typed.as_ref())).map_err(|error| failed(&title(), &error))?;
                        typing.went(&text, &typed);
                        Ok(Value::Undefined)
                    };
                    record_typing(&world, title, "call", Some(&typing), work).await?
                }
                "press" if is_character(&first.to_text()) => {
                    let key = first.to_text();
                    let typing = Typing::new(&world, &key, format!("{}.press('{HIDDEN}')", self.title));
                    let title = || format!("{}.press({shown})", self.title);
                    let (asked, timeout) = self.asked(params([("key", key.as_str().into())]), &second);
                    let work = async {
                        let answer = self.page.ask(&world, "press", asked, timeout).await;
                        let typed = answer.and_then(|typed| parsed(typed.as_ref())).map_err(|error| failed(&title(), &error))?;
                        typing.went(&key, &typed);
                        Ok(Value::Undefined)
                    };
                    record_typing(&world, title, "call", Some(&typing), work).await?
                }
                "press" => {
                    done(self.act(&world, "press", "press", params([("key", first.to_text().into())]), &second, &shown).await?)
                }
                "pressSequentially" | "type" => {
                    let mut limits = second.clone();
                    let delay = limits.shift_remove("delay").and_then(|delay| delay.as_number());
                    self.act(&world, "focus", "focus", none(), &limits, "").await?;
                    return Keyboard(Rc::clone(&self.page)).write(&world, &first.to_text(), delay).await;
                }
                "check" => self.set_checked(&world, true, &own).await.map(|()| Value::Undefined)?,
                "uncheck" => self.set_checked(&world, false, &own).await.map(|()| Value::Undefined)?,
                "setChecked" => self.set_checked(&world, first.is_true(), &second).await.map(|()| Value::Undefined)?,
                "selectOption" => {
                    let wanted = match &first {
                        Value::List(list) => list.borrow().iter().filter_map(Value::to_json).collect(),
                        Value::Null => Vec::new(),
                        other => other.to_json().into_iter().collect::<Vec<_>>(),
                    };
                    plain(self.act(&world, &method, "select", params([("options", wanted.into())]), &second, &shown).await?)
                }
                "dispatchEvent" => {
                    let asked = params([
                        ("type", first.to_text().into()),
                        ("init", argument(&arguments, 1).to_json().unwrap_or_default()),
                    ]);
                    done(self.act(&world, &method, "dispatch_event", asked, &options(arguments.get(2)), &shown).await?)
                }
                "dragTo" => {
                    let Some(target) = first.as_host::<Self>() else { return Err(Stop::type_error("expected a locator")) };
                    let mut limits = second.clone();
                    let mut place = |name: &str| limits.shift_remove(name).and_then(|place| place.to_json()).unwrap_or_default();
                    let (from, to) = (place("sourcePosition"), place("targetPosition"));
                    let asked = params([("to", target.parts.clone().into()), ("from_position", from), ("to_position", to)]);
                    done(self.act(&world, &method, "drag", asked, &limits, &target.title).await?)
                }
                "waitFor" => {
                    let state = own.get("state").map_or_else(|| "visible".to_owned(), Value::to_text);
                    done(self.act(&world, &method, "wait_for", params([("state", state.as_str().into())]), &own, &state).await?)
                }
                "evaluate" | "evaluateAll" => {
                    let is_all = &*method == "evaluateAll";
                    let given = if is_all { "elements, argument" } else { "elements[0], argument" };
                    let mut asked = PageCall::new(&first, given, argument(&arguments, 1)).params(&world)?;
                    asked.insert("all".to_owned(), is_all.into());
                    unpack(self.act(&world, &method, "evaluate", asked, &options(arguments.get(2)), "").await?.as_ref())
                }
                "evaluateHandle" | "elementHandle" => {
                    let itself = Value::InPage("(element) => element".into());
                    let is_itself = &*method == "elementHandle";
                    let (function, given) = if is_itself { (&itself, arguments.first()) } else { (&first, arguments.get(2)) };
                    let value = if is_itself { Value::Undefined } else { argument(&arguments, 1) };
                    let call = PageCall { keep: true, ..PageCall::new(function, "elements[0], argument", value) };
                    let kept = self.act(&world, &method, "evaluate", call.params(&world)?, &options(given), "").await?;
                    Value::Host(JsHandle::read(&world, &self.page, kept.as_ref())?)
                }
                "elementHandles" => {
                    Value::list(handles::hold_all(&world, &self).await?.into_iter().map(|held| Value::Host(held as _)))
                }
                "ariaSnapshot" | "ariaSnapshotJSON" => self.look(&world, &method, &own).await?,
                "getAttribute" => self.read(&world, &method, &second, params([("name", first.to_text().into())])).await?,
                name if PROPERTIES.iter().any(|(method, _)| *method == name) => {
                    // These answer at once, whatever limit they are given.
                    let given = if matches!(name, "isVisible" | "isHidden") { Fields::default() } else { own };
                    self.read(&world, name, &given, none()).await?
                }
                "screenshot" => {
                    let title = || format!("{}.screenshot()", self.title);
                    let first = argument(&arguments, 0);
                    scripts::screenshot(&self.page, &world, title, Some(self.parts.clone().into()), &first).await?
                }
                "setInputFiles" => {
                    let place = params([("target", self.parts.clone().into()), ("control", true.into())]);
                    let limit = second.get("timeout").and_then(Value::as_number);
                    self.page.set_files(&world, &format!("{}.setInputFiles()", self.title), place, &first, limit).await?;
                    Value::Undefined
                }
                _ => return Err(Stop::gap(format_args!("locator.{method}()"))),
            })
        })
    }
}

/// Whether a key, or the last one of a chord, types a character.
fn is_character(chord: &str) -> bool {
    let mut rest = chord.chars();
    rest.next_back().is_some() && (rest.as_str().is_empty() || rest.as_str().ends_with('+'))
}

struct Keyboard(Rc<Page>);

impl Keyboard {
    async fn write(&self, world: &World, text: &str, delay: Option<f64>) -> Flow<Value> {
        // These two may go on to another field, which is a password field or not for itself.
        let parts: Vec<_> = if text.is_empty() { vec![text] } else { text.split_inclusive(['\t', '\n']).collect() };
        let title = || format!("keyboard.type('{text}')");
        let typing = Typing::new(world, text, format!("keyboard.type('{HIDDEN}')"));
        let work = async {
            for (at, part) in parts.iter().enumerate() {
                let typed = self.types_secret(world).await;
                // That one part is no secret says nothing about those to come.
                if typed.is_secret || at + 1 == parts.len() {
                    typing.went(part, &typed);
                }
                self.0.press(world, part, delay).await.map_err(|error| failed(&title(), &error))?;
            }
            Ok(Value::Undefined)
        };
        record_typing(world, title, "call", Some(&typing), work).await
    }

    async fn types_secret(&self, world: &World) -> Typed {
        let typed = self.0.ask(world, "types_secret", Params::new(), None).await;
        typed.and_then(|typed| parsed(typed.as_ref())).unwrap_or(Typed { is_secret: true })
    }

    /// Records `work`, which types `text` into whatever has the focus.
    async fn type_text(&self, world: &World, method: &str, text: &str, work: impl Future<Output = Reply>) -> Flow<Value> {
        let title = || format!("keyboard.{method}('{text}')");
        let typing = Typing::new(world, text, format!("keyboard.{method}('{HIDDEN}')"));
        let work = async {
            // By the time a key goes up, the focus may be somewhere else.
            if method != "up" {
                typing.went(text, &self.types_secret(world).await);
            }
            work.await.map(drop).map_err(|error| failed(&title(), &error))
        };
        record_typing(world, title, "call", Some(&typing), work).await?;
        Ok(Value::Undefined)
    }
}

impl Keyboard {
    /// Presses the keys of a chord one after the other, and lets go of them after `delay`.
    async fn hold(&self, world: &World, chord: &str, delay: f64) -> Reply {
        let mut names: Vec<&str> = Vec::new();
        let mut rest = chord;
        // A plus sign can be a key of its own.
        while let Some(end) = rest.char_indices().skip(1).find(|(_, character)| *character == '+').map(|(end, _)| end) {
            names.push(&rest[..end]);
            rest = &rest[end + 1..];
        }
        names.push(rest);
        let press = async |action: &str, name: &str| self.0.ask(world, action, params([("key", name.into())]), None).await;
        for name in &names {
            press("key_down", name).await?;
        }
        spend(world, phase::SLEEP, Some("delay"), sleep(milliseconds(delay))).await;
        for name in names.iter().rev() {
            press("key_up", name).await?;
        }
        Ok(None)
    }
}

impl Host for Keyboard {
    fn kind(&self) -> &'static str {
        "keyboard"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let text = argument(&arguments, 0).to_text();
            let delay = argument(&arguments, 1).field("delay").as_number().filter(|delay| *delay > 0.0);
            let (action, field) = match &*method {
                "type" => return self.write(&world, &text, delay).await,
                "press" if let Some(delay) = delay.filter(|_| is_character(&text)) => {
                    return self.type_text(&world, &method, &text, self.hold(&world, &text, delay)).await;
                }
                "press" if let Some(delay) = delay => {
                    let title = || format!("keyboard.press('{text}')");
                    let work = async { self.hold(&world, &text, delay).await.map_err(|error| failed(&title(), &error)) };
                    record(&world, title, "call", work).await?;
                    return Ok(Value::Undefined);
                }
                "press" => ("press", "key"),
                "down" => ("key_down", "key"),
                "up" => ("key_up", "key"),
                "insertText" => {
                    let asked = params([("text", text.as_str().into())]);
                    return self.type_text(&world, &method, &text, self.0.ask(&world, "insert_text", asked, None)).await;
                }
                _ => return Err(Stop::gap(format_args!("keyboard.{method}()"))),
            };
            if is_character(&text) {
                let asked = params([(field, text.as_str().into())]);
                return self.type_text(&world, &method, &text, self.0.ask(&world, action, asked, None)).await;
            }
            let title = || format!("keyboard.{method}('{text}')");
            self.0.step(&world, title, action, params([(field, text.as_str().into())]), None).await?;
            Ok(Value::Undefined)
        })
    }
}

struct Mouse(Rc<Page>);

impl Host for Mouse {
    fn kind(&self) -> &'static str {
        "mouse"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let number = |at: usize| argument(&arguments, at).to_json().unwrap_or_default();
            let (x, y) = (number(0), number(1));
            let title = format!(
                "mouse.{method}({})",
                arguments.iter().filter(|value| value.as_number().is_some()).map(Value::to_text).collect::<Vec<_>>().join(", ")
            );
            let place = params([("x", x), ("y", y)]);
            let button = |given: &Value, count: serde_json::Value| {
                params([("button", given.field("button").to_json().unwrap_or_default()), ("count", count)])
            };
            let mut held = None;
            let calls: Vec<(&str, Params)> = match &*method {
                "move" => {
                    let mut asked = place;
                    asked
                        .insert("steps".to_owned(), argument(&arguments, 2).field("steps").to_json().unwrap_or_else(|| 1.into()));
                    vec![("mouse_move", asked)]
                }
                "wheel" => vec![("wheel", place)],
                "down" | "up" => {
                    let given = argument(&arguments, 0);
                    let count = given.field("clickCount").to_json().unwrap_or_default();
                    vec![(if &*method == "down" { "mouse_down" } else { "mouse_up" }, button(&given, count))]
                }
                "click" | "dblclick" => {
                    let given = argument(&arguments, 2);
                    held = given.field("delay").as_number();
                    let clicks =
                        if &*method == "dblclick" { 2 } else { super::builtins::index(&given.field("clickCount")).unwrap_or(1) };
                    let presses = (1..=clicks)
                        .flat_map(|count| ["mouse_down", "mouse_up"].map(|action| (action, button(&given, count.into()))));
                    std::iter::once(("mouse_move", place)).chain(presses).collect()
                }
                _ => return Err(Stop::gap(format_args!("mouse.{method}()"))),
            };
            let work = async {
                for (action, asked) in calls {
                    self.0.ask(&world, action, asked, None).await.map_err(|error| failed(&title, &error))?;
                    if let Some(pause) = held.filter(|_| action == "mouse_down") {
                        spend(&world, phase::SLEEP, Some("delay"), sleep(milliseconds(pause))).await;
                    }
                }
                Ok(Value::Undefined)
            };
            record(&world, || title.clone(), "call", work).await
        })
    }
}

struct Touchscreen(Rc<Page>);

impl Host for Touchscreen {
    fn kind(&self) -> &'static str {
        "touchscreen"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            if &*method != "tap" {
                return Err(Stop::gap(format_args!("touchscreen.{method}()")));
            }
            let [x, y] = [0, 1].map(|at| argument(&arguments, at).to_json().unwrap_or_default());
            let title = || format!("touchscreen.tap({x}, {y})");
            self.0.step(&world, title, "tap_at", params([("x", x.clone()), ("y", y.clone())]), None).await?;
            Ok(Value::Undefined)
        })
    }
}

/// What `expect` checks about a page or a locator.
pub struct Check {
    pub matcher: Name,
    pub not: bool,
    pub expected: Option<Value>,
    /// The attribute or style it is about.
    pub name: Option<Value>,
    pub options: Fields,
}

/// Why a check did not hold.
pub struct Mismatch {
    pub title: String,
    pub expected: Option<Value>,
    pub received: Value,
    /// Whether it is about a password.
    pub is_secret: bool,
}

/// Waits until a check holds for a page or a locator.
pub async fn check(world: &World, subject: &Value, mut check: Check, timeout: Option<f64>) -> Flow<Result<(), Mismatch>> {
    #[derive(Deserialize)]
    struct Received {
        received: serde_json::Value,
        #[serde(flatten)]
        typed: Typed,
    }
    let locator = subject.as_host::<Locator>();
    let Some(page) = locator.as_ref().map(|locator| Rc::clone(&locator.page)).or_else(|| subject.as_host::<Page>()) else {
        return Err(Stop::type_error("expected a page or a locator"));
    };
    if &*check.matcher == "toHaveURL" {
        check.expected = check.expected.map(|expected| page.context.url_pattern(&expected)).transpose()?;
    }
    let shown = locator.as_ref().map_or("page", |locator| &locator.title);
    let title = format!("expect({shown}){}.{}()", if check.not { ".not" } else { "" }, check.matcher);
    let mut asked = params([("matcher", (&*check.matcher).into()), ("not", check.not.into())]);
    asked.insert("options".to_owned(), sent(&check.options).into());
    let target = locator.map(|locator| locator.parts.clone());
    let target = target.or_else(|| (&*check.matcher == "toMatchAriaSnapshot").then(|| vec![selector::css("body")]));
    asked.extend(target.map(|target| ("target".to_owned(), target.into())));
    asked.extend(check.expected.as_ref().and_then(Value::to_json).map(|expected| ("expected".to_owned(), expected)));
    asked.extend(check.name.as_ref().and_then(Value::to_json).map(|name| ("name".to_owned(), name)));
    let hide = |typed: Typed, value: Option<&Value>| {
        if let Some(text) = value.and_then(Value::as_text).filter(|_| typed.is_secret) {
            world.console.mask().add(text);
        }
    };
    let error = match page.ask(world, "expect", asked, timeout).await {
        Ok(answer) => {
            hide(parsed(answer.as_ref()).unwrap_or_default(), check.expected.as_ref());
            return Ok(Ok(()));
        }
        Err(error) if error.code == ErrorCode::Timeout => error,
        Err(error) => return Err(failed(&title, &error)),
    };
    let (received, typed) = match serde_json::from_str::<Received>(&error.message) {
        Ok(Received { received, typed }) => (Value::from_json(&received), typed),
        // The page itself stopped answering, and says so.
        Err(_) => (error.message.into(), Typed::default()),
    };
    hide(typed, check.expected.as_ref());
    hide(typed, Some(&received));
    Ok(Err(Mismatch { title, expected: check.expected, received, is_secret: typed.is_secret }))
}
