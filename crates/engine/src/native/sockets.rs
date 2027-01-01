//! `routeWebSocket`: the test between a page and its web sockets.

use std::{
    cell::{Cell, RefCell},
    mem::take,
    rc::{Rc, Weak},
};

use everytest_language::Name;
use serde_json::{Value as Json, json};

use super::{
    World,
    browser::{Context, Page, argument},
    events::Blame,
    exposed::Caller,
    interpret::call_and_wait,
    network,
    value::{Flow, Host, Local, Stop, Value},
    web::{self, Bytes},
};

/// The function that sockets tell the test through.
pub const LINE: &str = "__everytest_socket";
pub const SCRIPT: &str = include_str!("sockets.js");
const DO: &str =
    "([id, ...all]) => { for (const [action, ...given] of all) globalThis.__everytestSockets?.get(id)?.[action](...given); }";

struct Rule {
    wanted: Value,
    handler: Value,
    blame: Blame,
}

/// The rules of a page or a context, and the sockets that the test took.
#[derive(Default)]
pub struct Sockets {
    rules: RefCell<Vec<Rc<Rule>>>,
    open: RefCell<Vec<Rc<Socket>>>,
}

impl Sockets {
    pub fn add(&self, world: &World, wanted: Value, handler: Value) {
        self.rules.borrow_mut().push(Rc::new(Rule { wanted, handler, blame: Blame::now(world) }));
    }
}

/// What to do about one end, instead of telling the other.
#[derive(Default)]
struct End {
    on_message: RefCell<Option<Value>>,
    on_close: RefCell<Option<Value>>,
}

struct Socket {
    page: Weak<Page>,
    /// Where in the page it is.
    context: String,
    id: f64,
    url: String,
    protocols: Value,
    is_connected: Cell<bool>,
    from_page: End,
    from_server: End,
    /// What the page still has to do, in this order.
    waiting: RefCell<Vec<Json>>,
    is_sending: Cell<bool>,
    blame: Blame,
}

impl Socket {
    /// Has the page do something with it. Nobody waits for that.
    fn send(self: &Rc<Self>, world: &Rc<World>, action: Json) {
        self.waiting.borrow_mut().push(action);
        if self.is_sending.replace(true) {
            return;
        }
        let (socket, world) = (Rc::clone(self), Rc::clone(world));
        tokio::task::spawn_local(async move {
            while let Some(page) = socket.page.upgrade() {
                let actions = take(&mut *socket.waiting.borrow_mut());
                if actions.is_empty() {
                    break;
                }
                let argument: Vec<_> = std::iter::once(socket.id.into()).chain(actions).collect();
                let asked = json!({ "context": socket.context, "function": DO, "argument": argument });
                let _ = page.tell_plugin(&world, "answer_call", asked).await;
            }
            socket.is_sending.set(false);
        });
    }
}

/// One end of a socket as the test sees it: what it sends there arrives at the page, or at the server.
struct Route {
    socket: Rc<Socket>,
    is_server: bool,
}

fn packed(data: &Value) -> Json {
    match data.as_host::<Bytes>() {
        Some(bytes) => json!({ "bytes": web::to_base64(&bytes.content()) }),
        None => json!({ "text": data.to_text() }),
    }
}

impl Host for Route {
    fn kind(&self) -> &'static str {
        "webSocketRoute"
    }

    fn takes_time(&self, _: &str) -> bool {
        false
    }

    fn call(self: Rc<Self>, world: Rc<World>, method: Name, arguments: Vec<Value>) -> Local<Flow<Value>> {
        let (socket, first) = (&self.socket, argument(&arguments, 0));
        let end = if self.is_server { &socket.from_server } else { &socket.from_page };
        let answer = match &*method {
            "url" => socket.url.as_str().into(),
            "protocols" => socket.protocols.clone(),
            "onMessage" => {
                *end.on_message.borrow_mut() = Some(first);
                Value::Undefined
            }
            "onClose" => {
                *end.on_close.borrow_mut() = Some(first);
                Value::Undefined
            }
            "send" => {
                socket.send(&world, json!([if self.is_server { "toServer" } else { "toPage" }, packed(&first)]));
                Value::Undefined
            }
            "close" => {
                let action = if self.is_server { "closeServer" } else { "closePage" };
                socket.send(&world, json!([action, first.field("code").to_json(), first.field("reason").to_json()]));
                Value::Undefined
            }
            "connectToServer" if !self.is_server => {
                if socket.is_connected.replace(true) {
                    return Box::pin(std::future::ready(Err(Stop::error("Already connected to the server"))));
                }
                socket.send(&world, json!(["connect"]));
                Value::Host(Rc::new(Self { socket: Rc::clone(socket), is_server: true }))
            }
            _ => return Box::pin(std::future::ready(Err(Stop::gap(format_args!("webSocketRoute.{method}()"))))),
        };
        Box::pin(std::future::ready(Ok(answer)))
    }
}

