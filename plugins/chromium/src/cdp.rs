//! A Chrome DevTools Protocol connection over the browser's debugging pipe.

use std::{
    collections::HashMap,
    pin::Pin,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
};

use everytest_plugin_sdk::{Json, PluginError, Result, from_json};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json, value::RawValue};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::unix::pipe,
    sync::{mpsc, oneshot},
};

/// How the error begins that a command to a target that is gone ends with.
pub const SESSION_GONE: &str = "Session with given id not found";

/// A browser context. The one that a browser has from the start has no id.
#[derive(Clone, Default)]
pub struct ContextId(pub Option<String>);

impl ContextId {
    /// Has a command be about this context.
    pub fn of(&self, mut params: Value) -> Value {
        if let Some(id) = &self.0 {
            params["browserContextId"] = id.as_str().into();
        }
        params
    }
}

/// Has a target that waits for us go on.
pub const LET_GO: &str = "Runtime.runIfWaitingForDebugger";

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

/// A window that a page or somebody else opened. It loads nothing until it is let go.
pub struct Newcomer {
    pub target: String,
    pub session: String,
    /// The target that opened it.
    pub opener: Option<String>,
    /// It was there before us, so it has loaded already.
    pub is_old: bool,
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
pub enum Heard {
    Event(Event),
    Reply(Answer),
}

/// The reply to a command, for the one who sent it.
pub struct Answer(oneshot::Sender<Reply>, Reply);

impl Answer {
    pub fn tell(self) {
        // Nobody may wait for it any more.
        drop(self.0.send(self.1));
    }
}

/// Receives the events of a connection. Replies wait in the same line, so that nobody goes on before what happened
/// earlier is known.
pub struct Line(mpsc::UnboundedReceiver<Heard>);

impl Line {
    pub async fn recv(&mut self) -> Option<Event> {
        loop {
            match self.next().await? {
                Heard::Event(event) => return Some(event),
                Heard::Reply(answer) => answer.tell(),
            }
        }
    }

    /// What is next, for those who may have to hold it back. A reply is told by them.
    pub async fn next(&mut self) -> Option<Heard> {
        self.0.recv().await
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
    /// The connections to tabs that nobody has asked for yet and their contexts, by target.
    tabs: HashMap<String, (Option<String>, Newcomer)>,
    /// How many tabs are being opened right now, any of which may be one of the above.
    opening: usize,
    /// Who wants to know what happens in a browser context.
    contexts: HashMap<String, mpsc::UnboundedSender<News>>,
    /// Who wants to know what happens in all others.
    rest: Option<mpsc::UnboundedSender<News>>,
    /// The browser is about to say what was there before us.
    is_meeting: bool,
    /// Tabs that nobody here opened or wants to know about. They must not wait for us.
    strays: Vec<String>,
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
                let known = browser_context_id.as_ref().and_then(|context| self.contexts.get(context));
                let news = known.or(self.rest.as_ref());
                let window =
                    |opener| Newcomer { target: target.clone(), session: session.clone(), opener, is_old: !waiting_for_debugger };
                if kind == SERVICE_WORKER {
                    let _ = news?.send(News::Service(Service { target, session, url }));
                } else if !waiting_for_debugger && !self.is_meeting {
                    // Somebody here asked for another connection to what is known already.
                } else if opener_id.is_some() || self.opening == 0 {
                    match news {
                        Some(news) => drop(news.send(News::Window(window(opener_id)))),
                        None => self.strays.push(session),
                    }
                } else {
                    self.tabs.insert(target.clone(), (browser_context_id.clone(), window(None)));
                }
            }
            "Target.detachedFromTarget" => self.leave(&event.parse::<Detached>().ok()?.session_id),
            "Browser.downloadWillBegin" | "Browser.downloadProgress" => {
                for news in self.contexts.values().chain(&self.rest) {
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
        self.abandon(session);
    }

    fn abandon(&mut self, session: &str) {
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
    /// A connection that has nothing behind it yet, and the commands to take there. What comes back goes to
    /// [`Self::hear`].
    pub fn new() -> (Arc<Self>, mpsc::UnboundedReceiver<Vec<u8>>) {
        let (writer, outgoing) = mpsc::unbounded_channel();
        (Arc::new(Self { writer, routes: Mutex::default(), next_id: AtomicU64::new(1) }), outgoing)
    }

    pub fn connect(sender: pipe::Sender, receiver: pipe::Receiver) -> Arc<Self> {
        let (cdp, mut outgoing) = Self::new();
        tokio::spawn(async move {
            let mut sender = sender;
            while let Some(mut bytes) = outgoing.recv().await {
                bytes.push(0);
                // Whatever queued up meanwhile goes out in the same write.
                while let Ok(more) = outgoing.try_recv() {
                    bytes.extend(more);
                    bytes.push(0);
                }
                if sender.write_all(&bytes).await.is_err() {
                    break;
                }
            }
        });
        tokio::spawn(Arc::clone(&cdp).read(receiver));
        cdp
    }

    async fn read(self: Arc<Self>, receiver: pipe::Receiver) {
        let mut reader = BufReader::with_capacity(256 * 1024, receiver);
        let mut frame = Vec::new();
        while matches!(reader.read_until(0, &mut frame).await, Ok(n) if n > 0) {
            frame.pop();
            self.hear(&frame);
            frame.clear();
        }
        self.end();
    }

    /// Takes in what the browser says.
    pub fn hear(&self, message: &[u8]) {
        if let Ok(incoming) = serde_json::from_slice::<Incoming>(message) {
            self.route(incoming);
        }
    }

    /// Leaves a browser that goes on without us.
    pub fn hang_up(&self) {
        self.say_goodbye();
        self.end();
    }

    /// Says nothing more, and still hears what is on its way.
    pub fn say_goodbye(&self) {
        // Nothing to say is how whoever writes knows that it is over.
        let _ = self.writer.send(Vec::new());
    }

    /// The browser says nothing more.
    pub fn end(&self) {
        let mut routes = self.routes.lock().unwrap();
        routes.closed = true;
        routes.replies.clear();
        routes.sessions.clear();
        routes.contexts.clear();
        routes.rest = None;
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
                    Some(line) => line.send(Heard::Reply(Answer(waiting, reply))).err().map(|unheard| unheard.0),
                    None => Some(Heard::Reply(Answer(waiting, reply))),
                };
                if let Some(Heard::Reply(Answer(waiting, reply))) = unheard {
                    let _ = waiting.send(reply);
                }
            }
        } else if let Some(method) = incoming.method {
            let event = Event { session: incoming.session_id.unwrap_or_default(), method, params: incoming.params };
            if let Some(events) = routes.sessions.get(&event.session) {
                let _ = events.send(Heard::Event(event));
            } else if event.session.is_empty() {
                routes.notice(event);
                self.dismiss(routes);
            }
        }
    }

