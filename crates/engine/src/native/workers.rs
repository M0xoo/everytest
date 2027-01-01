//! Web workers and service workers, which run scripts beside the pages of a test.

use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

use everytest_language::Name;
use everytest_protocol::Json;
use serde_json::json;

use super::{
    World,
    browser::{Page, Params, argument},
    events::{self, Emitter, Listeners},
    handles::{JsHandle, PageCall},
    value::{Flow, Host, Local, Stop, Value},
    values::unpack,
};

pub struct Worker {
    /// A service worker has one of its own, which the test does not see.
    page: Weak<Page>,
    /// How the plugin calls it within the page; nothing for a service worker.
    id: Option<String>,
    url: String,
    is_closed: Cell<bool>,
    listeners: Listeners,
}

impl Worker {
    pub fn new(page: &Rc<Page>, id: Option<String>, url: String) -> Rc<Self> {
        Rc::new(Self { page: Rc::downgrade(page), id, url, is_closed: Cell::default(), listeners: Listeners::default() })
    }

    pub fn is(&self, id: &str) -> bool {
        self.id.as_deref() == Some(id)
    }

    pub fn is_service(&self) -> bool {
        self.id.is_none()
    }

    pub fn end(self: &Rc<Self>, world: &Rc<World>) {
        if !self.is_closed.replace(true) {
            self.listeners.emit(world, "close", &Value::Host(Rc::clone(self) as _));
        }
    }

    /// Tells whoever listens to the worker itself.
    pub fn tell(&self, world: &Rc<World>, event: &str, value: &Value) {
        self.listeners.emit(world, event, value);
    }

    async fn run(&self, world: &World, method: &str, call: PageCall<'_>) -> Flow<(Rc<Page>, Option<Json>)> {
        let gone = || Stop::error(format!("worker.{method}: Target page, context or browser has been closed"));
        let page = self.page.upgrade().filter(|_| !self.is_closed.get()).ok_or_else(gone)?;
        // Where it had got to would be missing when the test goes on without its first steps.
        world.cannot_repeat();
        let mut asked: Params = call.params(world)?;
        if let Some(id) = &self.id {
            asked.insert("within".to_owned(), json!([{ "kind": "frame", "id": id }]));
        }
        let answer = page.step(world, || format!("worker.{method}()"), "evaluate", asked, None).await?;
        Ok((page, answer))
    }
}

impl Emitter for Worker {
    fn listeners(&self) -> &Listeners {
        &self.listeners
    }

    fn expect(self: &Rc<Self>, world: &Rc<World>, event: &str) -> Flow<()> {
        match event {
            "close" => Ok(()),
            "console" => self.page.upgrade().map_or(Ok(()), |page| page.expect(world, event)),
            _ => Err(Stop::gap(format_args!("the event \"{event}\" of a worker"))),
        }
    }

    fn need(&self, event: &str) {
        if let Some(page) = self.page.upgrade() {
            page.need(event);
        }
    }

    fn patience(&self) -> Option<f64> {
        self.page.upgrade()?.patience()
    }
}

impl Host for Worker {
    fn kind(&self) -> &'static str {
        "worker"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            let (function, given) = (argument(&arguments, 0), argument(&arguments, 1));
            let call = PageCall::new(&function, "argument", given);
            Ok(match &*method {
                "url" => self.url.as_str().into(),
                "evaluate" => unpack(self.run(&world, &method, call).await?.1.as_ref()),
                "evaluateHandle" => {
                    let (page, kept) = self.run(&world, &method, PageCall { keep: true, ..call }).await?;
                    Value::Host(JsHandle::read(&world, &page, kept.as_ref())?)
                }
                _ => match events::call(&self, &world, &method, &arguments).await {
                    Some(outcome) => outcome?,
                    None => return Err(Stop::gap(format_args!("worker.{method}()"))),
                },
            })
        })
    }
}

pub const METHODS: &[&str] = &["serviceWorkers", "worker", "workers"];
