//! Browsers: the one every test shares, and those a test starts itself.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::atomic::{AtomicU64, Ordering},
};

use everytest_language::Name;
use everytest_protocol::Method;
use serde_json::{Value as Json, json};

use super::{
    World,
    browser::{Context, PLUGIN, Page, argument, diverged, failed, options},
    cdp::CdpSession,
    events::{self, Emitter, Listeners},
    fixtures::{OPTIONS, UNSUPPORTED_OPTIONS, add_context_options},
    journal::perform,
    settings,
    value::{Fields, Flow, Host, Local, Stop, Value},
};

#[derive(Default)]
pub struct Browser {
    /// How the test wants it started; without that it is the one of the project.
    launch: Option<Fields>,
    /// What tells the plugin that the whole browser is for the test alone, and which one it is.
    alone: Option<Json>,
    contexts: RefCell<Vec<Weak<Context>>>,
    is_closed: Cell<bool>,
    listeners: Listeners,
}

impl Browser {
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
        let Some(alone) = &self.alone else { return Ok(launch) };
        let mut launch = launch.unwrap_or_else(|| json!({}));
        for (name, value) in alone.as_object().into_iter().flatten() {
            launch[name] = value.clone();
        }
        Ok(Some(launch))
    }

    pub fn is_alone(&self) -> bool {
        self.alone.is_some()
    }

    /// A browser that nothing else uses, with the context it has from the start.
    async fn take(world: &Rc<World>, launch: Fields, mut alone: Json, options: Fields) -> Flow<(Rc<Self>, Rc<Context>)> {
        static TAKEN: AtomicU64 = AtomicU64::new(0);
        // It ends with the attempt that has it.
        world.cannot_repeat();
        alone["number"] = TAKEN.fetch_add(1, Ordering::Relaxed).into();
        let browser = Rc::new(Self { launch: Some(launch), alone: Some(alone), ..Self::default() });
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
        let context = Context::open(self, world, Fields::new(), false).await?;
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
        if self.launch.is_some() {
            self.lose(world);
            tokio::task::yield_now().await;
        } else {
            self.listeners.emit(world, "disconnected", &Value::Host(Rc::clone(self) as _));
        }
        Ok(())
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
                "newPage" => Value::Host(self.open(&world, options(arguments.first())).await?.new_page(&world).await?),
                "contexts" => Value::list(self.known().into_iter().map(|context| Value::Host(context))),
                "newBrowserCDPSession" => {
                    let page = self.hidden_page(&world).await?;
                    Value::Host(CdpSession::open(&page, &world, true).await?)
                }
                "version" => self.version(&world).await?,
                "isConnected" => (!self.is_closed.get()).into(),
                "browserType" => Value::Host(Rc::new(BrowserType)),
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

/// `chromium`, which starts browsers.
pub struct BrowserType;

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
            Ok(match &*method {
                "launch" => Value::Host(launch(&world, options(Some(&first))).await?),
                "launchPersistentContext" => Value::Host(keep_profile(&world, &first, options(Some(&second))).await?),
                "connectOverCDP" => Value::Host(join(&world, &first, &second).await?),
                "name" => "chromium".into(),
                _ => return Err(Stop::gap(format_args!("chromium.{method}()"))),
            })
        })
    }

    fn is_equal(&self, other: &Value) -> bool {
        other.as_host::<Self>().is_some()
    }
}

/// Starts a browser with its first context, which nobody has asked for yet.
async fn launch(world: &World, given: Fields) -> Flow<Rc<Browser>> {
    let browser = Browser { launch: Some(given), ..Browser::default() };
    let config = browser.config(world)?;
    if config != settings::launch(|name| world.option(name))? {
        let forecast = json!({ "sessions": 1, "at_once": 1, "config": { "launch": config } });
        let work = world.line.request(PLUGIN, Method::Prepare, None, None, &forecast);
        let started = perform(world, || format!("launch {forecast}"), false, None, work).await;
        started.unwrap_or_else(|_| Err(diverged())).map_err(|error| failed("browserType.launch", &error))?;
    }
    Ok(Rc::new(browser))
}

/// A browser that keeps in `folder` what sites store.
async fn keep_profile(world: &Rc<World>, folder: &Value, mut given: Fields) -> Flow<Rc<Context>> {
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
    Ok(Browser::take(world, launch, alone, options).await?.1)
}

/// A browser that runs already.
async fn join(world: &Rc<World>, first: &Value, second: &Value) -> Flow<Rc<Browser>> {
    let (address, given) = match first {
        Value::Text(address) => (address.to_string(), second),
        _ => (first.field("endpointURL").to_text(), first),
    };
    let headers = given.field("headers").to_json().filter(Json::is_object).unwrap_or_else(|| json!({}));
    let timeout = given.field("timeout").as_number().unwrap_or(30_000.0);
    let alone = json!({ "remote": { "address": address, "headers": headers, "timeout": timeout as u64 } });
    let options = Fields::from_iter([("viewport".into(), Value::Null)]);
    Ok(Browser::take(world, Fields::new(), alone, options).await?.0)
}

pub const METHODS: &[&str] = &[
    "browser",
    "browserType",
    "connectOverCDP",
    "isConnected",
    "launch",
    "launchPersistentContext",
    "newBrowserCDPSession",
    "pdf",
    "startCSSCoverage",
    "startJSCoverage",
    "stopCSSCoverage",
    "stopJSCoverage",
    "version",
    "addLocatorHandler",
    "removeLocatorHandler",
];
