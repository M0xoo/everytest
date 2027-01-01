//! Browsers: the one every test shares, and those a test starts itself.

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use everytest_language::Name;
use everytest_protocol::{Method, SessionId};
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::{
    World,
    browser::{Context, Page, argument, diverged, failed, options, parsed},
    cdp::CdpSession,
    events::{self, Emitter, Listeners},
    fixtures::{OPTIONS, UNSUPPORTED_OPTIONS, add_context_options},
    journal::perform,
    settings,
    value::{Fields, Flow, Host, Local, Stop, Value},
};

#[derive(Default)]
pub struct Browser {
    /// What Playwright calls it, and the plugin that drives it.
    pub kind: Name,
    /// How the test wants it started; without that it is the one of the project.
    launch: Option<Fields>,
    /// Tells it from others that are started the same way.
    start: Option<u64>,
    /// What tells the plugin that the whole browser is for the test alone, and which one it is.
    alone: Option<Json>,
    /// Which ones of the projects run, and for how many contexts at once.
    started: RefCell<HashSet<(String, usize)>>,
    contexts: RefCell<Vec<Weak<Context>>>,
    is_closed: Cell<bool>,
    listeners: Listeners,
    /// What keeps the connection to one that others use too.
    hold: Option<Hold>,
}

/// A session that is there for the browser itself, not for a context.
struct Hold(Name, SessionId);

impl Hold {
    async fn open(world: &World, kind: &Name, title: &str, launch: &Json) -> Flow<Self> {
        // It ends with the attempt that has it.
        world.cannot_repeat();
        let config = json!({ "whole": true, "launch": launch });
        let work = world.line.request(world, kind, Method::Open, None, None, &config);
        let opened = perform(world, || format!("{title} {config}"), false, None, work).await.unwrap_or_else(|_| Err(diverged()));
        opened
            .and_then(|session| parsed(session.as_ref()))
            .map(|session| Self(Name::clone(kind), session))
            .map_err(|error| failed(title, &error))
    }

    /// Has `holder` hear when the browser goes.
    fn tell(&self, world: &World, holder: Weak<dyn Holder>) {
        world.line.holders.borrow_mut().insert((Name::clone(&self.0), self.1), holder);
    }

    async fn end(&self, world: &World) -> Flow<()> {
        world.line.holders.borrow_mut().remove(&(Name::clone(&self.0), self.1));
        let closed = world.line.request(world, &self.0, Method::Close, Some(self.1), None, &Json::Null).await;
        closed.map(drop).map_err(|error| failed("closing the browser", &error))
    }
}

pub trait Holder {
    /// The browser is gone, whoever ended it.
    fn lose(self: Rc<Self>, world: &Rc<World>);
}

/// Tells one launch that is for the test alone from all others.
fn next_number() -> u64 {
    static TAKEN: AtomicU64 = AtomicU64::new(0);
    TAKEN.fetch_add(1, Ordering::Relaxed)
}

/// Browsers that tests started and that others use too when they want the same.
#[derive(Default)]
struct Starts {
    all: u64,
    /// The last one that runs. Those on their way are not to be had: they would be quicker than one that the test starts.
    ready: Option<u64>,
}

static STARTS: LazyLock<Mutex<HashMap<String, Starts>>> = LazyLock::new(Mutex::default);

impl Starts {
    fn take(&mut self) -> u64 {
        self.ready.unwrap_or_else(|| {
            self.all += 1;
            self.all
        })
    }
}

impl Browser {
    /// The one that the tests of a project share.
    pub fn shared(kind: Name) -> Rc<Self> {
        Rc::new(Self { kind, ..Self::default() })
    }

    /// An option of the project, or what the test said instead.
    pub fn option(&self, world: &World, name: &str) -> Value {
        let known = world.option(name);
        match &self.launch {
            Some(launch) if name == "launchOptions" => {
                let mut all = options(Some(&known));
                all.extend(launch.clone());
                Value::object(all)
            }
            _ => known,
        }
    }

