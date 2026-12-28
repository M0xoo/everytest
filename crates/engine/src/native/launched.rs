//! Browsers: the one every test shares, and those a test starts itself.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use everytest_language::Name;

use super::{
    World,
    browser::{Context, Page, argument, options},
    cdp::CdpSession,
    events::{self, Emitter, Listeners},
    fixtures::{OPTIONS, UNSUPPORTED_OPTIONS, add_context_options},
    value::{Fields, Flow, Host, Local, Stop, Value},
};

#[derive(Default)]
pub struct Browser {
    /// How the test wants it started; without that it is the one of the project.
    launch: Option<Fields>,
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

    async fn open(self: &Rc<Self>, world: &Rc<World>, given: Fields) -> Flow<Rc<Context>> {
        if self.is_closed.get() {
            return Err(Stop::error("browser.newContext: Target page, context or browser has been closed"));
        }
        let mut all: Fields = OPTIONS.iter().map(|name| (Name::from(*name), world.option(name))).collect();
        if let Some(table) = &*world.table.borrow() {
            add_context_options(&mut all, table, &world.option("contextOptions"));
        }
        all.extend(given);
        if let Some(name) = UNSUPPORTED_OPTIONS.iter().find(|name| all.get(**name).is_some_and(|value| !value.is_nothing())) {
            return Err(Stop::gap(format_args!("the option \"{name}\" of browser.newContext()")));
        }
        Context::open(self, world, all).await
    }

    pub fn note(&self, context: &Rc<Context>) {
        self.contexts.borrow_mut().push(Rc::downgrade(context));
    }

    /// A page that the test does not see, for talking to the browser itself.
    async fn hidden_page(self: &Rc<Self>, world: &Rc<World>) -> Flow<Rc<Page>> {
        let context = Context::open(self, world, Fields::new()).await?;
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
        for context in self.known() {
            context.end(world).await?;
        }
        if !self.is_closed.replace(self.launch.is_some()) {
            self.listeners.emit(world, "disconnected", &Value::Host(Rc::clone(self) as _));
            tokio::task::yield_now().await;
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

    fn call(self: Rc<Self>, _: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        let outcome = match &*method {
            // It starts with its first context, which says what is wrong if it cannot.
            "launch" => {
                let launch = Some(options(Some(&argument(&arguments, 0))));
                Ok(Value::Host(Rc::new(Browser { launch, ..Browser::default() })))
            }
            "name" => Ok("chromium".into()),
            _ => Err(Stop::gap(format_args!("chromium.{method}()"))),
        };
        Box::pin(std::future::ready(outcome))
    }

    fn is_equal(&self, other: &Value) -> bool {
        other.as_host::<Self>().is_some()
    }
}

pub const METHODS: &[&str] = &[
    "browser",
    "browserType",
    "isConnected",
    "launch",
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
