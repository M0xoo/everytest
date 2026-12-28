//! A Chrome DevTools Protocol connection over the browser's debugging pipe.

use std::{
    collections::HashMap,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
};

use everytest_plugin_sdk::{Json, PluginError, Result, from_json};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::unix::pipe,
    sync::{mpsc, oneshot},
};

/// How the error begins that a command to a target that is gone ends with.
pub const SESSION_GONE: &str = "Session with given id not found";

/// What the browser calls a target that is one.
pub const SERVICE_WORKER: &str = "service_worker";

#[derive(Debug)]
pub struct Event {
    /// The attached target it is about.
    pub session: String,
    pub method: String,
    pub params: Option<Json>,
}

impl Event {
    pub fn parse<T: DeserializeOwned>(&self) -> Result<T> {
        from_json(self.params.as_deref())
    }

    /// The event as the browser told it.
    pub fn describe(&self) -> impl Serialize {
        #[derive(Serialize)]
        struct Told<'a> {
            session: &'a str,
            method: &'a str,
            params: Option<&'a RawValue>,
        }
        Told { session: &self.session, method: &self.method, params: self.params.as_deref() }
    }
}

/// A window that a page opened. It loads nothing until it is let go.
pub struct Newcomer {
    pub target: String,
    pub session: String,
    /// The target that opened it.
    pub opener: String,
}

/// A service worker. It waits like a window does.
pub struct Service {
    pub target: String,
    pub session: String,
    pub url: String,
}

/// What the browser tells about a browser context.
pub enum News {
    Window(Newcomer),
    Service(Service),
    /// Of any context: the browser does not say which.
    Download(Event),
}