    /// Leaves the tabs that are none of ours to whoever opened them.
    fn dismiss(&self, mut routes: MutexGuard<'_, Routes>) {
        let strays = std::mem::take(&mut routes.strays);
        drop(routes);
        for session in strays {
            drop(self.send(Some(&session), LET_GO, json!({})));
            drop(self.send(None, "Target.detachFromTarget", json!({ "sessionId": session })));
        }
    }

    pub fn is_closed(&self) -> bool {
        self.routes.lock().unwrap().closed
    }

    /// Receives the events of one attached target, or of a connection without targets if `session` is empty.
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

    /// Tells whoever waits for a target that it will not answer any more.
    pub fn abandon(&self, session: &str) {
        self.routes.lock().unwrap().abandon(session);
    }

    /// Forgets a target that is gone, and tells whoever waits for it, as the browser does not.
    pub fn leave(&self, session: &str) {
        self.routes.lock().unwrap().leave(session);
    }

    /// Has new tabs wait until [`Self::take_tab`] says which one is ours.
    pub fn expect_tab(&self) {
        self.routes.lock().unwrap().opening += 1;
    }

    /// The connection to a tab that was just created. Without a `target`, creating it failed.
    pub fn take_tab(&self, target: Option<&str>) -> Option<String> {
        let mut routes = self.routes.lock().unwrap();
        let ours = target.and_then(|target| routes.tabs.remove(target)).map(|(_, tab)| tab);
        routes.opening -= 1;
        if routes.opening == 0 {
            let others: Vec<_> = routes.tabs.drain().map(|(_, other)| other).collect();
            for (context, newcomer) in others {
                match context.and_then(|context| routes.contexts.get(&context)).or(routes.rest.as_ref()) {
                    Some(news) => drop(news.send(News::Window(newcomer))),
                    None => routes.strays.push(newcomer.session),
                }
            }
        }
        self.dismiss(routes);
        ours.map(|tab| tab.session)
    }

    /// Hears what happens in a browser context until [`Self::ignore`].
    pub fn watch(&self, context: &str) -> mpsc::UnboundedReceiver<News> {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.routes.lock().unwrap().contexts.insert(context.to_owned(), sender);
        receiver
    }

    /// Hears what happens in every browser context that nobody watches.
    pub fn watch_rest(&self) -> mpsc::UnboundedReceiver<News> {
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut routes = self.routes.lock().unwrap();
        (routes.rest, routes.is_meeting) = (Some(sender), true);
        receiver
    }

    /// From here on all that comes is new.
    pub fn has_met(&self) {
        self.routes.lock().unwrap().is_meeting = false;
    }

    pub fn ignore(&self, context: &str) {
        self.routes.lock().unwrap().contexts.remove(context);
    }

    /// Sends a command now and returns its pending reply, so commands can be sent back to back
    /// and awaited together.
    pub fn send(&self, session: Option<&str>, method: &str, params: impl Serialize) -> Pending {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let bytes =
            match serde_json::to_vec(&Outgoing { id, method, params, session_id: session.filter(|session| !session.is_empty()) })
            {
                Ok(bytes) => bytes,
                Err(error) => return Pending::Failed(PluginError::internal(error)),
            };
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
