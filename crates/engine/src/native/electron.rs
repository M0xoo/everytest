//! Electron apps, which a test starts and then drives like a browser.

use std::rc::Rc;

use everytest_language::Name;
use serde_json::json;

use super::{
    World,
    browser::{Context, Page, argument, options},
    cdp::CdpSession,
    events::{self, Emitter, Listeners},
    handles::{JsHandle, PageCall},
    launched::Browser,
    value::{Fields, Flow, Host, Local, Stop, Value},
};
use crate::worker::BROWSER;

/// What the project decides for windows too.
const SHARED: &[&str] = &["actionTimeout", "navigationTimeout"];

/// `_electron`, which starts apps.
pub struct Electron;

impl Host for Electron {
    fn kind(&self) -> &'static str {
        "electron"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            match &*method {
                "launch" => Ok(Value::Host(App::launch(&world, options(arguments.first())).await?)),
                _ => Err(Stop::gap(format_args!("electron.{method}()"))),
            }
        })
    }
}

struct App {
    context: Rc<Context>,
    /// Stands for the main process.
    main: Rc<Page>,
    /// What `require('electron')` answers there.
    electron: Rc<JsHandle>,
    pid: Option<u32>,
    listeners: Listeners,
}

impl App {
    async fn launch(world: &Rc<World>, mut given: Fields) -> Flow<Rc<Self>> {
        // What is left after these is about its windows.
        let mut about = |name: &str| given.shift_remove(name).filter(|value| !value.is_nothing());
        let [arguments, env, executable] = ["args", "env", "executablePath"].map(&mut about);
        let [folder, timeout] = ["cwd", "timeout"].map(&mut about);
        let folder = folder.map_or_else(|| ".".to_owned(), |folder| folder.to_text());
        let folder = std::path::absolute(&folder).map_err(|error| Stop::error(format!("{folder}: {error}")))?;
        let timeout = timeout.and_then(|timeout| timeout.as_number()).filter(|timeout| *timeout > 0.0).unwrap_or(30_000.0);
        // Even what is missing, as it would be what the project wants of its browser.
        let alone = json!({
            "args": arguments.and_then(|arguments| arguments.to_json()).unwrap_or_else(|| json!([])),
            "env": env.and_then(|env| env.to_json()),
            "executable": executable.map(|path| path.to_text()),
            "proxy": null,
            "electron": { "directory": folder, "project": world.directory, "timeout": timeout as u64 },
        });
        given.insert("viewport".into(), Value::Null);
        given.extend(SHARED.iter().map(|name| (Name::from(*name), world.option(name))));
        let (browser, context) = Browser::take(world, BROWSER.into(), Fields::default(), alone, given).await?;
        let (main, pid) = context.begin_main(world).await?;
        let find = Value::InPage("() => globalThis[Symbol.for('everytest')].electron".into());
        let call = PageCall { keep: true, ..PageCall::new(&find, "", Value::Undefined) };
        let found = main.step(world, || "electron.launch()".to_owned(), "evaluate", call.params(world)?, None).await?;
        let app = Rc::new(Self {
            electron: JsHandle::read(world, &main, found.as_ref())?,
            context,
            main,
            pid,
            listeners: Listeners::default(),
        });

        let hand_on = |event: &'static str, itself: bool| {
            let app = Rc::downgrade(&app);
            Value::native(event, move |world, arguments| {
                if let Some(app) = app.upgrade() {
                    let value = if itself { Value::Host(Rc::clone(&app) as _) } else { argument(&arguments, 0) };
                    app.listeners.emit(&world, event, &value);
                }
                std::future::ready(Ok(Value::Undefined))
            })
        };
        app.context.listeners().tell(world, "page", hand_on("window", false));
        app.main.listeners().tell(world, "console", hand_on("console", false));
        browser.listeners().tell(world, "disconnected", hand_on("close", true));
        Ok(app)
    }

    /// The window of the app that shows a page, as an object of the main process.
    async fn window_of(&self, world: &Rc<World>, page: &Value) -> Flow<Value> {
        let page =
            page.as_host::<Page>().ok_or_else(|| Stop::type_error("electronApplication.browserWindow: expected a page"))?;
        let session = CdpSession::open(&page, world, false).await?;
        let target = session.ask_quietly(world, "Target.getTargetInfo", json!({})).await?;
        let find = "({ BrowserWindow, webContents }, id) => BrowserWindow.fromWebContents(webContents.fromDevToolsTargetId(id))";
        let given = vec![Value::InPage(find.into()), Value::from_json(&target["targetInfo"]["targetId"])];
        Rc::clone(&self.electron).call(Rc::clone(world), "evaluateHandle".into(), given).await
    }
}

impl Emitter for App {
    fn listeners(&self) -> &Listeners {
        &self.listeners
    }

    fn expect(self: &Rc<Self>, world: &Rc<World>, event: &str) -> Flow<()> {
        match event {
            "close" | "window" => Ok(()),
            "console" => self.main.expect(world, event),
            _ => Err(Stop::gap(format_args!("the event \"{event}\" of an Electron app"))),
        }
    }

    fn patience(&self) -> Option<f64> {
        self.context.patience()
    }
}

impl Host for App {
    fn kind(&self) -> &'static str {
        "electronApplication"
    }

    fn takes_time(&self, method: &str) -> bool {
        !matches!(method, "context" | "process" | "windows")
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "evaluate" | "evaluateHandle" => return Rc::clone(&self.electron).call(world, method, arguments).await,
                "windows" => Value::list(self.context.open_pages().into_iter().map(|page| Value::Host(page))),
                "firstWindow" => match self.context.open_pages().into_iter().next() {
                    Some(page) => Value::Host(page),
                    None => {
                        let limit = argument(&arguments, 0).field("timeout").as_number();
                        let any = events::by_function(Value::Undefined);
                        events::wait_for(&self, &world, "firstWindow()", "window", any, limit, "a window").await?
                    }
                },
                "browserWindow" => self.window_of(&world, &argument(&arguments, 0)).await?,
                "context" => Value::Host(Rc::clone(&self.context) as _),
                "process" => Value::Host(Rc::new(AppProcess(self))),
                "close" => {
                    self.context.end(&world).await?;
                    Value::Undefined
                }
                _ => match events::call(&self, &world, &method, &arguments).await {
                    Some(outcome) => outcome?,
                    None => return Err(Stop::gap(format_args!("electronApplication.{method}()"))),
                },
            })
        })
    }
}

struct AppProcess(Rc<App>);

impl Host for AppProcess {
    fn kind(&self) -> &'static str {
        "childProcess"
    }

    fn get(&self, name: &str) -> Option<Value> {
        (name == "pid").then(|| self.0.pid.map_or(Value::Undefined, |pid| f64::from(pid).into()))
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, _: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            if &*method != "kill" {
                return Err(Stop::gap(format_args!("{method}() of the process of an Electron app")));
            }
            self.0.context.end(&world).await?;
            Ok(true.into())
        })
    }
}

pub const METHODS: &[&str] = &["browserWindow", "firstWindow", "windows"];