#[derive(Deserialize)]
struct RemoteError {
    message: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Incoming {
    id: Option<u64>,
    method: Option<String>,
    session_id: Option<String>,
    params: Option<Json>,
    result: Option<Json>,
    error: Option<RemoteError>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Outgoing<'a, P> {
    id: u64,
    method: &'a str,
    params: P,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_id: Option<&'a str>,
}

type Reply = Result<Json>;

/// What the browser says over one connection, in its order.
enum Heard {
    Event(Event),
    Reply(oneshot::Sender<Reply>, Reply),
}

/// Receives the events of a connection. Replies wait in the same line, so that nobody goes on before what happened
/// earlier is known.
pub struct Line(mpsc::UnboundedReceiver<Heard>);

impl Line {
    pub async fn recv(&mut self) -> Option<Event> {
        loop {
            match self.0.recv().await? {
                Heard::Event(event) => return Some(event),
                // Nobody may wait for it any more.
                Heard::Reply(waiting, reply) => drop(waiting.send(reply)),
            }
        }
    }
}

struct Waiting {
    session: Option<String>,
    reply: oneshot::Sender<Reply>,
}

#[derive(Default)]
struct Routes {
    closed: bool,
    replies: HashMap<u64, Waiting>,
    sessions: HashMap<String, mpsc::UnboundedSender<Heard>>,
    /// The connections to tabs that nobody has asked for yet, by target.
    tabs: HashMap<String, String>,
    /// Who wants to know what happens in a browser context.
    contexts: HashMap<String, mpsc::UnboundedSender<News>>,
}

impl Routes {
    /// Handles what the browser tells about itself.
    fn notice(&mut self, event: Event) -> Option<()> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Attached {
            session_id: String,
            target_info: Target,
            waiting_for_debugger: bool,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Target {
            target_id: String,
            r#type: String,
            url: String,
            browser_context_id: Option<String>,
            opener_id: Option<String>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Detached {
            session_id: String,
        }
        match event.method.as_str() {
            "Target.attachedToTarget" => {
                let Attached { session_id: session, target_info, waiting_for_debugger } = event.parse().ok()?;
                let Target { target_id: target, r#type: kind, url, browser_context_id, opener_id } = target_info;
                if kind == SERVICE_WORKER {
                    let news = self.contexts.get(&browser_context_id?)?;
                    let _ = news.send(News::Service(Service { target, session, url }));
                } else if let Some(opener) = opener_id {
                    let news = self.contexts.get(&browser_context_id?)?;
                    let _ = news.send(News::Window(Newcomer { target, session, opener }));
                } else if waiting_for_debugger {
                    self.tabs.insert(target, session);
                }
            }
            "Target.detachedFromTarget" => self.leave(&event.parse::<Detached>().ok()?.session_id),
            "Browser.downloadWillBegin" | "Browser.downloadProgress" => {
                for news in self.contexts.values() {
                    let Event { session, method, params } = &event;
                    let event = Event { session: session.clone(), method: method.clone(), params: params.clone() };
                    let _ = news.send(News::Download(event));
                }
            }
            _ => {}
        }
        Some(())
    }

    fn leave(&mut self, session: &str) {
        self.sessions.remove(session);
        for (_, waiting) in self.replies.extract_if(|_, waiting| waiting.session.as_deref() == Some(session)) {
            let _ = waiting.reply.send(Err(PluginError::internal(SESSION_GONE)));
        }
    }
}

/// The reply to a command that is already on its way.
pub enum Pending {
    Sent(oneshot::Receiver<Reply>),
    /// Nobody waits for the reply.
    Unheard,
    Failed(PluginError),
}

impl Future for Pending {
    type Output = Reply;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Reply> {
        match self.get_mut() {
            Self::Sent(receiver) => Pin::new(receiver).poll(context).map(|reply| reply.unwrap_or_else(|_| Err(disconnected()))),
            Self::Unheard => Poll::Ready(from_json(None)),
            Self::Failed(error) => Poll::Ready(Err(error.clone())),
        }
    }
}

pub struct Cdp {
    writer: mpsc::UnboundedSender<Vec<u8>>,
    routes: Mutex<Routes>,
    next_id: AtomicU64,
}

impl Cdp {
    pub fn connect(sender: pipe::Sender, receiver: pipe::Receiver) -> Arc<Self> {
        let (writer, mut outgoing) = mpsc::unbounded_channel::<Vec<u8>>();
        tokio::spawn(async move {
            let mut sender = sender;
            while let Some(mut bytes) = outgoing.recv().await {
                // Whatever queued up meanwhile goes out in the same write.
                while let Ok(more) = outgoing.try_recv() {
                    bytes.extend(more);
                }
                if sender.write_all(&bytes).await.is_err() {
                    break;
                }
            }
        });
        let cdp = Arc::new(Self { writer, routes: Mutex::default(), next_id: AtomicU64::new(1) });
        tokio::spawn(Arc::clone(&cdp).read(receiver));
        cdp
    }

    async fn read(self: Arc<Self>, receiver: pipe::Receiver) {
        let mut reader = BufReader::with_capacity(256 * 1024, receiver);
        let mut frame = Vec::new();
        while matches!(reader.read_until(0, &mut frame).await, Ok(n) if n > 0) {
            frame.pop();
            if let Ok(incoming) = serde_json::from_slice::<Incoming>(&frame) {
                self.route(incoming);
            }
            frame.clear();
        }
        let mut routes = self.routes.lock().unwrap();
        routes.closed = true;
        routes.replies.clear();
        routes.sessions.clear();
        routes.contexts.clear();
    }

    fn route(&self, incoming: Incoming) {
        let mut routes = self.routes.lock().unwrap();
        if let Some(id) = incoming.id {
            if let Some(Waiting { session, reply: waiting }) = routes.replies.remove(&id) {
                let reply = match incoming.error {
                    Some(error) => Err(PluginError::internal(error.message)),
                    None => Ok(incoming.result.unwrap_or_else(|| RawValue::NULL.to_owned())),
                };
                let line = session.and_then(|session| routes.sessions.get(&session));
                let unheard = match line {
                    Some(line) => line.send(Heard::Reply(waiting, reply)).err().map(|unheard| unheard.0),
                    None => Some(Heard::Reply(waiting, reply)),
                };
                if let Some(Heard::Reply(waiting, reply)) = unheard {
                    let _ = waiting.send(reply);
                }
            }
        } else if let Some(method) = incoming.method {
            let event = Event { session: incoming.session_id.unwrap_or_default(), method, params: incoming.params };
            if event.session.is_empty() {
                routes.notice(event);
            } else if let Some(events) = routes.sessions.get(&event.session) {
                let _ = events.send(Heard::Event(event));
            }
        }
    }

    pub fn is_closed(&self) -> bool {
        self.routes.lock().unwrap().closed
    }

    /// Receives the events of one attached target.
    pub fn subscribe(&self, session: &str) -> Line {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.routes.lock().unwrap().sessions.insert(session.to_owned(), sender);
        Line(receiver)
    }

    /// Sends the events of `session` to whoever receives those of `other`.
    pub fn join(&self, session: &str, other: &str) {
        let mut routes = self.routes.lock().unwrap();
        if let Some(events) = routes.sessions.get(other).cloned() {
            routes.sessions.insert(session.to_owned(), events);
        }
    }

    /// Puts an event of our own in line behind those `session` has received.
    pub fn pretend(&self, event: Event, session: &str) {
        if let Some(events) = self.routes.lock().unwrap().sessions.get(session) {
            let _ = events.send(Heard::Event(event));
        }
    }

    pub fn unsubscribe(&self, session: &str) {
        self.routes.lock().unwrap().sessions.remove(session);
    }

    /// Forgets a target that is gone, and tells whoever waits for it, as the browser does not.
    pub fn leave(&self, session: &str) {
        self.routes.lock().unwrap().leave(session);
    }

    /// The connection to a tab that was just created.
    pub fn take_tab(&self, target: &str) -> Option<String> {
        self.routes.lock().unwrap().tabs.remove(target)
    }

    /// Hears what happens in a browser context until [`Self::ignore`].
    pub fn watch(&self, context: &str) -> mpsc::UnboundedReceiver<News> {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.routes.lock().unwrap().contexts.insert(context.to_owned(), sender);
        receiver
    }

    pub fn ignore(&self, context: &str) {
        self.routes.lock().unwrap().contexts.remove(context);
    }

    /// Sends a command now and returns its pending reply, so commands can be sent back to back
    /// and awaited together.
    pub fn send(&self, session: Option<&str>, method: &str, params: impl Serialize) -> Pending {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut bytes = match serde_json::to_vec(&Outgoing { id, method, params, session_id: session }) {
            Ok(bytes) => bytes,
            Err(error) => return Pending::Failed(PluginError::internal(error)),
        };
        bytes.push(0);
        let (sender, receiver) = oneshot::channel();
        let mut routes = self.routes.lock().unwrap();
        if routes.closed || self.writer.send(bytes).is_err() {
            return Pending::Failed(disconnected());
        }
        routes.replies.insert(id, Waiting { session: session.map(str::to_owned), reply: sender });
        Pending::Sent(receiver)
    }

    pub async fn request<T: DeserializeOwned>(&self, session: Option<&str>, method: &str, params: impl Serialize) -> Result<T> {
        from_json(Some(&*self.send(session, method, params).await?))
    }
}

fn disconnected() -> PluginError {
    PluginError::closed("the browser is gone")
}
