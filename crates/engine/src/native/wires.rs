//! The web sockets a page opened, and what goes over them.

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};

use everytest_language::Name;
use serde::Deserialize;
use serde_json::Value as Json;

use super::{
    World,
    browser::Page,
    events::{self, Emitter, Listeners},
    value::{Flow, Host, Local, Stop, Value},
    web::{self, Bytes},
};

pub struct WebSocket {
    id: String,
    url: String,
    page: Weak<Page>,
    is_closed: Cell<bool>,
    listeners: Listeners,
}

/// The ones of a page that are still open.
#[derive(Default)]
pub struct Wires(RefCell<Vec<Rc<WebSocket>>>);

#[derive(Deserialize)]
struct Told {
    id: String,
    #[serde(flatten)]
    news: News,
}

#[derive(Deserialize)]
#[serde(tag = "news", rename_all = "snake_case")]
enum News {
    Opened { url: String },
    Sent { text: String, binary: bool },
    Received { text: String, binary: bool },
    Failed { error: String },
    Closed,
}

fn frame(text: String, is_binary: bool) -> Value {
    let payload = if is_binary { Bytes::value(web::from_base64(&text)) } else { text.into() };
    Value::object([("payload".into(), payload)].into_iter().collect())
}

impl Wires {
    /// Answers with a socket the page opened, which is news for the page itself.
    pub fn hear(&self, world: &Rc<World>, page: &Rc<Page>, data: Json) -> Option<Value> {
        let Told { id, news } = serde_json::from_value(data).ok()?;
        if let News::Opened { url } = news {
            let (page, is_closed, listeners) = (Rc::downgrade(page), Cell::default(), Listeners::default());
            let socket = Rc::new(WebSocket { id, url, page, is_closed, listeners });
            self.0.borrow_mut().push(Rc::clone(&socket));
            return Some(Value::Host(socket));
        }
        let socket = self.0.borrow().iter().find(|socket| socket.id == id).cloned()?;
        let listeners = &socket.listeners;
        match news {
            News::Opened { .. } => {}
            News::Sent { text, binary } => drop(listeners.emit(world, "framesent", &frame(text, binary))),
            News::Received { text, binary } => drop(listeners.emit(world, "framereceived", &frame(text, binary))),
            News::Failed { error } => {
                listeners.emit(world, "socketerror", &error.into());
                listeners.end_waits("socketerror", &Stop::error("Socket error"));
            }
            News::Closed => {
                self.0.borrow_mut().retain(|open| !Rc::ptr_eq(open, &socket));
                socket.is_closed.set(true);
                listeners.emit(world, "close", &Value::Host(Rc::clone(&socket) as _));
                listeners.end_waits("close", &Stop::error("Socket closed"));
            }
        }
        None
    }

    /// The page is gone.
    pub fn end_waits(&self, stop: &Stop) {
        self.0.borrow().iter().for_each(|socket| socket.listeners.end_waits("", stop));
    }
}

impl Emitter for WebSocket {
    fn listeners(&self) -> &Listeners {
        &self.listeners
    }

    fn expect(self: &Rc<Self>, _: &Rc<World>, event: &str) -> Flow<()> {
        match event {
            "close" | "framereceived" | "framesent" | "socketerror" => Ok(()),
            _ => Err(Stop::gap(format_args!("the event \"{event}\" of a web socket"))),
        }
    }

    fn patience(&self) -> Option<f64> {
        self.page.upgrade()?.patience()
    }
}

impl Host for WebSocket {
    fn kind(&self) -> &'static str {
        "webSocket"
    }

    fn takes_time(&self, method: &str) -> bool {
        method == "waitForEvent"
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        Box::pin(async move {
            Ok(match &*method {
                "url" => self.url.as_str().into(),
                "isClosed" => self.is_closed.get().into(),
                _ => match events::call(&self, &world, &method, &arguments).await {
                    Some(outcome) => outcome?,
                    None => return Err(Stop::gap(format_args!("webSocket.{method}()"))),
                },
            })
        })
    }
}