    /// What the plugin has to know about it, if it is not the usual one.
    pub fn config(&self, world: &World) -> Flow<Option<Json>> {
        let launch = settings::launch(|name| self.option(world, name))?;
        if self.alone.is_none() && self.start.is_none() {
            return Ok(launch);
        }
        let mut launch = launch.unwrap_or_else(|| json!({}));
        if let Some(start) = self.start {
            launch["start"] = start.into();
        }
        for (name, value) in self.alone.as_ref().and_then(Json::as_object).into_iter().flatten() {
            launch[name] = value.clone();
        }
        Ok(Some(launch))
    }

    /// Waits until the browser of the project runs for one more context. The test does not pay for that, only for what it starts itself.
    pub async fn start(&self, world: &World) -> Flow<()> {
        let Some(test) = world.test().filter(|_| self.launch.is_none()) else { return Ok(()) };
        let mut forecast = json!({ "sessions": 0, "at_once": 0 });
        if let Some(launch) = self.config(world)? {
            forecast["config"] = json!({ "launch": launch });
        }
        if self.started.borrow_mut().insert((forecast.to_string(), self.known().len())) {
            let work = world.line.request(world, &self.kind, Method::Prepare, None, None, &forecast);
            // If it cannot start, opening a context says why.
            let _ = test.apart("browser".into(), Duration::ZERO, work).await;
        }
        Ok(())
    }

    pub fn is_alone(&self) -> bool {
        self.alone.is_some()
    }

    /// A browser that nothing else uses, with the context it has from the start.
    pub async fn take(
        world: &Rc<World>,
        kind: Name,
        launch: Fields,
        mut alone: Json,
        options: Fields,
    ) -> Flow<(Rc<Self>, Rc<Context>)> {
        // It ends with the attempt that has it.
        world.cannot_repeat();
        alone["number"] = next_number().into();
        let browser = Rc::new(Self { kind, launch: Some(launch), alone: Some(alone), ..Self::default() });
        let context = Context::open(&browser, world, options, true).await?;
        Ok((browser, context))
    }

    /// What the test and the project want of a context.
    fn all_options(world: &World, given: Fields) -> Flow<Fields> {
        let mut all: Fields = OPTIONS.iter().map(|name| (Name::from(*name), world.option(name))).collect();
        if let Some(table) = &*world.table.borrow() {
            add_context_options(&mut all, table, &world.option("contextOptions"));
        }
        all.extend(given);
        if let Some(name) = UNSUPPORTED_OPTIONS.iter().find(|name| all.get(**name).is_some_and(|value| !value.is_nothing())) {
            return Err(Stop::gap(format_args!("the option \"{name}\" of browser.newContext()")));
        }
        Ok(all)
    }

    async fn open(self: &Rc<Self>, world: &Rc<World>, given: Fields) -> Flow<Rc<Context>> {
        if self.is_closed.get() {
            return Err(Stop::error("browser.newContext: Target page, context or browser has been closed"));
        }
        Context::open(self, world, Self::all_options(world, given)?, false).await
    }

    /// It is gone, whoever ended it.
    pub fn lose(self: &Rc<Self>, world: &Rc<World>) {
        if !self.is_closed.replace(true) {
            self.listeners.emit(world, "disconnected", &Value::Host(Rc::clone(self) as _));
        }
    }

    pub fn note(&self, context: &Rc<Context>) {
        self.contexts.borrow_mut().push(Rc::downgrade(context));
    }

    /// A page that the test does not see, for talking to the browser itself.
    async fn hidden_page(self: &Rc<Self>, world: &Rc<World>) -> Flow<Rc<Page>> {
        let context = Context::open(self, world, Fields::default(), false).await?;
        self.contexts.borrow_mut().pop();
        context.new_page(world).await
    }

    async fn version(self: &Rc<Self>, world: &Rc<World>) -> Flow<Value> {
        let page = self.hidden_page(world).await?;
        let session = CdpSession::open(&page, world, true).await?;
        let told = session.ask_quietly(world, "Browser.getVersion", serde_json::json!({})).await?;
        page.context.close(world).await?;
        let product = told["product"].as_str().unwrap_or_default();
        Ok(product.split_once('/').map_or(product, |(_, version)| version).into())
    }

    fn known(&self) -> Vec<Rc<Context>> {
        self.contexts.borrow_mut().retain(|context| context.strong_count() > 0);
        self.contexts.borrow().iter().filter_map(Weak::upgrade).filter(|context| !context.is_closed()).collect()
    }

