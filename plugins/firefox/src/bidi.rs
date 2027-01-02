//! A WebDriver BiDi connection to a browser.

use std::{
    collections::HashMap,
    pin::Pin,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
};

use everytest_plugin_sdk::{Json, PluginError, Result, from_json};
use everytest_web::socket;
use reqwest::Client;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json, value::RawValue};
use tokio::sync::{mpsc, oneshot};

use crate::tab::Tab;

/// What the browser calls the error of a command about a document or a tab that is gone.
const GONE: &[&str] = &["no such frame", "no such node", "no such handle", "no such script"];

type Reply = Result<Json>;

/// The reply to a command that is already on its way.
pub enum Pending {
    Sent(oneshot::Receiver<Reply>),
    Failed(PluginError),
}

impl Future for Pending {
    type Output = Reply;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Reply> {
        match self.get_mut() {
            Self::Sent(receiver) => Pin::new(receiver).poll(context).map(|reply| reply.unwrap_or_else(|_| Err(disconnected()))),
            Self::Failed(error) => Poll::Ready(Err(error.clone())),
        }
    }
}

/// Hears of windows that pages opened.
pub type Newcomers = mpsc::UnboundedSender<Newcomer>;

pub struct Newcomer {
    pub tab: Arc<Tab>,
    /// The page that opened it. A link that opens a window of its own does not say.
    pub opener: Option<String>,
}

#[derive(Default)]
struct Routes {
    is_closed: bool,
    replies: HashMap<u64, oneshot::Sender<Reply>>,
    /// The tab that every frame belongs to, itself included.
    tabs: HashMap<String, Weak<Tab>>,
    /// Pages that whoever asked for them has not taken yet, with their user context.
    fresh: HashMap<String, (String, Arc<Tab>)>,
    /// How many pages were asked for that are not there yet.
    asked: usize,
    /// The frame that every realm belongs to: when one goes, the browser only names the realm.
    realms: HashMap<String, String>,
    /// Who wants to know about new windows, by the user context they are in.
    users: HashMap<String, Newcomers>,
}

pub struct Bidi {
    writer: mpsc::UnboundedSender<Vec<u8>>,
    routes: Mutex<Routes>,
    next_id: AtomicU64,
    /// The page that has the focus, as far as we know.
    front: Mutex<String>,
}

impl Bidi {
    pub async fn connect(address: &str) -> Result<Arc<Self>> {
        let client = Client::builder().http1_only().no_proxy().build().map_err(PluginError::internal)?;
        let opened = socket::open(client.get(address)).await.map_err(PluginError::internal)?;
        let socket = opened.map_err(|answer| PluginError::internal(format!("the browser answered {}", answer.status())))?;
        let (writer, outgoing) = mpsc::unbounded_channel();
        let bidi = Arc::new(Self { writer, routes: Mutex::default(), next_id: AtomicU64::new(1), front: Mutex::default() });
        let hears = Arc::clone(&bidi);
        socket::carry(socket, outgoing, move |message| match message {
            Some(message) => hears.hear(message),
            None => hears.end(),
        });
        Ok(bidi)
    }

    /// Takes in what the browser says, one after the other: whoever gets a reply knows of all that happened before it.
    fn hear(self: &Arc<Self>, message: &[u8]) {
        #[derive(Deserialize)]
        struct Incoming {
            id: Option<u64>,
            method: Option<String>,
            #[serde(default)]
            params: Value,
            result: Option<Json>,
            error: Option<String>,
            message: Option<String>,
        }
        let Ok(incoming) = serde_json::from_slice::<Incoming>(message) else { return };
        if let Some(method) = incoming.method {
            return self.notice(&method, &incoming.params);
        }
        let waiting = incoming.id.and_then(|id| self.routes.lock().unwrap().replies.remove(&id));
        let reply = match incoming.error {
            Some(error) => Err(failure(&error, incoming.message.unwrap_or_default())),
            None => Ok(incoming.result.unwrap_or_else(|| RawValue::NULL.to_owned())),
        };
        if let Some(waiting) = waiting {
            let _ = waiting.send(reply);
        }
    }

