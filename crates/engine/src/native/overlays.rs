//! What `addLocatorHandler` is for: things that show up at any time and are in the way.

use std::{
    cell::{Cell, RefCell},
    pin::pin,
    rc::{Rc, Weak},
    time::Duration,
};

use everytest_protocol::PluginError;
use serde_json::json;
use tokio::time::sleep;

use super::{
    World,
    browser::{Locator, Page, Reply, parsed},
    interpret::call_and_wait,
    value::{Flow, Stop, Value},
};

/// How often to look while an action waits.
const PAUSE: Duration = Duration::from_millis(100);

/// The actions that wait until an element can be used.
const ACTIONS: &[&str] = &[
    "click",
    "drag",
    "expect",
    "fill",
    "focus",
    "hover",
    "press",
    "scroll_into_view",
    "select",
    "select_text",
    "set_files",
    "tap",
    "wait_for",
];

struct Handler {
    locator: Rc<Locator>,
    function: Value,
    left: Cell<Option<usize>>,
    /// Goes on although what it handled still shows.
    is_impatient: bool,
}

#[derive(Default)]
pub struct Overlays {
    handlers: RefCell<Vec<Rc<Handler>>>,
    is_busy: Cell<bool>,
    world: RefCell<Weak<World>>,
}

impl Overlays {
    pub fn add(&self, world: &Rc<World>, locator: Rc<Locator>, function: Value, options: &Value) {
        *self.world.borrow_mut() = Rc::downgrade(world);
        let left = Cell::new(super::builtins::index(&options.field("times")));
        let is_impatient = options.field("noWaitAfter").is_true();
        self.handlers.borrow_mut().push(Rc::new(Handler { locator, function, left, is_impatient }));
    }

    pub fn remove(&self, locator: &Locator) {
        self.handlers.borrow_mut().retain(|handler| handler.locator.parts != locator.parts);
    }

    /// Whether anything has to be looked out for during `action`.
    pub fn matter_to(&self, action: &str) -> bool {
        !self.handlers.borrow().is_empty() && !self.is_busy.get() && ACTIONS.contains(&action)
    }

    /// Handles what shows now.
    async fn handle(&self, page: &Rc<Page>, world: &Rc<World>) -> Flow<()> {
        let handlers = self.handlers.borrow().clone();
        for handler in handlers {
            if handler.left.get() == Some(0) {
                continue;
            }
            let mut target = handler.locator.parts.clone();
            let whole = target.clone();
            target.push(json!({ "kind": "nth", "index": 0 }));
            let shows = page.tell_plugin(world, "read", json!({ "target": target, "property": "visible" })).await;
            if !shows.is_ok_and(|shows| parsed::<bool>(shows.as_ref()).unwrap_or_default()) {
                continue;
            }
            handler.left.set(handler.left.get().map(|left| left - 1));
            let arguments = vec![Value::Host(Rc::clone(&handler.locator) as _)];
            call_and_wait(world, &handler.function, arguments).await?;
            if !handler.is_impatient {
                let gone = page.tell_plugin(world, "wait_for", json!({ "target": whole, "state": "hidden" })).await;
                gone.map_err(|_| {
                    let title = &handler.locator.title;
                    Stop::named("TimeoutError", format!("{title} still shows after its handler, which was to take it away"))
                })?;
            }
        }
        Ok(())
    }

    /// Does an action, and looks before it begins and while it waits.
    pub async fn during(&self, page: &Rc<Page>, action: impl Future<Output = Reply>) -> Reply {
        let mut action = pin!(action);
        loop {
            let world = self.world.borrow().upgrade();
            if let Some(world) = world {
                self.is_busy.set(true);
                let handled = self.handle(page, &world).await;
                self.is_busy.set(false);
                handled.map_err(|stop| PluginError::internal(stop.message()))?;
            }
            tokio::select! {
                biased;
                reply = &mut action => return reply,
                () = sleep(PAUSE) => {}
            }
        }
    }
}