    async fn close(self: &Rc<Self>, world: &Rc<World>) -> Flow<()> {
        // The one that a browser has from the start comes last, as the browser goes with it.
        for context in self.known().into_iter().rev() {
            context.end(world).await?;
        }
        if let Some(hold) = self.hold.as_ref().filter(|_| !self.is_closed.get()) {
            hold.end(world).await?;
        }
        if self.launch.is_some() {
            self.lose(world);
            tokio::task::yield_now().await;
        } else {
            self.listeners.emit(world, "disconnected", &Value::Host(Rc::clone(self) as _));
        }
        Ok(())
    }
}

impl Holder for Browser {
    fn lose(self: Rc<Self>, world: &Rc<World>) {
        Self::lose(&self, world);
    }
}

impl Emitter for Browser {
    fn listeners(&self) -> &Listeners {
        &self.listeners
    }

    fn expect(self: &Rc<Self>, _: &Rc<World>, event: &str) -> Flow<()> {
        if event == "disconnected" { Ok(()) } else { Err(Stop::gap(format_args!("the event \"{event}\" of a browser"))) }
    }

    fn patience(&self) -> Option<f64> {
        None
    }
}

impl Host for Browser {
    fn kind(&self) -> &'static str {
        "browser"
    }

    fn takes_time(&self, method: &str) -> bool {
        method != "version"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "newContext" => Value::Host(self.open(&world, options(arguments.first())).await?),
                "newPage" => {
                    let context = self.open(&world, options(arguments.first())).await?;
                    context.is_for_page.set(true);
                    Value::Host(context.new_page(&world).await?)
                }
                "contexts" => Value::list(self.known().into_iter().map(|context| Value::Host(context))),
                "newBrowserCDPSession" => {
                    let page = self.hidden_page(&world).await?;
                    Value::Host(CdpSession::open(&page, &world, true).await?)
                }
                "version" => self.version(&world).await?,
                "isConnected" => (!self.is_closed.get()).into(),
                "browserType" => Value::Host(Rc::new(BrowserType(Name::clone(&self.kind)))),
                "close" => {
                    self.close(&world).await?;
                    Value::Undefined
                }
                _ => match events::call(&self, &world, &method, &arguments).await {
                    Some(outcome) => outcome?,
                    None => return Err(Stop::gap(format_args!("browser.{method}()"))),
                },
            })
        })
    }
}

/// `chromium` and the others, which start browsers.
pub struct BrowserType(Name);

impl BrowserType {
    pub fn all() -> impl Iterator<Item = (Name, Value)> {
        ["chromium", "firefox", "webkit"].map(Name::from).into_iter().map(|kind| {
            let starts = Value::Host(Rc::new(Self(Name::clone(&kind))));
            (kind, starts)
        })
    }
}

impl Host for BrowserType {
    fn kind(&self) -> &'static str {
        "browserType"
    }

    fn takes_time(&self, method: &str) -> bool {
        method != "name"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let (first, second) = (argument(&arguments, 0), argument(&arguments, 1));
            let kind = Name::clone(&self.0);
            Ok(match &*method {
                "launch" => Value::Host(launch(&world, kind, options(Some(&first))).await?),
                "launchPersistentContext" => Value::Host(keep_profile(&world, kind, &first, options(Some(&second))).await?),
                "connectOverCDP" => Value::Host(join(&world, kind, &first, &second).await?),
                "launchServer" => Value::Host(BrowserServer::start(&world, kind, options(Some(&first))).await?),
                "connect" => Value::Host(connect(&world, kind, &first, &second).await?),
                "name" => Value::Text(kind),
                _ => return Err(Stop::gap(format_args!("{kind}.{method}()"))),
            })
        })
    }

    fn is_equal(&self, other: &Value) -> bool {
        other.as_host::<Self>().is_some_and(|other| other.0 == self.0)
    }
}