    fn notice(self: &Arc<Self>, method: &str, params: &Value) {
        let of = |params: &Value| params["context"].as_str().map(str::to_owned);
        let mut routes = self.routes.lock().unwrap();
        let realm = params["realm"].as_str().unwrap_or_default();
        let known = if method == "script.realmDestroyed" { routes.realms.remove(realm) } else { None };
        let Some(context) = known.or_else(|| of(params)).or_else(|| of(&params["source"])) else { return };
        if method == "script.realmCreated" {
            routes.realms.insert(realm.to_owned(), context.clone());
        }
        if method == "browsingContext.contextCreated" && !routes.tabs.contains_key(&context) {
            let Some(parent) = params["parent"].as_str() else {
                let tab = Tab::new(self, &context, params["url"].as_str().unwrap_or_default());
                routes.tabs.insert(context.clone(), Arc::downgrade(&tab));
                self.front.lock().unwrap().clear();
                let user = params["userContext"].as_str().unwrap_or_default();
                let opener = params["originalOpener"].as_str().map(str::to_owned);
                match routes.users.get(user) {
                    Some(news) if opener.is_some() || routes.asked == 0 => drop(news.send(Newcomer { tab, opener })),
                    _ => drop(routes.fresh.insert(context, (user.to_owned(), tab))),
                }
                return;
            };
            if let Some(tab) = routes.tabs.get(parent).cloned() {
                routes.tabs.insert(context.clone(), tab);
            }
        }
        let tab = routes.tabs.get(&context).and_then(Weak::upgrade);
        if method == "browsingContext.contextDestroyed" {
            routes.tabs.remove(&context);
            routes.fresh.remove(&context);
        }
        drop(routes);
        if let Some(tab) = tab {
            tab.notice(&context, method, params);
        }
    }

    fn end(&self) {
        let mut routes = std::mem::take(&mut *self.routes.lock().unwrap());
        self.routes.lock().unwrap().is_closed = true;
        routes.replies.clear();
        routes.users.clear();
        for tab in routes.tabs.values().filter_map(Weak::upgrade) {
            tab.end();
        }
    }

    pub fn hang_up(&self) {
        // Nothing to say is how whoever writes knows that it is over.
        let _ = self.writer.send(Vec::new());
    }

    pub fn is_closed(&self) -> bool {
        self.routes.lock().unwrap().is_closed
    }

    /// Asks for a page, and takes it. A window that came meanwhile and nobody asked for is news.
    pub async fn create(self: &Arc<Self>, asked: Value) -> Result<Arc<Tab>> {
        #[derive(Deserialize)]
        struct Created {
            context: String,
        }
        self.routes.lock().unwrap().asked += 1;
        let created = self.request("browsingContext.create", asked).await;
        let mut routes = self.routes.lock().unwrap();
        routes.asked -= 1;
        let tab = created.map(|Created { context }| routes.fresh.remove(&context).map(|(_, tab)| tab));
        if routes.asked == 0 {
            let Routes { fresh, users, .. } = &mut *routes;
            for (_, (user, tab)) in fresh.extract_if(|_, (user, _)| users.contains_key(user)) {
                let _ = users[&user].send(Newcomer { tab, opener: None });
            }
        }
        tab?.ok_or_else(|| PluginError::closed("the page is closed"))
    }

    /// Gives the page `context` the focus, if it does not have it.
    pub async fn focus(&self, context: &str) -> Result<()> {
        if *self.front.lock().unwrap() == context {
            return Ok(());
        }
        self.send("browsingContext.activate", json!({ "context": context })).await?;
        context.clone_into(&mut self.front.lock().unwrap());
        Ok(())
    }

    /// Hears of new windows in the user context `user` until [`Self::ignore`].
    pub fn watch(&self, user: &str) -> mpsc::UnboundedReceiver<Newcomer> {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.routes.lock().unwrap().users.insert(user.to_owned(), sender);
        receiver
    }

    pub fn ignore(&self, user: &str) {
        self.routes.lock().unwrap().users.remove(user);
    }

    /// Sends a command now and returns its pending reply, so commands can be sent back to back and awaited together.
    pub fn send(&self, method: &str, params: impl Serialize) -> Pending {
        #[derive(Serialize)]
        struct Outgoing<'a, P> {
            id: u64,
            method: &'a str,
            params: P,
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let bytes = match serde_json::to_vec(&Outgoing { id, method, params }) {
            Ok(bytes) => bytes,
            Err(error) => return Pending::Failed(PluginError::internal(error)),
        };
        let (sender, receiver) = oneshot::channel();
        let mut routes = self.routes.lock().unwrap();
        if routes.is_closed || self.writer.send(bytes).is_err() {
            return Pending::Failed(disconnected());
        }
        routes.replies.insert(id, sender);
        Pending::Sent(receiver)
    }

    pub async fn request<T: DeserializeOwned>(&self, method: &str, params: impl Serialize) -> Result<T> {
        from_json(Some(&*self.send(method, params).await?))
    }
}

/// Whether an error says that the document or the tab it was about is gone.
pub fn is_gone(error: &PluginError) -> bool {
    GONE.iter().any(|gone| error.message.starts_with(gone))
}

fn failure(error: &str, message: String) -> PluginError {
    PluginError::internal(format!("{error}: {message}"))
}

fn disconnected() -> PluginError {
    PluginError::closed("the browser is gone")
}
