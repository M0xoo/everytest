//! Connections that speak the browser's own protocol, for tests that ask for more than a page can do.

use std::{
    cell::Cell,
    rc::{Rc, Weak},
};

use everytest_language::Name;
use serde_json::Value as Json;

use super::{
    World,
    browser::{Page, argument, params, parsed, plain},
    events::{self, Emitter, Listeners},
    value::{Flow, Host, Local, Stop, Value},
};

pub struct CdpSession {
    page: Weak<Page>,
    id: String,
    is_detached: Cell<bool>,
    listeners: Listeners,
}

impl Emitter for CdpSession {
    fn listeners(&self) -> &Listeners {
        &self.listeners
    }

    fn expect(self: &Rc<Self>, _: &Rc<World>, _: &str) -> Flow<()> {
        Ok(())
    }

    fn patience(&self) -> Option<f64> {
        None
    }
}

impl CdpSession {
    pub async fn open(page: &Rc<Page>, world: &Rc<World>) -> Flow<Value> {
        // What it changes in the browser is not part of the steps a later attempt remembers.
        world.cannot_repeat();
        let opened = page.step(world, || "context.newCDPSession()".into(), "cdp_attach", params([]), None).await?;
        let id = parsed::<String>(opened.as_ref()).map_err(|error| Stop::error(error.to_string()))?;
        let session =
            Rc::new(Self { page: Rc::downgrade(page), id, is_detached: Cell::default(), listeners: Listeners::default() });
        page.sessions.borrow_mut().push(Rc::downgrade(&session));
        Ok(Value::Host(session))
    }

    /// Takes in an event of any connection.
    pub fn hear(&self, world: &Rc<World>, data: &Json) {
        if data["session"] == self.id.as_str()
            && let Some(event) = data["method"].as_str()
        {
            self.listeners.emit(world, event, &Value::from_json(&data["params"]));
        }
    }

    async fn ask(&self, world: &Rc<World>, title: &str, action: &str, command: &str, given: Option<Json>) -> Flow<Value> {
        let page = self.page.upgrade().filter(|_| !self.is_detached.get());
        let page = page.ok_or_else(|| Stop::error(format!("{title}: the session is closed")))?;
        let asked = params([("session", self.id.as_str().into()), ("method", command.into()), ("params", given.into())]);
        Ok(plain(page.step(world, || title.to_owned(), action, asked, None).await?))
    }
}

impl Host for CdpSession {
    fn kind(&self) -> &'static str {
        "cdpSession"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            if let Some(answer) = events::call(&self, &world, &method, &arguments).await {
                return answer;
            }
            match &*method {
                "send" => {
                    let command = argument(&arguments, 0).to_text();
                    let given = argument(&arguments, 1).to_json().unwrap_or_else(|| Json::Object(serde_json::Map::new()));
                    self.ask(&world, &format!("cdpSession.send('{command}')"), "cdp_send", &command, Some(given)).await
                }
                "detach" => {
                    self.ask(&world, "cdpSession.detach()", "cdp_detach", "", None).await?;
                    self.is_detached.set(true);
                    Ok(Value::Undefined)
                }
                _ => Err(Stop::gap(format_args!("cdpSession.{method}()"))),
            }
        })
    }
}