/// Starts a browser with its first context, which nobody has asked for yet.
async fn launch(world: &World, kind: Name, given: Fields) -> Flow<Rc<Browser>> {
    let mut browser = Browser { kind, launch: Some(given), ..Browser::default() };
    let config = browser.config(world)?;
    let is_shared = world.browser().kind == browser.kind && config == settings::launch(|name| world.option(name))?;
    if !is_shared {
        let name = json!([&*browser.kind, config]).to_string();
        let start = STARTS.lock().unwrap().entry(name.clone()).or_default().take();
        browser.start = Some(start);
        let forecast = json!({ "sessions": 1, "at_once": 1, "config": { "launch": browser.config(world)? } });
        let work = world.line.request(world, &browser.kind, Method::Prepare, None, None, &forecast);
        let started = perform(world, || format!("launch {forecast}"), false, None, work).await;
        started.unwrap_or_else(|_| Err(diverged())).map_err(|error| failed("browserType.launch", &error))?;
        STARTS.lock().unwrap().entry(name).or_default().ready = Some(start);
    }
    Ok(Rc::new(browser))
}

/// A browser that keeps in `folder` what sites store.
async fn keep_profile(world: &Rc<World>, kind: Name, folder: &Value, mut given: Fields) -> Flow<Rc<Context>> {
    let folder = folder.to_text();
    let alone = if folder.is_empty() {
        json!({})
    } else {
        let folder = std::path::absolute(&folder).map_err(|error| Stop::error(format!("{folder}: {error}")))?;
        json!({ "profile": folder })
    };
    let mut launch = given.clone();
    launch.retain(|name, _| settings::LAUNCH.contains(&&**name));
    // The browser as a whole goes through it.
    given.shift_remove("proxy");
    let options = Browser::all_options(world, given)?;
    Ok(Browser::take(world, kind, launch, alone, options).await?.1)
}

/// A browser that runs already.
async fn join(world: &Rc<World>, kind: Name, first: &Value, second: &Value) -> Flow<Rc<Browser>> {
    let (address, given) = match first {
        Value::Text(address) => (address.to_string(), second),
        _ => (first.field("endpointURL").to_text(), first),
    };
    let alone = remote(address, given);
    let options = Fields::from_iter([("viewport".into(), Value::Null)]);
    Ok(Browser::take(world, kind, Fields::default(), alone, options).await?.0)
}

/// Where a browser runs already, and what it wants to hear.
fn remote(address: String, given: &Value) -> Json {
    let headers = given.field("headers").to_json().filter(Json::is_object).unwrap_or_else(|| json!({}));
    let timeout = given.field("timeout").as_number().unwrap_or(30_000.0);
    json!({ "remote": { "address": address, "headers": headers, "timeout": timeout as u64 } })
}

/// A server that this or another run started, whose contexts are its own.
async fn connect(world: &Rc<World>, kind: Name, first: &Value, second: &Value) -> Flow<Rc<Browser>> {
    let (address, given) = match first {
        Value::Text(address) => (address.to_string(), second),
        _ => (first.field("wsEndpoint").to_text(), first),
    };
    if !given.field("exposeNetwork").is_nothing() {
        return Err(Stop::gap("the option \"exposeNetwork\" of browserType.connect()"));
    }
    if !address.contains("/devtools/browser/") {
        return Err(Stop::gap("browserType.connect() to a server that EveryTest did not start"));
    }
    let mut alone = remote(address, given);
    alone["is_public"] = true.into();
    alone["number"] = next_number().into();
    let hold = Hold::open(world, &kind, "browserType.connect", &alone).await?;
    let browser =
        Rc::new(Browser { kind, launch: Some(Fields::default()), alone: Some(alone), hold: Some(hold), ..Browser::default() });
    let holder: Weak<dyn Holder> = Rc::downgrade(&(Rc::clone(&browser) as Rc<dyn Holder>));
    browser.hold.iter().for_each(|hold| hold.tell(world, Weak::clone(&holder)));
    Ok(browser)
}

/// A browser that others join.
struct BrowserServer {
    hold: Hold,
    address: String,
    pid: Option<u32>,
    is_closed: Cell<bool>,
    listeners: Listeners,
}