/// Takes in what a socket of a page tells.
pub async fn hear(world: Rc<World>, arguments: Vec<Value>) -> Flow<Value> {
    let (Some(caller), told) = (argument(&arguments, 0).as_host::<Caller>(), argument(&arguments, 1)) else {
        return Ok(Value::Undefined);
    };
    let page = &caller.page;
    let id = told.field("id").to_number();
    let kind = told.field("kind").to_text();
    let (code, reason) = (told.field("code"), told.field("reason"));
    if kind == "new" {
        begin(&world, &caller, id, &told).await;
        return Ok(Value::Undefined);
    }
    let is_it = |socket: &&Rc<Socket>| socket.id == id && socket.context == caller.context;
    let Some(socket) = page.sockets.open.borrow().iter().find(is_it).cloned() else { return Ok(Value::Undefined) };
    let is_server = kind.contains("server");
    let end = if is_server { &socket.from_server } else { &socket.from_page };
    let data = || match told.field("bytes") {
        Value::Undefined => told.field("text"),
        bytes => Bytes::value(web::from_base64(&bytes.to_text())),
    };
    let (handler, given, other) = if kind.starts_with("from") {
        let action = if is_server { "toPage" } else { "toServer" };
        (end.on_message.borrow().clone(), vec![data()], json!([action, packed(&data())]))
    } else {
        let action = if is_server { "closePage" } else { "closeServer" };
        let other = json!([action, code.to_json(), reason.to_json()]);
        (end.on_close.borrow().clone(), vec![code, reason], other)
    };
    match handler {
        Some(handler) => socket.blame.take(call_and_wait(&world, &handler, given).await.map(drop)),
        // Nobody is there that a message could go to.
        None if kind == "from page" && !socket.is_connected.get() => {}
        None => socket.send(&world, other),
    }
    Ok(Value::Undefined)
}

async fn begin(world: &Rc<World>, caller: &Caller, id: f64, told: &Value) {
    let page = &caller.page;
    let url = told.field("url").to_text();
    let mut found = None;
    for sockets in [&page.sockets, &page.context.sockets] {
        let rules: Vec<_> = sockets.rules.borrow().iter().rev().cloned().collect();
        for rule in rules {
            match network::is_meant(world, &rule.wanted, &url).await {
                Ok(true) => found = found.or(Some(rule)),
                Ok(false) => {}
                Err(stop) => rule.blame.take(Err(stop)),
            }
            if found.is_some() {
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    let blame = found.as_ref().map_or_else(|| Blame::now(world), |rule| rule.blame.clone());
    let socket = Rc::new(Socket {
        page: Rc::downgrade(page),
        context: caller.context.clone(),
        id,
        url,
        protocols: told.field("protocols"),
        is_connected: Cell::default(),
        from_page: End::default(),
        from_server: End::default(),
        waiting: RefCell::default(),
        is_sending: Cell::default(),
        blame,
    });
    let Some(rule) = found else { return socket.send(world, json!(["direct"])) };
    page.sockets.open.borrow_mut().push(Rc::clone(&socket));
    let route = Value::Host(Rc::new(Route { socket: Rc::clone(&socket), is_server: false }));
    socket.blame.take(call_and_wait(world, &rule.handler, vec![route]).await.map(drop));
    if !socket.is_connected.get() {
        socket.send(world, json!(["open"]));
    }
}

/// What the address of a socket has to be like.
pub fn pattern(context: &Rc<Context>, url: &Value) -> Flow<Value> {
    match context.url_pattern(url)? {
        // It is written for the site, whose sockets have a scheme of their own.
        Value::Text(text) if text.starts_with("http") => Ok(text.replacen("http", "ws", 1).into()),
        Value::Regex(regex) if url.as_text().is_some() && regex.source.starts_with("^http") => {
            super::builtins::regex(regex.source.replacen("^http", "^ws", 1).into(), Name::clone(&regex.flags))
        }
        other => Ok(other),
    }
}

pub const METHODS: &[&str] = &["connectToServer", "onClose", "onMessage", "protocols", "routeWebSocket"];