impl BrowserServer {
    async fn start(world: &Rc<World>, kind: Name, mut given: Fields) -> Flow<Rc<Self>> {
        #[derive(Deserialize)]
        struct Endpoint {
            address: String,
            pid: Option<u32>,
        }
        if let Some(name) = ["host", "wsPath"].into_iter().find(|name| given.get(*name).is_some_and(|value| !value.is_nothing()))
        {
            return Err(Stop::gap(format_args!("the option \"{name}\" of browserType.launchServer()")));
        }
        let port = given.shift_remove("port").and_then(|port| port.as_number()).unwrap_or_default();
        let wanted = Browser { kind, launch: Some(given), alone: Some(json!({})), ..Browser::default() };
        let mut launch = wanted.config(world)?.unwrap_or_else(|| json!({}));
        let mut flags = launch["args"].as_array().cloned().unwrap_or_default();
        flags.push(format!("--remote-debugging-port={port}").into());
        launch["args"] = flags.into();
        launch["is_public"] = true.into();
        launch["number"] = next_number().into();
        let hold = Hold::open(world, &wanted.kind, "browserType.launchServer", &launch).await?;
        let nothing = json!({});
        let work = world.line.request(world, &hold.0, Method::Call, Some(hold.1), Some("endpoint"), &nothing);
        let told = perform(world, || "endpoint".to_owned(), false, None, work).await.unwrap_or_else(|_| Err(diverged()));
        let Endpoint { address, pid } =
            told.and_then(|told| parsed(told.as_ref())).map_err(|error| failed("browserType.launchServer", &error))?;
        let server = Rc::new(Self { hold, address, pid, is_closed: Cell::default(), listeners: Listeners::default() });
        let holder: Weak<dyn Holder> = Rc::downgrade(&(Rc::clone(&server) as Rc<dyn Holder>));
        server.hold.tell(world, holder);
        Ok(server)
    }

    async fn close(self: &Rc<Self>, world: &Rc<World>) -> Flow<()> {
        if !self.is_closed.get() {
            self.hold.end(world).await?;
            Rc::clone(self).lose(world);
            // Listeners hear of it before the test goes on.
            tokio::task::yield_now().await;
        }
        Ok(())
    }
}

impl Holder for BrowserServer {
    fn lose(self: Rc<Self>, world: &Rc<World>) {
        if !self.is_closed.replace(true) {
            self.listeners.emit(world, "close", &Value::Null);
        }
    }
}

impl Emitter for BrowserServer {
    fn listeners(&self) -> &Listeners {
        &self.listeners
    }

    fn expect(self: &Rc<Self>, _: &Rc<World>, event: &str) -> Flow<()> {
        if event == "close" { Ok(()) } else { Err(Stop::gap(format_args!("the event \"{event}\" of a browser server"))) }
    }

    fn patience(&self) -> Option<f64> {
        None
    }
}

impl Host for BrowserServer {
    fn kind(&self) -> &'static str {
        "browserServer"
    }

    fn takes_time(&self, method: &str) -> bool {
        !matches!(method, "wsEndpoint" | "process")
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "wsEndpoint" => self.address.as_str().into(),
                "process" => Value::Host(Rc::new(BrowserProcess(self.pid))),
                "close" | "kill" => {
                    self.close(&world).await?;
                    Value::Undefined
                }
                _ => match events::call(&self, &world, &method, &arguments).await {
                    Some(outcome) => outcome?,
                    None => return Err(Stop::gap(format_args!("browserServer.{method}()"))),
                },
            })
        })
    }
}

struct BrowserProcess(Option<u32>);

impl Host for BrowserProcess {
    fn kind(&self) -> &'static str {
        "childProcess"
    }

    fn get(&self, name: &str) -> Option<Value> {
        (name == "pid").then(|| self.0.map_or(Value::Undefined, |pid| f64::from(pid).into()))
    }

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move { Err(Stop::gap(format_args!("{method}() of the process of a browser server"))) })
    }
}

pub const METHODS: &[&str] = &[
    "browser",
    "browserType",
    "connect",
    "connectOverCDP",
    "isConnected",
    "kill",
    "launch",
    "launchPersistentContext",
    "launchServer",
    "newBrowserCDPSession",
    "pdf",
    "process",
    "startCSSCoverage",
    "startJSCoverage",
    "stopCSSCoverage",
    "stopJSCoverage",
    "version",
    "wsEndpoint",
    "addLocatorHandler",
    "removeLocatorHandler",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_browsers_that_run_are_shared() {
        let mut starts = Starts::default();
        assert_eq!((starts.take(), starts.take()), (1, 2));
        starts.ready = Some(1);
        assert_eq!((starts.take(), starts.take()), (1, 1));
    }
}
